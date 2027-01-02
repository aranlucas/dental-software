use super::*;
use std::collections::HashSet;

pub(super) fn defaults(k: &str, v: &mut Value) {
    let values = match k {
        "insurance_plans" => {
            json!({"annual_max_cents":0,"deductible_cents":0,"coverage_percent":0,"is_medical":false})
        }
        "enrollments" => json!({"relationship":"self","priority":1,"end_date":""}),
        _ => json!({}),
    };
    for (key, value) in values.as_object().unwrap() {
        if v.get(key).is_none() {
            v[key] = value.clone();
        }
    }
}

fn money(v: &Value, key: &str) -> ApiResult<i64> {
    let n = integer(v, key)?;
    if !(0..=100_000_000).contains(&n) {
        return Err(bad("Money values must be between 0 and 100,000,000 cents"));
    }
    Ok(n)
}

pub(super) fn validate(c: &Connection, k: &str, v: &Value, id: i64) -> ApiResult<()> {
    match k {
        "insurance_plans" => {
            if v.get("is_medical").is_some_and(|value| !value.is_boolean()) {
                return Err(bad("Medical plan classification must be boolean"));
            }
            text(v, "carrier")?;
            text(v, "plan_name")?;
            money(v, "annual_max_cents")?;
            money(v, "deductible_cents")?;
            if !(0..=100).contains(&integer(v, "coverage_percent")?) {
                return Err(bad("Coverage percent must be 0–100"));
            }
        }
        "enrollments" => {
            reference(c, v, "patient_id", "patients")?;
            reference(c, v, "plan_id", "insurance_plans")?;
            if id == 0 {
                payers::available(c, integer(v, "plan_id")?)?;
            }
            text(v, "subscriber_name")?;
            text(v, "subscriber_id")?;
            choice(v, "relationship", &["self", "spouse", "child", "other"])?;
            if integer(v, "priority")? < 1 {
                return Err(bad("Insurance priority must be positive"));
            }
            let start = date(v, "effective_date")?;
            let end = v["end_date"]
                .as_str()
                .ok_or_else(|| bad("End date must be text"))?;
            if !end.is_empty() && date(v, "end_date")? < start {
                return Err(bad("End date must follow effective date"));
            }
            let end_date = if end.is_empty() {
                NaiveDate::MAX
            } else {
                date(v, "end_date")?
            };
            for other in patient_records(c, "enrollments", integer(v, "patient_id")?)? {
                if other["id"] == id {
                    continue;
                }
                let other_end = if other["end_date"].as_str().unwrap_or("").is_empty() {
                    NaiveDate::MAX
                } else {
                    date(&other, "end_date")?
                };
                if start <= other_end
                    && date(&other, "effective_date")? <= end_date
                    && (other["priority"] == v["priority"]
                        || (other["plan_id"] == v["plan_id"]
                            && other["subscriber_id"] == v["subscriber_id"]))
                {
                    return Err(conflict(
                        "Overlapping enrollments must have distinct coverage and priorities",
                    ));
                }
            }
        }
        // These records are constructed only by the dedicated atomic workflow handlers.
        "claims" | "treatment_plans" => {
            reference(c, v, "patient_id", "patients")?;
            if !v["lines"].as_array().is_some_and(|a| !a.is_empty()) {
                return Err(bad("Snapshot lines required"));
            }
            money(v, "total_cents")?;
        }
        _ => return Err(bad("Unknown finance collection")),
    }
    Ok(())
}

