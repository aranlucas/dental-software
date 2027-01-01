use super::*;
use worklist::Desk;

fn calculate(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["items"])?;
    let items = v["items"]
        .as_array()
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or_else(|| bad("Choose 1–50 reviewed households."))?;
    let desk = Desk::load(c)?;
    let mut seen = BTreeSet::new();
    let mut total = 0;
    let mut rows = vec![];
    for item in items {
        object(item, &["patient_id", "digest"])?;
        let id = integer(item, "patient_id")?;
        if !seen.insert(id) {
            return Err(bad("Select each guarantor once."));
        }
        let row = desk.review(id)?;
        if row["digest"] != item["digest"] || row["status"] != "ready" {
            return Err(stale());
        }
        total = add(total, integer(&row, "amount_cents")?)?;
        rows.push(row);
    }
    let mut p = json!({"day":desk.book.day,"rows":rows,"total_cents":total});
    p["digest"] = json!(sha256_hex(&p.to_string()));
    Ok(p)
}
pub(super) async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(calculate(&c, &v)?))
}
pub(super) async fn apply(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "request",
            "digest",
            "expected_cents",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, RUN, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let review = calculate(&tx, &v["request"])?;
    if review["digest"] != v["digest"] || review["total_cents"] != v["expected_cents"] {
        return Err(stale());
    }
    let rows = review["rows"].as_array().unwrap();
    let batch = create(
        &tx,
        RUN,
        json!({"request_id":v["request_id"],"fingerprint":fp,"day":review["day"],"digest":review["digest"],"total_cents":review["total_cents"],"count":rows.len()}),
    )?;
    for row in rows {
        let label = if row["policy"]["method"] == "flat" {
            "Billing fee"
        } else {
            "Finance charge"
        };
        let amount = integer(row, "amount_cents")?;
        let ledger = insert(
            &tx,
            "ledger",
            json!({"kind":"adjustment","patient_id":row["patient_id"],"service_date":review["day"],
          "overdue_batch_id":batch["id"],"description":format!("{label} · Overdue balance · {}",text(row,"day")?),"amount_cents":amount}),
        )?;
        let mut entry = row.clone();
        entry["ledger_id"] = ledger["id"].clone();
        entry["batch_id"] = batch["id"].clone();
        entry["status"] = json!("posted");
        create(&tx, CHARGE, entry)?;
    }
    tx.commit()?;
    Ok(Json(batch))
}
pub(super) async fn offset(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "charge_id",
            "ledger_id",
            "amount_cents",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, VOID, &v)?;
    if let Some(r) = old {
        return Ok(Json(r));
    }
    let reason = line(&v, "reason", 500)?;
    let charge_id = integer(&v, "charge_id")?;
    let fee = record(&tx, CHARGE, charge_id)?;
    let head = integer(&fee, "patient_id")?;
    let id = integer(&fee, "ledger_id")?;
    let amount = integer(&fee, "amount_cents")?;
    if fee["ledger_id"] != v["ledger_id"]
        || fee["amount_cents"] != v["amount_cents"]
        || list(&tx, VOID)?.iter().any(|e| e["charge_id"] == charge_id)
    {
        return Err(stale());
    }
    let original = workflow::on_patient(&tx, head, "ledger", id)?;
    if original["overdue_batch_id"] != fee["batch_id"]
        || original["amount_cents"] != amount
        || original["kind"] != "adjustment"
    {
        return Err(stale());
    }
    let applied = list(&tx, "allocations")?
        .iter()
        .any(|r| r["charge_id"] == id && r["status"] == "active");
    let planned = list(&tx, "payment_plans")?.iter().any(|p| {
        p["status"] == "active"
            && p["charge_snapshots"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|l| l["id"] == id)
    });
    if applied || planned {
        return Err(conflict(
            "Review the payment allocations or active installment plan before correcting this charge.",
        ));
    }
    let day = Local::now().date_naive();
    let credit = insert(
        &tx,
        "ledger",
        json!({"kind":"adjustment","patient_id":head,"amount_cents":-amount,"service_date":day,
        "overdue_batch_id":fee["batch_id"],"overdue_offset_id":id,"description":format!("Correction · Overdue charge #{id}")}),
    )?;
    let offset = insert(
        &tx,
        "allocations",
        json!({"patient_id":head,"charge_id":id,"credit_id":credit["id"],"amount_cents":amount,"status":"active","system_kind":"overdue","effective_date":day}),
    )?;
    let result = create(
        &tx,
        VOID,
        json!({"charge_id":charge_id,"batch_id":fee["batch_id"],"patient_id":head,"ledger_id":id,"credit_id":credit["id"],
        "allocation_id":offset["id"],"amount_cents":amount,"day":day,"reason":reason,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
