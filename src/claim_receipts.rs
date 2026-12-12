//! Positive supplemental receipts. Each creates one immutable ledger credit.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    expected: Value,
    request_id: String,
    amount_cents: i64,
    received_on: String,
    note: String,
}
pub(super) async fn supplemental(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Receipt>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if !(16..=128).contains(&q.request_id.len())
        || !q
            .request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(bad(
            "Request ID must be 16–128 ASCII letters, digits, hyphens or underscores",
        ));
    }
    if !(1..=100_000_000).contains(&q.amount_cents) {
        return Err(bad("Receipt must be 1–100,000,000 cents"));
    }
    if q.note.trim().is_empty() || q.note.chars().count() > 2000 {
        return Err(bad(
            "Payer reference / source note required (1–2000 characters)",
        ));
    }
    let received = date(&json!({"date":q.received_on}), "date")?;
    if received.to_string() != q.received_on || received > Local::now().date_naive() {
        return Err(bad(
            "Receipt date must be canonical YYYY-MM-DD and not in the future",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    for previous in list(&tx, "claim_supplemental_receipts")? {
        if previous["request_id"] == q.request_id {
            if previous["claim_id"] == id
                && previous["amount_cents"] == q.amount_cents
                && previous["received_on"] == q.received_on
                && previous["note"] == q.note.trim()
            {
                return Ok(Json(previous));
            }
            return Err(conflict(
                "Request ID already belongs to a different receipt",
            ));
        }
    }
    let before = record(&tx, "claims", id)?;
    if before != q.expected {
        return Err(conflict(
            "Claim changed; reopen the supplemental receipt form",
        ));
    }
    if before["status"] != "received" || before["payment_id"].is_null() {
        return Err(conflict(
            "Record the claim's first positive receipt before adding a supplemental receipt",
        ));
    }
    if received < date(&before, "service_date")? {
        return Err(bad("Receipt date precedes the claim service date"));
    }
    let paid = integer(&before, "paid_cents")?;
    let (gross, returned) = totals(&tx, &before)?;
    let total = paid
        .checked_add(q.amount_cents)
        .ok_or_else(|| bad("Receipt total overflow"))?;
    if total > integer(&before, "total_cents")? {
        return Err(bad("Net insurance receipts exceed the billed claim amount"));
    }
    let payment = insert(
        &tx,
        "ledger",
        json!({"patient_id":before["patient_id"],"kind":"payment","amount_cents":q.amount_cents,"claim_id":id,"service_date":q.received_on,"description":format!("Supplemental insurance receipt for claim #{id}")}),
    )?;
    let mut after = before.clone();
    after["paid_cents"] = json!(total);
    after["gross_paid_cents"] = json!(
        gross
            .checked_add(q.amount_cents)
            .ok_or_else(|| bad("Receipt total overflow"))?
    );
    after["returned_cents"] = json!(returned);
    after["outcome_id"] = Value::Null;
    after["outcome_reconciliation_required"] = json!(true);
    after["updated_at"] = json!(Utc::now().to_rfc3339());
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let receipt = insert(
        &tx,
        "claim_supplemental_receipts",
        json!({"patient_id":before["patient_id"],"claim_id":id,"payment_id":payment["id"],"request_id":q.request_id,"amount_cents":q.amount_cents,"received_on":q.received_on,"note":q.note.trim(),"claim_before":before,"claim_after":after,"actor":actor,"source":"staff_recorded_receipt"}),
    )?;
    save(&tx, "claims", id, &after)?;
    audit(&tx, "claim_supplemental_received", "claims", id)?;
    tx.commit()?;
    Ok(Json(receipt))
}
/// Older refund entries did not identify the destination of returned insurance funds.
/// Never infer a payer return or rewrite those historical transactions.
pub(super) fn check_legacy_returns(c: &Connection, claim: &Value) -> ApiResult<()> {
    let id = integer(claim, "id")?;
    let ledger = list(c, "ledger")?;
    if ledger
        .iter()
        .any(|p| p["id"] == claim["payment_id"] && p["claim_id"] != id)
    {
        return Err(conflict(
            "Original insurance payment has no matching claim link. Review and reconcile the imported history before changing or reusing this claim.",
        ));
    }
    let payment_ids: std::collections::HashSet<_> = ledger
        .iter()
        .filter(|p| {
            p["kind"] == "payment" && (p["claim_id"] == id || p["id"] == claim["payment_id"])
        })
        .filter_map(|p| p["id"].as_i64())
        .collect();
    if ledger.iter().any(|r| {
        r["kind"] == "refund"
            && r["refund_payment_id"]
                .as_i64()
                .is_some_and(|id| payment_ids.contains(&id))
            && (r["claim_id"] != id || r["refund_recipient_type"] != "payer")
    }) {
        return Err(conflict(
            "Legacy insurance refund has no verified payer destination. Review its recipient and reconcile the imported history before changing or reusing this claim.",
        ));
    }
    Ok(())
}
/// Validate gross receipts, explicit payer returns and the claim's net balance.
pub(super) fn totals(c: &Connection, claim: &Value) -> ApiResult<(i64, i64)> {
    check_legacy_returns(c, claim)?;
    let id = integer(claim, "id")?;
    let mut ledger_paid = 0i64;
    let mut initial_found = false;
    for payment in list(c, "ledger")?
        .iter()
        .filter(|p| p["claim_id"] == id && p["kind"] == "payment")
    {
        initial_found |= payment["id"] == claim["payment_id"];
        let amount = integer(payment, "amount_cents")?;
        if payment["patient_id"] != claim["patient_id"] || amount >= 0 {
            return Err(conflict(
                "Claim receipt ledger is inconsistent; reconcile it before adding a receipt",
            ));
        }
        ledger_paid = ledger_paid
            .checked_sub(amount)
            .ok_or_else(|| bad("Receipt total overflow"))?;
    }
    if !initial_found {
        return Err(conflict("Initial claim receipt is missing from its ledger"));
    }
    let mut returned = 0i64;
    for line in list(c, "ledger")?
        .iter()
        .filter(|p| p["claim_id"] == id && p["kind"] == "refund")
    {
        if line["refund_recipient_type"] != "payer" || line["patient_id"] != claim["patient_id"] {
            return Err(conflict("Claim return ledger is inconsistent"));
        }
        let amount = integer(line, "amount_cents")?;
        if amount <= 0 {
            return Err(conflict("Invalid claim return amount"));
        }
        returned = returned
            .checked_add(amount)
            .ok_or_else(|| bad("Return total overflow"))?;
    }
    if returned > ledger_paid
        || claim["returned_cents"].as_i64().unwrap_or(0) != returned
        || integer(claim, "paid_cents")? != ledger_paid - returned
        || claim
            .get("gross_paid_cents")
            .is_some_and(|n| n.as_i64() != Some(ledger_paid))
    {
        return Err(conflict(
            "Claim totals differ from its receipt and return ledger",
        ));
    }
    Ok((ledger_paid, returned))
}

pub(super) fn validate(c: &Connection, v: &Value) -> ApiResult<()> {
    reference(c, v, "claim_id", "claims")?;
    reference(c, v, "payment_id", "ledger")?;
    if integer(v, "amount_cents")? <= 0 {
        return Err(bad("Positive supplemental receipt required"));
    }
    Ok(())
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
            json!({"name":"Supplemental fixture"}),
        ));
        let procedure = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":p["id"],"code":"FIX","description":"Fixture procedure","fee_cents":10000}),
        ));
        let mut claim = ok(insert(
            &c,
            "claims",
            json!({"patient_id":p["id"],"status":"received","total_cents":10000,"paid_cents":4000,"service_date":"2020-01-01","outcome_id":987,"outcome_revision":1,"lines":[{"procedure_id":procedure["id"],"fee_cents":10000}]}),
        ));
        let payment = ok(insert(
            &c,
            "ledger",
            json!({"patient_id":p["id"],"claim_id":claim["id"],"kind":"payment","amount_cents":4000,"description":"First receipt"}),
        ));
        claim["payment_id"] = payment["id"].clone();
        ok(save(&c, "claims", claim["id"].as_i64().unwrap(), &claim));
        (Arc::new(Mutex::new(c)), claim)
    }
    fn request(claim: &Value, key: &str, amount: i64) -> Receipt {
        Receipt {
            expected: claim.clone(),
            request_id: key.into(),
            amount_cents: amount,
            received_on: Local::now().date_naive().to_string(),
            note: "Payer reference S1".into(),
        }
    }
    #[tokio::test]
    async fn supplemental_receipt_is_idempotent_and_invalidates_old_breakdown() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        let Json(first) = ok(supplemental(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&claim, "receipt-unique-request-01", 3000)),
        )
        .await);
        let Json(replay) = ok(supplemental(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&claim, "receipt-unique-request-01", 3000)),
        )
        .await);
        assert_eq!(first, replay);
        assert!(
            supplemental(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&claim, "receipt-unique-request-01", 2000))
            )
            .await
            .is_err()
        );
        assert!(
            supplemental(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&claim, "receipt-unique-request-02", 1000))
            )
            .await
            .is_err()
        );
        let current = {
            let c = ok(lock(&db));
            let current = ok(record(&c, "claims", id));
            assert_eq!(current["paid_cents"], 7000);
            assert_eq!(current["payment_id"], claim["payment_id"]);
            assert!(current["outcome_id"].is_null());
            assert_eq!(current["outcome_reconciliation_required"], true);
            assert_eq!(ok(list(&c, "ledger")).len(), 2);
            current
        };
        let _ = ok(supplemental(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(&current, "receipt-unique-request-03", 3000)),
        )
        .await);
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "claims", id))["paid_cents"], 10000);
        assert_eq!(ok(list(&c, "claim_supplemental_receipts")).len(), 2);
    }
    #[tokio::test]
    async fn bad_amounts_dates_initial_receipts_and_inconsistent_ledger_are_rejected() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        for amount in [0, -1, 6001, 100000001] {
            assert!(
                supplemental(
                    State(db.clone()),
                    Path(id),
                    HeaderMap::new(),
                    Json(request(&claim, "invalid-receipt-request", amount))
                )
                .await
                .is_err()
            );
        }
        for date in ["2019-01-01", "2999-01-01", "2026-1-1"] {
            let mut q = request(&claim, "invalid-receipt-request", 1);
            q.received_on = date.into();
            assert!(
                supplemental(State(db.clone()), Path(id), HeaderMap::new(), Json(q))
                    .await
                    .is_err()
            );
        }
        let mut inconsistent = claim.clone();
        inconsistent["paid_cents"] = json!(1);
        {
            let c = ok(lock(&db));
            ok(save(&c, "claims", id, &inconsistent));
        }
        assert!(
            supplemental(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&inconsistent, "invalid-receipt-request", 1))
            )
            .await
            .is_err()
        );
        inconsistent["paid_cents"] = claim["paid_cents"].clone();
        inconsistent["payment_id"] = json!(999999);
        {
            let c = ok(lock(&db));
            ok(save(&c, "claims", id, &inconsistent));
        }
        assert!(
            supplemental(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&inconsistent, "invalid-receipt-request", 1))
            )
            .await
            .is_err()
        );
        inconsistent["paid_cents"] = json!(0);
        inconsistent["payment_id"] = Value::Null;
        {
            let c = ok(lock(&db));
            ok(save(&c, "claims", id, &inconsistent));
        }
        assert!(
            supplemental(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&inconsistent, "invalid-receipt-request", 1))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
        assert!(ok(list(&c, "claim_supplemental_receipts")).is_empty());
    }
    #[tokio::test]
    async fn audit_failure_rolls_back_all_records_and_generic_writes_are_blocked() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_supplement BEFORE INSERT ON audit WHEN NEW.action='claim_supplemental_received' BEGIN SELECT RAISE(ABORT,'fixture rollback'); END;").unwrap();
        }
        assert!(
            supplemental(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(&claim, "rollback-receipt-request", 1000))
            )
            .await
            .is_err()
        );
        assert!(
            create(
                State(db.clone()),
                Path("claim_supplemental_receipts".into()),
                HeaderMap::new(),
                Json(json!({}))
            )
            .await
            .is_err()
        );
        assert!(
            update(
                State(db.clone()),
                Path(("claim_supplemental_receipts".into(), 1)),
                HeaderMap::new(),
                Json(json!({}))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "claims", id)), claim);
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
        assert!(ok(list(&c, "claim_supplemental_receipts")).is_empty());
    }
    #[test]
    fn concurrent_distinct_requests_cannot_spend_the_same_expected_state() {
        let (db, claim) = fixture();
        let id = claim["id"].as_i64().unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let workers: Vec<_> = [
            "concurrent-receipt-request-a",
            "concurrent-receipt-request-b",
        ]
        .into_iter()
        .map(|key| {
            let db = db.clone();
            let claim = claim.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .build()
                    .unwrap();
                barrier.wait();
                runtime.block_on(supplemental(
                    State(db),
                    Path(id),
                    HeaderMap::new(),
                    Json(request(&claim, key, 4000)),
                ))
            })
        })
        .collect();
        barrier.wait();
        let successes = workers
            .into_iter()
            .map(|w| usize::from(w.join().unwrap().is_ok()))
            .sum::<usize>();
        assert_eq!(successes, 1);
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "claims", id))["paid_cents"], 8000);
        assert_eq!(ok(list(&c, "ledger")).len(), 2);
    }
}