pub(super) fn selected_lines(
    c: &Connection,
    v: &Value,
    statuses: &[&str],
) -> ApiResult<(Vec<Value>, i64)> {
    reference(c, v, "patient_id", "patients")?;
    let ids = v["procedure_ids"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 100)
        .ok_or_else(|| bad("Select 1–100 procedures"))?;
    let mut seen = HashSet::new();
    let mut lines = Vec::new();
    let mut total: i64 = 0;
    for value in ids {
        let id = value
            .as_i64()
            .ok_or_else(|| bad("Procedure IDs must be integers"))?;
        if !seen.insert(id) {
            return Err(bad("Duplicate procedure IDs"));
        }
        let p = record(c, "procedures", id)?;
        if p["patient_id"] != v["patient_id"] {
            return Err(bad("Procedure belongs to another patient"));
        }
        if !statuses.contains(&p["status"].as_str().unwrap_or("")) {
            return Err(conflict(
                "Procedure status is not eligible for this workflow",
            ));
        }
        total = total
            .checked_add(integer(&p, "fee_cents")?)
            .ok_or_else(|| bad("Total exceeds supported range"))?;
        if total > 100_000_000 {
            return Err(bad("Total exceeds 100,000,000 cents"));
        }
        lines.push(json!({"procedure_id":id,"code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"fee_cents":p["fee_cents"]}));
    }
    Ok((lines, total))
}

pub(super) fn coverage_contains(enrollment: &Value, service: NaiveDate) -> ApiResult<bool> {
    Ok(service >= date(enrollment, "effective_date")?
        && (enrollment["end_date"].as_str().unwrap_or("").is_empty()
            || service <= date(enrollment, "end_date")?))
}
fn member_aliases(enrollment: &Value, revisions: &[Value]) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Some(s) = enrollment["subscriber_id"].as_str() {
        ids.insert(s.to_owned());
    }
    for r in revisions
        .iter()
        .filter(|r| r["enrollment_id"] == enrollment["id"])
    {
        for key in ["before", "after"] {
            if let Some(s) = r[key]["subscriber_id"].as_str() {
                ids.insert(s.to_owned());
            }
        }
    }
    ids
}

pub(super) async fn create_claim(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let item = create_draft(&tx, &v)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(super) fn create_draft(tx: &Connection, v: &Value) -> ApiResult<Value> {
    reference(tx, v, "enrollment_id", "enrollments")?;
    let enrollment = record(tx, "enrollments", integer(v, "enrollment_id")?)?;
    if enrollment["patient_id"] != v["patient_id"] {
        return Err(bad("Enrollment belongs to another patient"));
    }
    let service_date = if v.get("service_date").is_some() {
        date(v, "service_date")?
    } else {
        Local::now().date_naive()
    };
    if service_date > Local::now().date_naive() {
        return Err(bad("Claim service date cannot be in the future"));
    }
    if service_date < date(&enrollment, "effective_date")?
        || (!enrollment["end_date"].as_str().unwrap_or("").is_empty()
            && service_date > date(&enrollment, "end_date")?)
    {
        return Err(bad("Enrollment does not cover the claim service date"));
    }
    let plan_id = integer(&enrollment, "plan_id")?;
    let plan = record(tx, "insurance_plans", plan_id)?;
    let (lines, total) = selected_lines(tx, v, &["completed"])?;
    if discounts::has_discount(tx, &lines)? {
        return Err(conflict(
            "Review the self-pay adjustment in Account → Case discounts before billing insurance.",
        ));
    }
    if memberships::benefits::has_discount(tx, &lines)? {
        return Err(conflict(
            "Review the self-pay discount in Account → Membership benefits before billing insurance.",
        ));
    }
    if v.get("expected_lines").is_some() && v["expected_lines"].as_array() != Some(&lines) {
        return Err(conflict(
            "Service details changed. Refresh before creating the claim.",
        ));
    }
    let predeterminations = predet::matching(tx, &enrollment, service_date, &lines)?;
    let authorizations = revenue::matching_approvals(tx, &enrollment, service_date, &lines)?;
    let revisions = list(tx, "enrollment_revisions")?;
    let enrollments = list(tx, "enrollments")?;
    let target_aliases = member_aliases(&enrollment, &revisions);
    for claim in list(tx, "claims")? {
        if claim["status"] == "void" {
            continue;
        }
        let existing_plan = claim["plan_id"]
            .as_i64()
            .or_else(|| claim["enrollment_snapshot"]["plan_id"].as_i64());
        let same_enrollment = claim["enrollment_id"] == v["enrollment_id"];
        let prior = enrollments
            .iter()
            .find(|e| e["id"] == claim["enrollment_id"])
            .unwrap_or(&claim["enrollment_snapshot"]);
        let mut prior_aliases = member_aliases(prior, &revisions);
        if let Some(s) = claim["enrollment_snapshot"]["subscriber_id"].as_str() {
            prior_aliases.insert(s.to_owned());
        }
        let same_coverage =
            existing_plan == Some(plan_id) && !prior_aliases.is_disjoint(&target_aliases);
        if claim["patient_id"] != v["patient_id"] || (!same_enrollment && !same_coverage) {
            continue;
        }
        if claim["lines"].as_array().is_some_and(|prior| {
            prior.iter().any(|old| {
                lines
                    .iter()
                    .any(|line| line["procedure_id"] == old["procedure_id"])
            })
        }) {
            return Err(conflict(
                "A selected procedure already belongs to a non-void claim for this insurance coverage",
            ));
        }
    }
    let coverage_order =
        claim_outcomes::coverage_order(tx, integer(v, "patient_id")?, service_date)?;
    let item = insert(
        tx,
        "claims",
        json!({"patient_id":v["patient_id"],"enrollment_id":v["enrollment_id"],"plan_id":plan_id,"plan_snapshot":plan,"priority":enrollment["priority"],"coverage_order_snapshot":coverage_order,"service_date":service_date.to_string(),"enrollment_snapshot":enrollment,"procedure_ids":v["procedure_ids"],"lines":lines,"total_cents":total,"status":"draft","transmission":"manual tracking only","authorizations":authorizations,"predeterminations":predeterminations}),
    )?;
    Ok(item)
}

pub(super) async fn claim_status(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut patch);
    let target = text(&patch, "status")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let claim = set_status(&tx, id, target)?;
    tx.commit()?;
    Ok(Json(claim))
}

pub(super) fn set_status(tx: &Connection, id: i64, target: &str) -> ApiResult<Value> {
    let mut claim = record(tx, "claims", id)?;
    let current = text(&claim, "status")?;
    if !matches!(
        (current, target),
        ("draft", "ready") | ("ready", "submitted") | ("draft" | "ready", "void")
    ) {
        return Err(conflict(
            "Invalid claim transition; use receipt to record payment",
        ));
    }
    if current == "ready" && exchange::reserved(tx, id)? {
        return Err(conflict(
            "This claim is in a prepared test file. Record or retire the file before changing the claim.",
        ));
    }
    if target == "submitted" {
        evidence::gate(tx, &claim)?;
    }
    if target != "void" {
        cob::packet(tx, &claim)?;
        let enrollment = record(tx, "enrollments", integer(&claim, "enrollment_id")?)?;
        if !coverage_contains(&enrollment, date(&claim, "service_date")?)? {
            return Err(conflict(
                "Current enrollment no longer covers this claim date; resolve coverage or void the pending claim",
            ));
        }
    }
    claim["status"] = json!(target);
    claim["updated_at"] = json!(Utc::now().to_rfc3339());
    save(tx, "claims", id, &claim)?;
    audit(tx, &format!("claim_{target}"), "claims", id)?;
    Ok(claim)
}

pub(super) async fn receive_claim(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let amount = money(&v, "amount_cents")?;
    if amount == 0 {
        return Err(bad("Insurance payment must be positive"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let claim = apply_receipt(&tx, id, amount, None)?;
    tx.commit()?;
    Ok(Json(claim))
}

pub(super) fn apply_receipt(
    tx: &Connection,
    id: i64,
    amount: i64,
    remit: Option<(&str, &str, &str)>,
) -> ApiResult<Value> {
    if amount <= 0 {
        return Err(bad("Insurance payment must be positive"));
    }
    let mut claim = record(tx, "claims", id)?;
    let zero_response =
        claim["status"] == "received" && claim["paid_cents"] == 0 && claim["payment_id"].is_null();
    if claim["status"] != "submitted" && !zero_response {
        return Err(conflict(
            "Only a submitted claim or a zero-response claim without a receipt may receive its first payment",
        ));
    }
    if amount > integer(&claim, "total_cents")? {
        return Err(bad("Payment exceeds billed amount"));
    }
    let mut entry = json!({"patient_id":claim["patient_id"],"kind":"payment","amount_cents":amount,"description":format!("Insurance payment for claim #{id}"),"claim_id":id});
    if let Some((reference, received, method)) = remit {
        entry["service_date"] = json!(received);
        entry["payment_method"] = json!(method);
        entry["remittance_reference"] = json!(reference);
    }
    let payment = insert(tx, "ledger", entry)?;
    claim["status"] = json!("received");
    claim["received_at"] = json!(Utc::now().to_rfc3339());
    claim["paid_cents"] = json!(amount);
    claim["gross_paid_cents"] = json!(amount);
    claim["returned_cents"] = json!(0);
    claim["payment_id"] = payment["id"].clone();
    if zero_response {
        claim["outcome_id"] = Value::Null;
        claim["outcome_reconciliation_required"] = json!(true);
    }
    save(tx, "claims", id, &claim)?;
    audit(tx, "claim_received", "claims", id)?;
    Ok(claim)
}

pub(super) async fn save_plan(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    text(&v, "name")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (lines, total) = selected_lines(&tx, &v, &["planned", "accepted"])?;
    let item = insert(
        &tx,
        "treatment_plans",
        json!({"patient_id":v["patient_id"],"name":v["name"],"lines":lines,"total_cents":total,"status":"saved"}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn insurance_plan_rejects_invalid_coverage_and_money() {
        let c = Connection::open_in_memory().unwrap();
        for patch in [
            json!({"coverage_percent":101}),
            json!({"annual_max_cents":-1}),
            json!({"deductible_cents":"100"}),
        ] {
            let mut v = json!({"carrier":"Example","plan_name":"Example plan"});
            defaults("insurance_plans", &mut v);
            for (k, value) in patch.as_object().unwrap() {
                v[k] = value.clone();
            }
            assert!(validate(&c, "insurance_plans", &v, 0).is_err());
        }
    }
}

#[cfg(test)]
mod workflow_tests {
    use super::*;
    fn ok<T>(result: ApiResult<T>) -> T {
        result.unwrap_or_else(|e| panic!("{}: {}", e.0, e.1))
    }
    fn fixture() -> (Db, i64, i64, i64) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Test"})));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Demo","plan_name":"Demo"}),
        ));
        let enrollment = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_name":"Test","subscriber_id":"S1","effective_date":"2020-01-01"}),
        ));
        let procedure = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":p["id"],"code":"DEMO","description":"Example","fee_cents":10000}),
        ));
        (
            Arc::new(Mutex::new(c)),
            p["id"].as_i64().unwrap(),
            enrollment["id"].as_i64().unwrap(),
            procedure["id"].as_i64().unwrap(),
        )
    }
    #[tokio::test]
    async fn claim_receipt_is_atomic_and_cannot_post_twice() {
        let (db, p, enrollment, procedure) = fixture();
        let _ =
            ok(super::super::complete(State(db.clone()), Path(procedure), HeaderMap::new()).await);
        let payload =
            json!({"patient_id":p,"enrollment_id":enrollment,"procedure_ids":[procedure]});
        let (_, Json(claim)) =
            ok(create_claim(State(db.clone()), HeaderMap::new(), Json(payload.clone())).await);
        assert!(
            create_claim(State(db.clone()), HeaderMap::new(), Json(payload))
                .await
                .is_err()
        );
        let id = claim["id"].as_i64().unwrap();
        assert!(
            receive_claim(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"amount_cents":5000}))
            )
            .await
            .is_err()
        );
        for status in ["ready", "submitted"] {
            let _ = ok(claim_status(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"status":status})),
            )
            .await);
        }
        assert!(
            receive_claim(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"amount_cents":10001}))
            )
            .await
            .is_err()
        );
        let _ = ok(receive_claim(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"amount_cents":5000})),
        )
        .await);
        assert!(
            receive_claim(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"amount_cents":5000}))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        let ledger = ok(list(&c, "ledger"));
        assert_eq!(ledger.len(), 2);
        assert_eq!(ledger[1]["amount_cents"], -5000);
        assert_eq!(ledger[1]["claim_id"], id);
    }
    #[tokio::test]
    async fn treatment_plan_keeps_immutable_fee_snapshot() {
        let (db, p, _, procedure) = fixture();
        let (_, Json(plan)) = ok(save_plan(
            State(db.clone()),
            HeaderMap::new(),
            Json(json!({"patient_id":p,"name":"Option A","procedure_ids":[procedure]})),
        )
        .await);
        let _ = ok(super::super::update(
            State(db.clone()),
            Path(("procedures".into(), procedure)),
            HeaderMap::new(),
            Json(json!({"fee_cents":20000})),
        )
        .await);
        let c = ok(lock(&db));
        let stored = ok(record(&c, "treatment_plans", plan["id"].as_i64().unwrap()));
        assert_eq!(stored["total_cents"], 10000);
        assert_eq!(stored["lines"][0]["fee_cents"], 10000);
    }
}
