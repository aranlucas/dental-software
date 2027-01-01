//! Audited procedure breakdowns of manually recorded claim responses.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Line {
    procedure_id: i64,
    payment_cents: i64,
    writeoff_cents: i64,
    deductible_cents: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RecordOutcome {
    expected: Value,
    revision: i64,
    lines: Vec<Line>,
    note: String,
}
pub(super) fn latest(events: &[Value], claim_id: i64) -> Option<&Value> {
    events
        .iter()
        .filter(|e| e["claim_id"] == claim_id)
        .max_by_key(|e| e["revision"].as_i64().unwrap_or(0))
}
pub(super) fn coverage_order(
    c: &Connection,
    patient_id: i64,
    service: NaiveDate,
) -> ApiResult<Value> {
    let mut order = Vec::new();
    for e in list(c, "enrollments")? {
        if e["patient_id"] == patient_id && finance::coverage_contains(&e, service)? {
            order.push(json!({"enrollment_id":e["id"],"priority":e["priority"]}));
        }
    }
    order.sort_by_key(|e| {
        (
            e["priority"].as_i64().unwrap_or(0),
            e["enrollment_id"].as_i64().unwrap_or(0),
        )
    });
    Ok(json!(order))
}
pub(super) fn order_matches(c: &Connection, event: &Value) -> ApiResult<bool> {
    let captured = &event["claim_snapshot"]["coverage_order_snapshot"];
    Ok(captured.is_array()
        && *captured
            == coverage_order(
                c,
                integer(event, "patient_id")?,
                date(event, "service_date")?,
            )?)
}
pub(super) async fn detail(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let claim = record(&c, "claims", id)?;
    let mut events: Vec<_> = list(&c, "claim_outcomes")?
        .into_iter()
        .filter(|e| e["claim_id"] == id)
        .collect();
    events.sort_by_key(|e| std::cmp::Reverse(e["revision"].as_i64().unwrap_or(0)));
    let payments: Vec<_> = list(&c, "ledger")?
        .into_iter()
        .filter(|p| p["claim_id"] == id && p["kind"] == "payment")
        .collect();
    let supplemental_receipts: Vec<_> = list(&c, "claim_supplemental_receipts")?
        .into_iter()
        .filter(|r| r["claim_id"] == id)
        .collect();
    let returns: Vec<_> = list(&c, "refunds")?
        .into_iter()
        .filter(|r| r["claim_id"] == id && r["recipient_type"] == "payer")
        .collect();
    Ok(Json(
        json!({"financial_warning":claim_receipts::check_legacy_returns(&c,&claim).err().map(|e|e.1),"returns":returns,"claim":claim,"revision":events.first().and_then(|e|e["revision"].as_i64()).unwrap_or(0),"events":events,"payments":payments,"supplemental_receipts":supplemental_receipts}),
    ))
}
pub(super) async fn record_outcome(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<RecordOutcome>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let event = apply(&tx, id, q, false)?;
    tx.commit()?;
    Ok(Json(event))
}

