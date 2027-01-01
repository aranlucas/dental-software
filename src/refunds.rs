//! Local refund recording only. No external payment processor is contacted.
use super::*;
fn amount(v: &Value) -> ApiResult<i64> {
    let n = integer(v, "amount_cents")?;
    if !(1..=100_000_000).contains(&n) {
        return Err(bad("Refund amount must be 1–100,000,000 cents"));
    }
    Ok(n)
}
fn request_key(v: &Value) -> ApiResult<&str> {
    let key = text(v, "request_id")?;
    if !(16..=128).contains(&key.len())
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(bad(
            "Request ID must be 16–128 ASCII letters, digits, hyphens or underscores",
        ));
    }
    Ok(key)
}
pub(super) fn validate(c: &Connection, v: &Value) -> ApiResult<()> {
    reference(c, v, "patient_id", "patients")?;
    request_key(v)?;
    amount(v)?;
    text(v, "reason")?;
    optional_text(v, "reference")?;
    for (field, collection) in [
        ("payment_id", "ledger"),
        ("refund_ledger_id", "ledger"),
        ("allocation_id", "allocations"),
    ] {
        reference(c, v, field, collection)?;
    }
    Ok(())
}
pub(super) async fn create_refund(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    if !v.is_object() {
        return Err(bad("Expected object"));
    }
    if v.get("reference").is_none() {
        v["reference"] = json!("");
    }
    if v.get("recipient_type").is_none() {
        v["recipient_type"] = json!("patient");
    }
    choice(&v, "recipient_type", &["patient", "payer"])?;
    let payer = v["recipient_type"] == "payer";
    let key = request_key(&v)?;
    let requested = amount(&v)?;
    text(&v, "reason")?;
    optional_text(&v, "reference")?;
    integer(&v, "patient_id")?;
    integer(&v, "payment_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    for prior in list(&tx, "refunds")? {
        if prior["request_id"] == key {
            if [
                "patient_id",
                "payment_id",
                "amount_cents",
                "reason",
                "reference",
            ]
            .iter()
            .all(|field| prior[*field] == v[*field])
                && prior["recipient_type"].as_str().unwrap_or("patient")
                    == v["recipient_type"].as_str().unwrap_or("")
            {
                return Ok((StatusCode::OK, Json(prior)));
            }
            return Err(conflict(
                "Request ID was already used with a different refund payload; reload the account before recording another return",
            ));
        }
    }
    let patient = record(&tx, "patients", integer(&v, "patient_id")?)?;
    let payment_id = integer(&v, "payment_id")?;
    let payment = record(&tx, "ledger", payment_id)?;
    let paid = integer(&payment, "amount_cents")?;
    if payment["patient_id"] != v["patient_id"] || payment["kind"] != "payment" || paid >= 0 {
        return Err(bad(
            "Refund must reference this patient's original negative payment",
        ));
    }
    let mut claim_before = Value::Null;
    let mut claim_after = Value::Null;
    if payer {
        let claim_id = payment["claim_id"]
            .as_i64()
            .ok_or_else(|| bad("A payer return must reference a claim-linked payment"))?;
        claim_before = record(&tx, "claims", claim_id)?;
        if claim_before != v["expected_claim"]
            || claim_before["status"] != "received"
            || claim_before["patient_id"] != v["patient_id"]
        {
            return Err(conflict("Claim changed; reopen the payer return form"));
        }
        let (gross, returned) = claim_receipts::totals(&tx, &claim_before)?;
        let net = integer(&claim_before, "paid_cents")?;
        if requested > net {
            return Err(conflict("Return exceeds the claim's net receipts"));
        }
        if claim_before["plan_snapshot"]["carrier"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        {
            return Err(conflict(
                "Claim has no saved carrier identity; resolve it before recording a payer return",
            ));
        }
        claim_after = claim_before.clone();
        claim_after["paid_cents"] = json!(net - requested);
        claim_after["gross_paid_cents"] = json!(gross);
        claim_after["returned_cents"] = json!(
            returned
                .checked_add(requested)
                .ok_or_else(|| bad("Return total overflow"))?
        );
        claim_after["outcome_id"] = Value::Null;
        claim_after["outcome_reconciliation_required"] = json!(true);
        claim_after["updated_at"] = json!(Utc::now().to_rfc3339());
    } else if !payment["claim_id"].is_null()
        || list(&tx, "claims")?
            .iter()
            .any(|c| c["payment_id"] == payment_id)
    {
        return Err(bad(
            "Claim-linked payments must use the payer return workflow",
        ));
    }
    let mut consumed = 0i64;
    for allocation in list(&tx, "allocations")? {
        if allocation["credit_id"] == payment_id && allocation["status"] != "reversed" {
            consumed = consumed
                .checked_add(integer(&allocation, "amount_cents")?)
                .ok_or_else(|| bad("Allocation total overflow"))?;
        }
    }
    if requested
        > paid
            .checked_neg()
            .ok_or_else(|| bad("Invalid payment amount"))?
            - consumed
    {
        return Err(conflict("Refund exceeds the payment's unallocated credit"));
    }
    let mut ledger_input = json!({"patient_id":v["patient_id"],"kind":"refund","amount_cents":requested,"description":format!("{} of payment #{payment_id}: {}", if payer { "Payer return" } else { "Refund" },text(&v,"reason")?),"refund_payment_id":payment_id,"refund_recipient_type":v["recipient_type"],"provider":payment["provider"].as_str().unwrap_or(""),"service_date":Local::now().date_naive().to_string()});
    if payment["payment_method"]
        .as_str()
        .is_some_and(|s| cashier::METHODS.contains(&s))
    {
        ledger_input["payment_method"] = payment["payment_method"].clone();
    }
    if payer {
        ledger_input["claim_id"] = claim_before["id"].clone();
    }
    let ledger = insert(&tx, "ledger", ledger_input)?;
    let allocation = insert(
        &tx,
        "allocations",
        json!({"patient_id":v["patient_id"],"credit_id":payment_id,"charge_id":ledger["id"],"amount_cents":requested,"status":"active","effective_date":Local::now().date_naive().to_string(),"system_kind":"refund"}),
    )?;
    let mut recipient = json!({});
    for field in [
        "id",
        "name",
        "address",
        "address2",
        "city",
        "region",
        "postal_code",
        "phone",
        "email",
    ] {
        recipient[field] = patient[field].clone();
    }
    if payer {
        recipient = json!({"name":claim_before["plan_snapshot"]["carrier"],"plan_id":claim_before["enrollment_snapshot"]["plan_id"],"plan_snapshot":claim_before["plan_snapshot"]});
    }
    let actor = auth::current_actor();
    let result = insert(
        &tx,
        "refunds",
        json!({"patient_id":v["patient_id"],"payment_id":payment_id,"amount_cents":requested,"reason":v["reason"],"reference":v["reference"],"request_id":key,"refund_ledger_id":ledger["id"],"allocation_id":allocation["id"],"payment_snapshot":payment,"recipient_snapshot":recipient,"actor_id":actor.as_ref().map(|a|a.id),"actor_name":actor.as_ref().map(|a|a.name.clone()),"processing":"local_record_only","recipient_type":v["recipient_type"],"claim_id":claim_before["id"],"claim_before":claim_before,"claim_after":claim_after}),
    )?;
    if payer {
        let id = integer(&claim_after, "id")?;
        save(&tx, "claims", id, &claim_after)?;
        audit(&tx, "claim_payment_returned", "claims", id)?;
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn setup() -> (Db, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(
            &c,
            "patients",
            json!({"name":"Test","medical_alerts":"private"}),
        ));
        let payment = ok(insert(
            &c,
            "ledger",
            json!({"patient_id":p["id"],"kind":"payment","amount_cents":10000,"description":"Cash"}),
        ));
        (
            Arc::new(Mutex::new(c)),
            json!({"patient_id":p["id"],"payment_id":payment["id"],"amount_cents":4000,"reason":"Overpayment","request_id":"refund-request-0001"}),
        )
    }
    #[tokio::test]
    async fn refund_is_atomic_and_idempotent_with_balanced_system_allocation() {
        let (db, v) = setup();
        let (status, Json(first)) =
            ok(create_refund(State(db.clone()), HeaderMap::new(), Json(v.clone())).await);
        assert_eq!(status, StatusCode::CREATED);
        assert!(first["recipient_snapshot"].get("medical_alerts").is_none());
        let before = {
            let c = ok(lock(&db));
            c.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        let (status, Json(replay)) =
            ok(create_refund(State(db.clone()), HeaderMap::new(), Json(v.clone())).await);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(first, replay);
        let mut different = v.clone();
        different["amount_cents"] = json!(3999);
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(different))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(
            c.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            before
        );
        assert_eq!(ok(list(&c, "ledger")).len(), 2);
        assert_eq!(ok(list(&c, "refunds")).len(), 1);
        let account = ok(accounts::summary(
            &c,
            v["patient_id"].as_i64().unwrap(),
            Local::now().date_naive(),
        ));
        assert_eq!(account["balance_cents"], -6000);
        assert_eq!(account["unallocated_credits"][0]["unallocated_cents"], 6000);
        assert!(
            account["outstanding_charges"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(account["net_due_cents"], 0);
    }
    #[tokio::test]
    async fn concurrent_refunds_cannot_exceed_credit() {
        let (db, mut a) = setup();
        a["amount_cents"] = json!(7000);
        let mut b = a.clone();
        b["request_id"] = json!("refund-request-0002");
        let (left, right) = tokio::join!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(a)),
            create_refund(State(db.clone()), HeaderMap::new(), Json(b))
        );
        assert_eq!(usize::from(left.is_ok()) + usize::from(right.is_ok()), 1);
        {
            let c = ok(lock(&db));
            assert_eq!(ok(list(&c, "refunds")).len(), 1);
        }
    }
    #[tokio::test]
    async fn rejects_bad_amount_cross_patient_and_allocated_credit() {
        let (db, v) = setup();
        for amount in [0, -1, 10001] {
            let mut bad = v.clone();
            bad["amount_cents"] = json!(amount);
            assert!(
                create_refund(State(db.clone()), HeaderMap::new(), Json(bad))
                    .await
                    .is_err()
            );
        }
        let (other, charge) = {
            let c = ok(lock(&db));
            let other = ok(insert(&c, "patients", json!({"name":"Other"})));
            let charge = ok(insert(
                &c,
                "ledger",
                json!({"patient_id":v["patient_id"],"kind":"charge","amount_cents":9000,"description":"Service"}),
            ));
            (other, charge)
        };
        let mut bad = v.clone();
        bad["patient_id"] = other["id"].clone();
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(bad))
                .await
                .is_err()
        );
        let mut bad = v.clone();
        bad["payment_id"] = charge["id"].clone();
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(bad))
                .await
                .is_err()
        );
        let _=ok(accounts::allocate(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":v["patient_id"],"credit_id":v["payment_id"],"charge_id":charge["id"],"amount_cents":9000}))).await);
        assert!(
            create_refund(State(db), HeaderMap::new(), Json(v))
                .await
                .is_err()
        );
    }
    fn payer_setup() -> (Db, Value) {
        let (db, mut q) = setup();
        {
            let c = ok(lock(&db));
            let procedure = ok(insert(
                &c,
                "procedures",
                json!({"patient_id":q["patient_id"],"code":"FIX","description":"Fixture","fee_cents":10000}),
            ));
            let claim = ok(insert(
                &c,
                "claims",
                json!({"patient_id":q["patient_id"],"status":"received","total_cents":10000,"paid_cents":10000,"payment_id":q["payment_id"],"service_date":"2020-01-01","plan_snapshot":{"carrier":"Original payer"},"outcome_id":987,"outcome_revision":0,"lines":[{"procedure_id":procedure["id"],"fee_cents":10000}]}),
            ));
            let id = q["payment_id"].as_i64().unwrap();
            let mut payment = ok(record(&c, "ledger", id));
            payment["claim_id"] = claim["id"].clone();
            ok(save(&c, "ledger", id, &payment));
            q["expected_claim"] = claim;
        }
        q["recipient_type"] = json!("payer");
        (db, q)
    }
    #[tokio::test]
    async fn payer_return_reconciles_net_preserves_gross_and_allows_replacement() {
        let (db, mut q) = payer_setup();
        q["amount_cents"] = json!(10000);
        let (_, Json(first)) =
            ok(create_refund(State(db.clone()), HeaderMap::new(), Json(q.clone())).await);
        assert_eq!(first["recipient_snapshot"]["name"], "Original payer");
        assert_eq!(first["claim_after"]["paid_cents"], 0);
        assert_eq!(first["claim_after"]["gross_paid_cents"], 10000);
        assert_eq!(first["claim_after"]["returned_cents"], 10000);
        assert!(first["claim_after"]["outcome_id"].is_null());
        assert_eq!(
            first["claim_after"]["outcome_reconciliation_required"],
            true
        );
        let id = first["claim_id"].as_i64().unwrap();
        // A fully returned original payment must not reopen the first-receipt path.
        assert!(
            finance::receive_claim(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"amount_cents":1000}))
            )
            .await
            .is_err()
        );
        let outcome = serde_json::from_value(json!({"expected":first["claim_after"],"revision":0,"lines":[{"procedure_id":q["expected_claim"]["lines"][0]["procedure_id"],"payment_cents":0,"writeoff_cents":0,"deductible_cents":0}],"note":"Full return reconciled"})).unwrap();
        let _ = ok(claim_outcomes::record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(outcome),
        )
        .await);
        let reconciled = {
            let c = ok(lock(&db));
            ok(record(&c, "claims", id))
        };
        let (_, Json(replay)) =
            ok(create_refund(State(db.clone()), HeaderMap::new(), Json(q.clone())).await);
        assert_eq!(replay, first);
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "claims", id)), reconciled);
        }
        let receipt = serde_json::from_value(json!({"expected":reconciled,"request_id":"replacement-receipt-0001","amount_cents":10000,"received_on":Local::now().date_naive().to_string(),"note":"Replacement payer payment"})).unwrap();
        let _ = ok(claim_receipts::supplemental(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(receipt),
        )
        .await);
        let c = ok(lock(&db));
        let current = ok(record(&c, "claims", id));
        assert_eq!(current["paid_cents"], 10000);
        assert_eq!(current["gross_paid_cents"], 20000);
        assert_eq!(current["returned_cents"], 10000);
        assert_eq!(ok(claim_receipts::totals(&c, &current)), (20000, 10000));
        assert_eq!(ok(list(&c, "refunds")).len(), 1);
        assert_eq!(ok(list(&c, "ledger")).len(), 3);
        let account = ok(accounts::summary(
            &c,
            q["patient_id"].as_i64().unwrap(),
            Local::now().date_naive(),
        ));
        assert_eq!(account["balance_cents"], -10000);
    }
    #[tokio::test]
    async fn payer_return_rejects_wrong_recipient_stale_and_exhausted_credit() {
        let (db, q) = payer_setup();
        let mut patient = q.clone();
        patient["recipient_type"] = json!("patient");
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(patient))
                .await
                .is_err()
        );
        let mut stale = q.clone();
        stale["expected_claim"] = Value::Null;
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(stale))
                .await
                .is_err()
        );
        let (_, Json(first)) =
            ok(create_refund(State(db.clone()), HeaderMap::new(), Json(q.clone())).await);
        let mut changed = q.clone();
        changed["recipient_type"] = json!("patient");
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(changed))
                .await
                .is_err()
        );
        let mut next = q.clone();
        next["request_id"] = json!("payer-return-request-0002");
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(next.clone()))
                .await
                .is_err()
        );
        next["expected_claim"] = first["claim_after"].clone();
        next["amount_cents"] = json!(6001);
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(next))
                .await
                .is_err()
        );
        let (patient_db, mut ordinary) = setup();
        ordinary["recipient_type"] = json!("payer");
        assert!(
            create_refund(State(patient_db), HeaderMap::new(), Json(ordinary))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "refunds")).len(), 1);
    }
    #[tokio::test]
    async fn payer_return_audit_failure_rolls_back_claim_credit_and_event() {
        let (db, q) = payer_setup();
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_payer_return BEFORE INSERT ON audit WHEN NEW.action='claim_payment_returned' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(q.clone()))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(
                &c,
                "claims",
                q["expected_claim"]["id"].as_i64().unwrap()
            )),
            q["expected_claim"]
        );
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
        assert!(ok(list(&c, "refunds")).is_empty());
        assert!(ok(list(&c, "allocations")).is_empty());
    }
    #[test]
    fn simultaneous_payer_returns_cannot_use_the_same_claim_snapshot() {
        let (db, q) = payer_setup();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let handles: Vec<_> = (0..2)
            .map(|i| {
                let db = db.clone();
                let mut q = q.clone();
                let barrier = barrier.clone();
                q["request_id"] = json!(format!("concurrent-payer-return-{i}"));
                std::thread::spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .build()
                        .unwrap();
                    barrier.wait();
                    runtime
                        .block_on(create_refund(State(db), HeaderMap::new(), Json(q)))
                        .is_ok()
                })
            })
            .collect();
        barrier.wait();
        assert_eq!(
            handles
                .into_iter()
                .map(|h| usize::from(h.join().unwrap()))
                .sum::<usize>(),
            1
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "refunds")).len(), 1);
    }
    #[tokio::test]
    async fn legacy_insurance_refund_is_flagged_and_cannot_feed_new_claim_activity() {
        let (db, q) = payer_setup();
        let claim = q["expected_claim"].clone();
        let id = claim["id"].as_i64().unwrap();
        {
            let c = ok(lock(&db));
            // Reproduce the older workflow: refund references payment, but has no claim/payer identity.
            let old = ok(insert(
                &c,
                "ledger",
                json!({"patient_id":q["patient_id"],"kind":"refund","amount_cents":1000,"description":"Legacy refund","refund_payment_id":q["payment_id"]}),
            ));
            let _ = ok(insert(
                &c,
                "allocations",
                json!({"patient_id":q["patient_id"],"credit_id":q["payment_id"],"charge_id":old["id"],"amount_cents":1000,"status":"active","effective_date":Local::now().date_naive().to_string(),"system_kind":"refund"}),
            ));
            assert!(claim_receipts::totals(&c, &claim).is_err());
        }
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(q.clone()))
                .await
                .is_err()
        );
        let receipt=serde_json::from_value(json!({"expected":claim,"request_id":"legacy-supplement-request","amount_cents":1,"received_on":Local::now().date_naive().to_string(),"note":"Should reject"})).unwrap();
        assert!(
            claim_receipts::supplemental(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(receipt)
            )
            .await
            .is_err()
        );
        let outcome=serde_json::from_value(json!({"expected":claim,"revision":0,"lines":[{"procedure_id":claim["lines"][0]["procedure_id"],"payment_cents":10000,"writeoff_cents":0,"deductible_cents":0}],"note":"Should reject"})).unwrap();
        assert!(
            claim_outcomes::record_outcome(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(outcome)
            )
            .await
            .is_err()
        );
        let Json(detail) = ok(claim_outcomes::detail(State(db.clone()), Path(id)).await);
        assert!(
            detail["financial_warning"]
                .as_str()
                .unwrap()
                .contains("Legacy insurance refund")
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "ledger")).len(), 2);
        assert!(ok(list(&c, "refunds")).is_empty());
        assert_eq!(ok(record(&c, "claims", id)), claim);
    }
    #[tokio::test]
    async fn legacy_payment_without_claim_link_cannot_be_refunded_to_patient() {
        let (db, mut q) = payer_setup();
        {
            let c = ok(lock(&db));
            let id = q["payment_id"].as_i64().unwrap();
            let mut payment = ok(record(&c, "ledger", id));
            payment.as_object_mut().unwrap().remove("claim_id");
            ok(save(&c, "ledger", id, &payment));
        }
        q["recipient_type"] = json!("patient");
        assert!(
            create_refund(State(db.clone()), HeaderMap::new(), Json(q.clone()))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert!(claim_receipts::check_legacy_returns(&c, &q["expected_claim"]).is_err());
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
    }
}
