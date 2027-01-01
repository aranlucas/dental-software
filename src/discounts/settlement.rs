use super::*;
/// Guard bulk fee refreshes as well as individual edits. Booking or changing
/// the treating provider does not reprice an accepted service.
pub(crate) fn guard_service(c: &Connection, id: i64, v: &Value) -> ApiResult<()> {
    let old = record(c, "procedures", id)?;
    if old["status"] != "accepted" {
        return Ok(());
    }
    let changed = !matches!(v["status"].as_str(), Some("completed" | "accepted"))
        || ["fee_cents", "code", "description", "tooth", "surfaces"]
            .iter()
            .any(|k| old[*k] != v[*k]);
    if changed && unresolved(c)?.contains_key(&id) {
        return Err(conflict(
            "Review the approved discount in Account → Case discounts before revising this service.",
        ));
    }
    Ok(())
}
fn allocation(
    c: &Connection,
    pid: i64,
    credit: &Value,
    charge: &Value,
    n: i64,
) -> ApiResult<Value> {
    insert(
        c,
        "allocations",
        json!({"patient_id":pid,"status":"active","system_kind":"case_discount",
        "credit_id":credit["id"],"charge_id":charge["id"],"amount_cents":n,"effective_date":Local::now().date_naive()}),
    )
}
fn adjustment(
    c: &Connection,
    d: &Value,
    charge: &Value,
    n: i64,
    prior: Option<i64>,
) -> ApiResult<Value> {
    let action = if prior.is_some() {
        "Reverse case discount"
    } else {
        "Case discount"
    };
    let p = on_patient(
        c,
        integer(d, "patient_id")?,
        "procedures",
        integer(d, "procedure_id")?,
    )?;
    let mut row = json!({"kind":"adjustment","patient_id":d["patient_id"],"provider":p["provider"],
       "case_discount_id":d["id"],"case_discount_charge_id":charge["id"],"amount_cents":n,
       "description":format!("{action} · {} · charge #{}",text(d,"code")?,charge["id"])});
    if let Some(id) = prior {
        row["case_discount_reversal_id"] = json!(id);
    }
    if let Some(site) = charge.get("service_location") {
        row["service_location"] = site.clone();
    }
    insert(c, "ledger", row)
}
pub(crate) fn completed(c: &Connection, p: &Value, charge: &Value) -> ApiResult<()> {
    let id = integer(p, "id")?;
    let Some(d) = unresolved(c)?.remove(&id) else {
        return Ok(());
    };
    let pid = integer(p, "patient_id")?;
    let date = accounts::ledger_day(charge)?;
    if !eligible(c, pid, date)? {
        return Err(conflict(
            "Insurance or membership overlaps this discount. Review Account → Case discounts before completing the visit.",
        ));
    }
    let n = integer(&d, "discount_cents")?;
    if d["patient_id"] != pid
        || d["code"] != p["code"]
        || d["fee_cents"] != charge["amount_cents"]
        || charge["procedure_id"] != id
        || !(1..=integer(&d, "fee_cents")?).contains(&n)
        || list(c, POSTING)?
            .iter()
            .any(|x| x["approval_id"] == d["id"])
    {
        return Err(conflict(
            "The discount no longer matches the accepted treatment. Review the service first.",
        ));
    }
    let credit = adjustment(c, &d, charge, -n, None)?;
    let link = allocation(c, pid, &credit, charge, n)?;
    create(
        c,
        POSTING,
        json!({"patient_id":pid,"approval_id":d["id"],"procedure_id":id,"charge_id":charge["id"],
      "discount_id":credit["id"],"allocation_id":link["id"],"discount_cents":n,"service_date":date}),
    )?;
    Ok(())
}
fn reverse(
    c: &Connection,
    d: &Value,
    entry: &Value,
    reason: &str,
    result: &mut Value,
) -> ApiResult<()> {
    let pid = integer(d, "patient_id")?;
    let charge = on_patient(c, pid, "ledger", integer(entry, "charge_id")?)?;
    let credit = on_patient(c, pid, "ledger", integer(entry, "discount_id")?)?;
    let mut link = on_patient(c, pid, "allocations", integer(entry, "allocation_id")?)?;
    let n = integer(d, "discount_cents")?;
    if link["status"] != "active"
        || link["system_kind"] != "case_discount"
        || link["credit_id"] != credit["id"]
        || link["charge_id"] != charge["id"]
        || link["amount_cents"] != n
        || credit["amount_cents"] != -n
        || credit["case_discount_id"] != d["id"]
        || credit["case_discount_charge_id"] != charge["id"]
        || charge["procedure_id"] != d["procedure_id"]
        || charge["amount_cents"] != d["fee_cents"]
    {
        return Err(conflict(
            "The recorded case discount no longer matches this charge and allocation.",
        ));
    }
    if list(c, "payment_plans")?.iter().any(|p| {
        p["status"] == "active"
            && p["charge_snapshots"]
                .as_array()
                .is_some_and(|xs| xs.iter().any(|x| x["id"] == charge["id"]))
    }) {
        return Err(conflict(
            "Review and close the active payment plan before reversing this discount.",
        ));
    }
    let opposite = adjustment(c, d, &charge, n, Some(integer(&credit, "id")?))?;
    link["status"] = json!("reversed");
    link["reversed_date"] = json!(Local::now().date_naive());
    link["reversed_at"] = json!(Utc::now().to_rfc3339());
    link["reversal_reason"] = json!(reason);
    save(c, "allocations", integer(&link, "id")?, &link)?;
    let offset = allocation(c, pid, &credit, &opposite, n)?;
    result["adjustment_id"] = opposite["id"].clone();
    result["allocation_id"] = offset["id"].clone();
    Ok(())
}
pub(super) async fn correct(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "approval_id",
            "application_id",
            "discount_cents",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let reason = text(&v, "reason")?.trim();
    if reason.is_empty() || reason.len() > 1000 {
        return Err(bad("Describe the change in up to 1,000 bytes."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, previous) = signed_attempt(&tx, CORRECTION, &v)?;
    if let Some(row) = previous {
        return Ok(Json(row));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "approval_id")?;
    let d = on_patient(&tx, pid, APPROVAL, id)?;
    let p = on_patient(&tx, pid, "procedures", integer(&d, "procedure_id")?)?;
    let entry = list(&tx, POSTING)?
        .into_iter()
        .find(|x| x["approval_id"] == id);
    if d["discount_cents"] != v["discount_cents"]
        || entry.as_ref().map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["application_id"]
        || (p["status"] == "completed") != entry.is_some()
        || list(&tx, CORRECTION)?
            .iter()
            .any(|x| x["approval_id"] == id)
    {
        return Err(conflict(
            "This discount has changed. Review the latest posting before continuing.",
        ));
    }
    let mut result = json!({"patient_id":pid,"approval_id":id,"procedure_id":p["id"],"application_id":v["application_id"],
        "discount_cents":d["discount_cents"],"reason":reason,"status":if entry.is_some(){"reversed"}else{"withdrawn"},
        "request_id":v["request_id"],"fingerprint":fp});
    if let Some(item) = entry {
        reverse(&tx, &d, &item, reason, &mut result)?;
    }
    let out = create(&tx, CORRECTION, result)?;
    tx.commit()?;
    Ok(Json(out))
}
