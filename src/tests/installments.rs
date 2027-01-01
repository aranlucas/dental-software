use super::activation::{INTEREST, details, review, start};
use super::implants::state;
use super::manager::plan;
use super::ortho::{call, date_at};
use super::*;
pub(super) const INDEX: &str = "/api/installments/list";
pub(super) const SET: &str = "/api/installments/mandate";
const PREVIEW: &str = "/api/installments/preview";
const RECORD: &str = "/api/installments/record";
const RESOLVE: &str = "/api/installments/resolve";
pub(super) async fn row(a: &Router, t: &str, p: &Value) -> Value {
    call(a, t, INDEX, Value::Null, 200).await["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["plan_id"] == p["id"])
        .unwrap()
        .clone()
}
pub(super) fn change(r: &Value, action: &str) -> Value {
    let mut v = json!({"patient_id":r["patient_id"],"plan_id":r["plan_id"],"digest":r["digest"],"action":action,"confirm":true,"request_id":format!("installment-{action}-mandate-{}",r["plan_id"])});
    if action == "enroll" {
        v["method"] = json!("card");
        v["limit_cents"] = json!(35000);
        v["through"] = date_at(300);
        v["reference"] = json!(format!("AGREEMENT-{}", r["plan_id"]))
    }
    v
}
pub(super) async fn enroll(a: &Router, t: &str, p: &Value) -> Value {
    let current = row(a, t, p).await;
    call(a, t, SET, change(&current, "enroll"), 200).await;
    row(a, t, p).await
}
pub(super) fn selection(r: &Value, reference: &str) -> Value {
    json!({"plan_id":r["plan_id"],"patient_id":r["patient_id"],"digest":r["digest"],"amount_cents":r["amount_cents"],"outcome":"paid","received_on":date_at(0),"reference":reference})
}
async fn prepare(a: &Router, t: &str, v: Value) -> Value {
    let x = call(a, t, PREVIEW, v.clone(), 200).await;
    json!({"digest":x["digest"],"selection":v,"confirm":true,"request_id":format!("record-attempt-{}",v["reference"])})
}
#[tokio::test]
async fn installments_outside_success_reuses_the_receipt_and_exact_interest_period() {
    let (a, t, _) = demo_with_admin().await;
    let p = start(&a, &t).await;
    let held = enroll(&a, &t, &p).await;
    assert_eq!(held["state"], "interest");
    call(&a, &t, PREVIEW, selection(&held, "TRANSACTION-A"), 409).await;
    let d = details(&a, &t, &p).await;
    let fee = call(&a, &t, INTEREST, review(&d, "post"), 200).await;
    let r = row(&a, &t, &p).await;
    assert_eq!(r["number"], 0);
    assert_eq!(r["amount_cents"], 20000);
    let v = prepare(&a, &t, selection(&r, "TRANSACTION-A")).await;
    let saved = call(&a, &t, RECORD, v.clone(), 200).await;
    assert_eq!(call(&a, &t, RECORD, v, 200).await, saved);
    assert_eq!(saved["posted_cents"], 20000);
    let d = details(&a, &t, &p).await;
    assert_eq!(d["interest_paid_cents"], 0);
    assert_eq!(d["principal_paid_cents"], 20000);
    let r = row(&a, &t, &p).await;
    assert_eq!(r["number"], 1);
    assert_eq!(r["amount_cents"], 8885);
    call(&a, &t, PREVIEW, selection(&r, "transaction-a"), 409).await;
    let v = prepare(&a, &t, selection(&r, "TRANSACTION-B")).await;
    let paid = call(&a, &t, RECORD, v, 200).await;
    assert_eq!(paid["allocations"][0]["charge_id"], fee["ledger_id"]);
    assert_eq!(paid["allocations"][0]["amount_cents"], 1000);
    assert_eq!(row(&a, &t, &p).await["state"], "future");
    let now = state(&a, &t).await;
    for key in [
        "family_receipts",
        "payment_plan_payments",
        "installment_results",
    ] {
        assert_eq!(now[key].as_array().unwrap().len(), 2)
    }
    assert_eq!(now["family_receipts"][0]["id"], saved["family_receipt_id"]);
    assert_eq!(now["ledger"][2]["payment_method"], "card");
    assert_eq!(now["ledger"][2]["payment_reference"], "TRANSACTION-A");
    assert_eq!(now["ledger"][2]["amount_cents"], -20000);
    assert_eq!(now["ledger"][3]["id"], paid["payment_id"]);
    assert_eq!(details(&a, &t, &p).await["due_cents"], 0);
}
#[tokio::test]
async fn installments_pause_resume_revoke_and_attribute_a_new_attempt_after_decline() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 50000).await;
    let r = enroll(&a, &t, &p).await;
    let q = prepare(&a, &t, selection(&r, "PROCESSOR-A")).await;
    call(&a, &t, SET, change(&r, "pause"), 200).await;
    call(&a, &t, RECORD, q, 409).await;
    let current = row(&a, &t, &p).await;
    assert_eq!(current["authorization"], "paused");
    call(&a, &t, SET, change(&current, "resume"), 200).await;
    let r = row(&a, &t, &p).await;
    let mut decline = selection(&r, "PROCESSOR-B");
    decline["outcome"] = json!("declined");
    decline["reason"] = json!("expired");
    let v = prepare(&a, &t, decline).await;
    let failed = call(&a, &t, RECORD, v, 200).await;
    assert_eq!(failed["posted_cents"], 0);
    let hold = row(&a, &t, &p).await;
    assert_eq!(hold["pending"], true);
    call(&a, &t, PREVIEW, selection(&hold, "PROCESSOR-C"), 409).await;
    let v = json!({"patient_id":1,"plan_id":p["id"],"resolution":"updated","digest":hold["digest"],"confirm":true,"request_id":"review-failed-transaction-A"});
    call(&a, &t, RESOLVE, v, 200).await;
    let before = state(&a, &t).await;
    assert_eq!(before["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(before["payment_plan_payments"], json!([]));
    let r = row(&a, &t, &p).await;
    let retry = prepare(&a, &t, selection(&r, "PROCESSOR-C")).await;
    call(&a, &t, RECORD, retry, 200).await;
    let fresh = row(&a, &t, &p).await;
    call(&a, &t, SET, change(&fresh, "revoke"), 200).await;
    assert_eq!(row(&a, &t, &p).await["authorization"], "revoked");
    let state = state(&a, &t).await;
    assert_eq!(state["installment_results"][0], failed);
    assert_eq!(state["installment_mandates"].as_array().unwrap().len(), 4);
}
#[tokio::test]
async fn installments_reject_payment_details_wrong_amounts_expired_terms_and_changed_households() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 30000).await;
    let r = row(&a, &t, &p).await;
    for (key, x) in [
        ("through", date_at(-1)),
        ("reference", json!("1234567890123456")),
        ("reference", json!("A1234567890")),
        ("reference", json!("x@y.example")),
        ("card_number", json!("blocked")),
        ("limit_cents", json!(0)),
    ] {
        let mut v = change(&r, "enroll");
        v[key] = x;
        call(&a, &t, SET, v, 422).await;
    }
    let r = enroll(&a, &t, &p).await;
    for (k, x, status) in [
        ("amount_cents", json!(123), 409),
        ("received_on", date_at(-1), 422),
        ("received_on", date_at(1), 422),
        ("account", json!(1), 422),
        ("reference", json!("CARD-1234567890123"), 422),
    ] {
        let mut v = selection(&r, "PROCESSOR-A");
        v[k] = x;
        call(&a, &t, PREVIEW, v, status).await;
    }
    let v = prepare(&a, &t, selection(&r, "PROCESSOR-OK")).await;
    assert_eq!(
        authenticated_request(&a, &t, "PUT", "/api/patients/1", json!({"guarantor_id":4}))
            .await
            .0,
        200
    );
    assert_eq!(row(&a, &t, &p).await["state"], "household");
    call(&a, &t, RECORD, v, 409).await;
    assert_eq!(state(&a, &t).await["installment_results"], json!([]));
}
#[tokio::test]
async fn installments_account_holds_credits_and_period_limits_stop_direct_posting() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 80000).await;
    let r = enroll(&a, &t, &p).await;
    assert_eq!(r["state"], "limit");
    call(&a, &t, PREVIEW, selection(&r, "PROCESSOR-D"), 409).await;
    call(&a,&t,"/api/ledger",json!({"kind":"payment","amount_cents":-20000,"patient_id":1,"description":"Unapplied credit"}),201).await;
    assert_eq!(row(&a, &t, &p).await["state"], "credit");
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"hold","note":"Review","request_id":"pause-before-charge-01","expected_balance_cents":60000}),201).await;
    assert_eq!(row(&a, &t, &p).await["state"], "hold");
}
#[tokio::test]
async fn installments_private_writes_adjust_nothing_when_the_final_record_fails() {
    let (a, t, db) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 50000).await;
    let r = enroll(&a, &t, &p).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(
            &a,
            &u,
            INDEX,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &u, SET, change(&r, "pause"), 403).await;
        call(&a, &u, PREVIEW, selection(&r, "PROCESSOR-001"), 403).await;
        if role != "read_only" {
            assert_eq!(state(&a, &u).await["installment_mandates"], json!([]))
        }
    }
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["payments"])).await;
    let body = prepare(&a, &t, selection(&r, "PROCESSOR-001")).await;
    call(&a, &blocked, RECORD, body.clone(), 403).await;
    db.lock().unwrap().execute_batch("CREATE TRIGGER fail_outside_receipt BEFORE INSERT ON records WHEN NEW.kind='installment_results' BEGIN SELECT RAISE(ABORT,'failed to save result'); END;").unwrap();
    call(&a, &t, RECORD, body, 500).await;
    let s = state(&a, &t).await;
    for k in [
        "family_receipts",
        "payment_plan_payments",
        "installment_results",
        "allocations",
    ] {
        assert_eq!(s[k], json!([]))
    }
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn installments_resolving_cancellation_revokes_authority_and_closed_plans_keep_history() {
    let (a, t, _) = demo_with_admin().await;
    for (pid, resolution, expected) in [(1, "canceled", "revoked"), (4, "other_method", "paused")] {
        let p = plan(&a, &t, pid, 40000).await;
        let r = enroll(&a, &t, &p).await;
        let mut v = selection(&r, &format!("ATTEMPT-{pid}"));
        v["outcome"] = json!("declined");
        v["reason"] = json!("expired");
        let declined = call(&a, &t, RECORD, prepare(&a, &t, v).await, 200).await;
        let held = row(&a, &t, &p).await;
        let v = json!({"plan_id":p["id"],"patient_id":pid,"digest":held["digest"],"resolution":resolution,"confirm":true,"request_id":format!("declined-outcome-{pid}")});
        let resolved = call(&a, &t, RESOLVE, v.clone(), 200).await;
        assert_eq!(resolved, call(&a, &t, RESOLVE, v, 200).await);
        let fresh = row(&a, &t, &p).await;
        assert_eq!(fresh["state"], "inactive");
        assert_eq!(fresh["authorization"], expected);
        assert_eq!(resolved["previous_id"], declined["id"]);
        call(
            &a,
            &t,
            &format!("/api/payment-plans/{}/close", p["id"]),
            json!({"revision":1,"reason":"Separate follow-up"}),
            200,
        )
        .await;
        let closed = row(&a, &t, &p).await;
        assert_eq!(closed["state"], "closed");
        assert_eq!(closed["last_id"], resolved["id"]);
        call(&a, &t, PREVIEW, selection(&closed, "AFTER-CLOSURE"), 409).await;
    }
    let now = state(&a, &t).await;
    assert_eq!(now["installment_mandates"].as_array().unwrap().len(), 4);
    assert_eq!(now["ledger"].as_array().unwrap().len(), 2);
}