pub(super) fn apply(
    tx: &Connection,
    id: i64,
    mut q: RecordOutcome,
    writeoffs_posted: bool,
) -> ApiResult<Value> {
    if q.note.trim().is_empty() || q.note.chars().count() > 2000 {
        return Err(bad("Source / correction note required (1–2000 characters)"));
    }
    if q.revision < 0 {
        return Err(bad("Revision must be nonnegative"));
    }
    let mut claim = record(tx, "claims", id)?;
    if !matches!(claim["status"].as_str(), Some("submitted" | "received")) {
        return Err(conflict(
            "Submit the claim before recording a payer response",
        ));
    }
    let events = list(tx, "claim_outcomes")?;
    let prior = latest(&events, id);
    if q.expected != claim || prior.and_then(|e| e["revision"].as_i64()).unwrap_or(0) != q.revision
    {
        return Err(conflict("Claim or breakdown changed; reload before saving"));
    }
    claim_receipts::check_legacy_returns(tx, &claim)?;
    let claim_lines = claim["lines"]
        .as_array()
        .ok_or_else(|| bad("Claim has no procedure lines"))?;
    let fees: HashMap<_, _> = claim_lines
        .iter()
        .map(|l| Ok((integer(l, "procedure_id")?, integer(l, "fee_cents")?)))
        .collect::<ApiResult<_>>()?;
    if q.lines.len() != fees.len() || q.lines.is_empty() {
        return Err(bad("Include every claim procedure exactly once"));
    }
    let mut seen = HashSet::new();
    let mut total = 0i64;
    for l in &q.lines {
        let fee = fees
            .get(&l.procedure_id)
            .ok_or_else(|| bad("Procedure does not belong to this claim"))?;
        if !seen.insert(l.procedure_id) {
            return Err(bad("Duplicate procedure breakdown"));
        }
        for n in [l.payment_cents, l.writeoff_cents, l.deductible_cents] {
            if !(0..=100_000_000).contains(&n) {
                return Err(bad("Breakdown amounts must be 0–100,000,000 cents"));
            }
        }
        if l.payment_cents + l.writeoff_cents + l.deductible_cents > *fee {
            return Err(bad(
                "Payment, reported write-off and deductible exceed the claim procedure fee",
            ));
        }
        total = total
            .checked_add(l.payment_cents)
            .ok_or_else(|| bad("Payment total overflow"))?;
    }
    if claim["status"] == "submitted" && total != 0 {
        return Err(conflict(
            "Record the insurance receipt first, then reconcile its procedure breakdown",
        ));
    }
    if claim["status"] == "received" && total != claim["paid_cents"].as_i64().unwrap_or(0) {
        return Err(bad(
            "Procedure payments must equal the recorded claim receipt",
        ));
    }
    q.lines.sort_by_key(|l| l.procedure_id);
    let lines = serde_json::to_value(q.lines).map_err(|_| bad("Invalid breakdown"))?;
    if prior.is_some_and(|e| e["lines"] == lines && e["note"] == q.note.trim()) {
        return Err(bad(
            "Change a procedure amount or source note to record a correction",
        ));
    }
    let revision = q
        .revision
        .checked_add(1)
        .ok_or_else(|| bad("Revision limit"))?;
    let actor = auth::actor_snapshot();
    let event = insert(
        tx,
        "claim_outcomes",
        json!({"patient_id":claim["patient_id"],"claim_id":id,"enrollment_id":claim["enrollment_id"],"service_date":claim["service_date"],"revision":revision,"previous_id":prior.map(|e|e["id"].clone()),"claim_snapshot":claim,"lines":lines,"note":q.note.trim(),"actor":actor,"source":"staff_recorded_claim_response","writeoffs_posted":writeoffs_posted}),
    )?;
    if claim["status"] == "submitted" {
        claim["status"] = json!("received");
        claim["paid_cents"] = json!(0);
        claim["payment_id"] = Value::Null;
        claim["received_at"] = json!(Utc::now().to_rfc3339());
    }
    claim["outcome_reconciliation_required"] = json!(false);
    claim["outcome_revision"] = json!(revision);
    claim["outcome_id"] = event["id"].clone();
    save(tx, "claims", id, &claim)?;
    audit(tx, "claim_outcome_recorded", "claims", id)?;
    Ok(event)
}
pub(super) fn validate(v: &Value) -> ApiResult<()> {
    if integer(v, "claim_id")? < 1 || integer(v, "revision")? < 1 {
        return Err(bad("Invalid claim outcome"));
    }
    Ok(())
}
pub(super) fn resolve(
    c: &Connection,
    event_id: i64,
    patient_id: i64,
    enrollment_id: i64,
    service: &str,
    procedure_id: i64,
) -> ApiResult<Value> {
    let event = record(c, "claim_outcomes", event_id)?;
    if !order_matches(c, &event)? {
        return Err(conflict(
            "Claim coverage order differs or was not captured; use reviewed manual planning inputs",
        ));
    }
    let claim_id = integer(&event, "claim_id")?;
    let claim = record(c, "claims", claim_id)?;
    if event["patient_id"] != patient_id
        || event["enrollment_id"] != enrollment_id
        || event["service_date"] != service
        || claim["status"] != "received"
        || claim["outcome_id"] != event_id
    {
        return Err(conflict(
            "Recorded claim breakdown changed or does not match this procedure coverage/date; reload planning",
        ));
    }
    claim_receipts::check_legacy_returns(c, &claim)?;
    let line = event["lines"]
        .as_array()
        .and_then(|a| a.iter().find(|l| l["procedure_id"] == procedure_id))
        .ok_or_else(|| bad("Recorded breakdown has no matching procedure"))?;
    Ok(
        json!({"event_id":event_id,"claim_id":claim_id,"revision":event["revision"],"line":line,"note":event["note"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Db, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(
            &c,
            "patients",
            json!({"name":"Claim outcome fixture"}),
        ));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Fixture","plan_name":"Fixture","annual_max_cents":100000,"coverage_percent":80,"deductible_cents":0}),
        ));
        let e = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_id":"F1","subscriber_name":"Fixture","effective_date":"2020-01-01"}),
        ));
        let mut lines = Vec::new();
        for _ in 0..2 {
            let proc = ok(insert(
                &c,
                "procedures",
                json!({"patient_id":p["id"],"code":"FIX","description":"Fixture","fee_cents":10000}),
            ));
            lines.push(json!({"procedure_id":proc["id"],"fee_cents":10000,"code":"FIX","description":"Fixture"}));
        }
        let claim = ok(insert(
            &c,
            "claims",
            json!({"patient_id":p["id"],"enrollment_id":e["id"],"plan_id":plan["id"],"plan_snapshot":plan,"enrollment_snapshot":e,"service_date":"2026-01-01","priority":1,"coverage_order_snapshot":[{"enrollment_id":e["id"],"priority":1}],"status":"submitted","total_cents":20000,"lines":lines}),
        ));
        (Arc::new(Mutex::new(c)), claim)
    }
    fn request(claim: &Value, revision: i64, amounts: [i64; 2]) -> RecordOutcome {
        serde_json::from_value(json!({"expected":claim,"revision":revision,"note":"Payer reference fixture","lines":claim["lines"].as_array().unwrap().iter().enumerate().map(|(i,l)|json!({"procedure_id":l["procedure_id"],"payment_cents":amounts[i],"writeoff_cents":0,"deductible_cents":0})).collect::<Vec<_>>()})).unwrap()
    }
    #[tokio::test]
    async fn received_breakdown_reconciles_revisions_and_planning_sources() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        let Json(paid) = ok(finance::receive_claim(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"amount_cents":5000})),
        )
        .await);
        assert!(
            record_outcome(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&paid, 0, [4000, 2000]))
            )
            .await
            .is_err()
        );
        let Json(first) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&paid, 0, [4000, 1000])),
        )
        .await);
        assert!(
            record_outcome(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&paid, 0, [3000, 2000]))
            )
            .await
            .is_err()
        );
        let current = {
            let c = ok(lock(&db));
            ok(record(&c, "claims", id))
        };
        let build = |event: &Value| json!({"patient_id":paid["patient_id"],"service_date":"2026-01-01","procedure_ids":paid["lines"].as_array().unwrap().iter().map(|l|l["procedure_id"].clone()).collect::<Vec<_>>(),"coverages":[{"enrollment_id":paid["enrollment_id"],"expected":paid["enrollment_snapshot"],"annual_used_cents":0,"deductible_met_cents":0,"rule":"basic","outcomes":event["lines"].as_array().unwrap().iter().map(|l|{let mut l=l.clone();l["source"]=json!("recorded_claim");l["adjudication_id"]=event["id"].clone();l["note"]=event["note"].clone();l}).collect::<Vec<_>>()}]});
        let body = build(&first);
        let Json(estimate) = ok(coordination::estimate(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(body.clone()).unwrap()),
        )
        .await);
        assert_eq!(
            estimate["coverage_results"][0]["totals"]["insurance_cents"],
            5000
        );
        let mut tampered = body.clone();
        tampered["coverages"][0]["outcomes"][0]["payment_cents"] = json!(4001);
        assert!(
            coordination::estimate(
                State(db.clone()),
                HeaderMap::new(),
                Json(serde_json::from_value(tampered).unwrap())
            )
            .await
            .is_err()
        );
        let Json(second) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&current, 1, [3000, 2000])),
        )
        .await);
        assert_eq!(second["previous_id"], first["id"]);
        assert!(
            coordination::estimate(
                State(db.clone()),
                HeaderMap::new(),
                Json(serde_json::from_value(body).unwrap())
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "claim_outcomes")).len(), 2);
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
        assert!(
            resolve(
                &c,
                second["id"].as_i64().unwrap(),
                999,
                paid["enrollment_id"].as_i64().unwrap(),
                "2026-01-01",
                paid["lines"][0]["procedure_id"].as_i64().unwrap()
            )
            .is_err()
        );
    }
    #[tokio::test]
    async fn zero_response_has_no_payment_and_failed_audit_rolls_back() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        assert!(
            record_outcome(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&claim, 0, [1, 0]))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_response BEFORE INSERT ON audit WHEN NEW.action='claim_outcome_recorded' BEGIN SELECT RAISE(ABORT,'fixture rollback'); END;").unwrap();
        }
        assert!(
            record_outcome(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&claim, 0, [0, 0]))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "claims", id)), claim);
            assert!(ok(list(&c, "claim_outcomes")).is_empty());
            c.execute_batch("DROP TRIGGER fail_response;").unwrap();
        }
        let _ = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&claim, 0, [0, 0])),
        )
        .await);
        let c = ok(lock(&db));
        let current = ok(record(&c, "claims", id));
        assert_eq!(current["status"], "received");
        assert_eq!(current["paid_cents"], 0);
        assert!(current["payment_id"].is_null());
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn first_payment_after_zero_response_invalidates_breakdown_until_reconciled() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        let Json(zero) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&claim, 0, [0, 0])),
        )
        .await);
        let Json(paid) = ok(finance::receive_claim(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"amount_cents":5000})),
        )
        .await);
        assert_eq!(paid["outcome_reconciliation_required"], true);
        assert!(paid["outcome_id"].is_null());
        {
            let c = ok(lock(&db));
            assert!(
                resolve(
                    &c,
                    zero["id"].as_i64().unwrap(),
                    claim["patient_id"].as_i64().unwrap(),
                    claim["enrollment_id"].as_i64().unwrap(),
                    "2026-01-01",
                    claim["lines"][0]["procedure_id"].as_i64().unwrap()
                )
                .is_err()
            );
        }
        assert!(
            finance::receive_claim(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"amount_cents":5000}))
            )
            .await
            .is_err()
        );
        let Json(reconciled) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&paid, 1, [3000, 2000])),
        )
        .await);
        assert_eq!(reconciled["revision"], 2);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
        assert_eq!(
            ok(record(&c, "claims", id))["outcome_reconciliation_required"],
            false
        );
    }
    #[tokio::test]
    async fn reordered_coverage_prevents_automatic_reuse() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        let Json(event) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&claim, 0, [0, 0])),
        )
        .await);
        let c = ok(lock(&db));
        assert!(ok(order_matches(&c, &event)));
        let eid = claim["enrollment_id"].as_i64().unwrap();
        let mut enrollment = ok(record(&c, "enrollments", eid));
        enrollment["priority"] = json!(2);
        ok(save(&c, "enrollments", eid, &enrollment));
        assert!(!ok(order_matches(&c, &event)));
        assert!(
            resolve(
                &c,
                event["id"].as_i64().unwrap(),
                claim["patient_id"].as_i64().unwrap(),
                eid,
                "2026-01-01",
                claim["lines"][0]["procedure_id"].as_i64().unwrap()
            )
            .is_err()
        );
    }
    #[tokio::test]
    async fn breakdown_rejects_duplicate_missing_foreign_and_excess_lines() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        for variant in 0..5 {
            let mut q = request(&claim, 0, [0, 0]);
            match variant {
                0 => {
                    q.lines.pop();
                }
                1 => q.lines[1].procedure_id = q.lines[0].procedure_id,
                2 => q.lines[0].procedure_id = 999,
                3 => q.lines[0].writeoff_cents = 10001,
                _ => q.lines[0].deductible_cents = -1,
            };
            assert!(
                record_outcome(State(db.clone()), Path(id), HeaderMap::new(), Json(q))
                    .await
                    .is_err()
            );
        }
        let c = ok(lock(&db));
        assert!(ok(list(&c, "claim_outcomes")).is_empty());
        assert_eq!(ok(record(&c, "claims", id)), claim);
    }
}
