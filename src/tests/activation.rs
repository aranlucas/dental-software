use super::agreements::{PAPER, setup, signed};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const PREVIEW: &str = "/api/financing/activation";
pub(super) const ACTIVATE: &str = "/api/financing/activate";
pub(super) const INTEREST: &str = "/api/financing/interest";
pub(super) async fn authorization(a: &Router, t: &str, n: i64) -> Value {
    let x = setup(a, t).await;
    let d = call(a, t, PAPER, signed(&x, n), 200).await;
    json!({"patient_id":1,"revision":2,"offer_id":x["id"],"decision_id":d["id"]})
}
pub(super) async fn reviewed(a: &Router, t: &str, n: i64) -> Value {
    let mut p = authorization(a, t, n).await;
    let view = call(a, t, PREVIEW, p.clone(), 200).await;
    p["digest"] = view["digest"].clone();
    p["confirm"] = json!(true);
    p["request_id"] = json!("activate-agreement-01");
    p
}
pub(super) async fn start(a: &Router, t: &str) -> Value {
    let p = reviewed(a, t, 1).await;
    call(a, t, ACTIVATE, p, 200).await
}
pub(super) async fn details(a: &Router, t: &str, plan: &Value) -> Value {
    call(
        a,
        t,
        &format!("/api/payment-plans/{}", plan["id"]),
        Value::Null,
        200,
    )
    .await
}
pub(super) fn review(d: &Value, action: &str) -> Value {
    json!({"plan_id":d["plan"]["id"],"patient_id":1,"number":1,"action":action,"reason":"Agreed schedule review","digest":d["review_digest"],"confirm":true,"request_id":format!("review-interest-{action}-01")})
}
async fn payment(a: &Router, t: &str, p: &Value, n: i64) -> Value {
    let credit = call(
        a,
        t,
        "/api/ledger",
        json!({"patient_id":1,"amount_cents":-n,"description":"Patient payment","kind":"payment"}),
        201,
    )
    .await;
    call(a,t,&format!("/api/payment-plans/{}/payments",p["id"]),json!({"payment_id":credit["id"],"amount_cents":n,"request_id":format!("demo-payment-plan-test-{}",credit["id"])}),201).await
}
#[tokio::test]
async fn activation_verifies_selected_terms_down_payment_and_no_duplicate_principal() {
    let (a, t, _) = demo_with_admin().await;
    let mut v = reviewed(&a, &t, 1).await;
    let mut altered = v.clone();
    altered["digest"] = json!("changed");
    call(&a, &t, ACTIVATE, altered, 409).await;
    let p = call(&a, &t, ACTIVATE, v.clone(), 200).await;
    assert_eq!(p, call(&a, &t, ACTIVATE, v.clone(), 200).await);
    v["request_id"] = json!("activate-agreement-02");
    call(&a, &t, ACTIVATE, v, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["payment_plans"].as_array().unwrap().len(), 1);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(s["financing_offers"][0]["status"], "active");
    assert_eq!(p["interest_rate_bps"], 1200);
    assert_eq!(p["financing"]["total_cents"], 126619);
    assert_eq!(p["schedule"][0]["amount_cents"], 20000);
    let d = details(&a, &t, &p).await;
    assert_eq!(d["principal_cents"], 120000);
    assert_eq!(d["remaining_cents"], 120000);
    assert_eq!(d["due_cents"], 27885);
    assert_eq!(d["future_cents"], 92115);
    assert_eq!(d["interest_for_review_cents"], 1000);
    assert_eq!(d["future_interest_cap_cents"], 5619);
    assert_eq!(d["interest_cents"], 0);
    let mut future = review(&d, "post");
    future["number"] = json!(2);
    call(&a, &t, INTEREST, future, 409).await;
    let mut cancel = review(&d, "waive");
    cancel["confirm"] = json!(false);
    call(&a, &t, INTEREST, cancel, 422).await;
    let f = call(&a, &t, INTEREST, review(&d, "waive"), 200).await;
    assert!(f["ledger_id"].is_null());
    assert_eq!(details(&a, &t, &p).await["interest_for_review_cents"], 0);
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn activation_early_payments_lower_the_next_interest_cap_and_invalidate_reviews() {
    let (a, t, _) = demo_with_admin().await;
    let p = start(&a, &t).await;
    let d = details(&a, &t, &p).await;
    payment(&a, &t, &p, 50000).await;
    call(&a, &t, INTEREST, review(&d, "post"), 409).await;
    let reduced = details(&a, &t, &p).await;
    assert_eq!(reduced["due_cents"], 0);
    assert_eq!(reduced["interest_for_review_cents"], 700);
    assert_eq!(reduced["schedule"][1]["interest_basis_cents"], 70000);
    let post = review(&reduced, "post");
    let e = call(&a, &t, INTEREST, post.clone(), 200).await;
    assert_eq!(e["amount_cents"], 700);
    assert_eq!(e, call(&a, &t, INTEREST, post, 200).await);
    let detail = details(&a, &t, &p).await;
    assert_eq!(detail["due_cents"], 700);
    assert_eq!(detail["remaining_cents"], 70700);
    assert_eq!(detail["interest_cents"], 700);
    assert_eq!(detail["charges"][0]["id"], e["ledger_id"]);
    let r = payment(&a, &t, &p, 800).await;
    assert_eq!(r["allocation_ids"].as_array().unwrap().len(), 2);
    let paid = details(&a, &t, &p).await;
    assert_eq!(paid["interest_paid_cents"], 700);
    assert_eq!(paid["principal_paid_cents"], 50100);
    assert_eq!(paid["paid_cents"], 50800);
    assert_eq!(paid["remaining_cents"], 69900);
    call(&a, &t, INTEREST, review(&paid, "reverse"), 409).await;
    let report = call(&a, &t, "/api/reports/payment-plans", Value::Null, 200).await;
    assert_eq!(report["summary"]["interest_cents"], 700);
    assert_eq!(report["summary"]["remaining_cents"], 69900);
    payment(&a, &t, &p, 69900).await;
    let done = details(&a, &t, &p).await;
    assert_eq!(done["remaining_cents"], 0);
    assert_eq!(done["future_interest_cap_cents"], 0);
}
#[tokio::test]
async fn activation_uses_immutable_offsets_and_controlled_allocations_for_interest_reversals() {
    let (a, t, _) = demo_with_admin().await;
    let p = start(&a, &t).await;
    let d = details(&a, &t, &p).await;
    let charge = call(&a, &t, INTEREST, review(&d, "post"), 200).await;
    let before = state(&a, &t).await;
    let line = before["ledger"][1].clone();
    assert_eq!(line["kind"], "adjustment");
    assert_eq!(line["id"], charge["ledger_id"]);
    assert_eq!(line["finance_plan_id"], p["id"]);
    assert_eq!(line["finance_period"], 1);
    call(&a,&t,"/api/payment-plans/create",json!({"patient_id":1,"title":"Do not finance interest","charge_ids":[line["id"]],"installment_count":1,"frequency":"monthly","first_due_date":date_at(0)}),422).await;
    let latest = details(&a, &t, &p).await;
    let reversal = call(&a, &t, INTEREST, review(&latest, "reverse"), 200).await;
    let after = state(&a, &t).await;
    assert_eq!(after["ledger"][1], line);
    assert_eq!(after["ledger"][2]["amount_cents"], -1000);
    assert_eq!(after["ledger"][2]["finance_reversal_id"], line["id"]);
    assert_eq!(after["allocations"][0]["charge_id"], line["id"]);
    assert_eq!(after["allocations"][0]["credit_id"], reversal["ledger_id"]);
    call(
        &a,
        &t,
        &format!("/api/allocations/{}/reverse", reversal["allocation_id"]),
        json!({"reason":"Attempt to break pair"}),
        409,
    )
    .await;
    let clean = details(&a, &t, &p).await;
    assert_eq!(clean["interest_cents"], 0);
    assert_eq!(clean["schedule"][1]["interest_status"], "reversed");
    assert_eq!(clean["remaining_cents"], 120000);
    let mut new = review(&clean, "post");
    new["request_id"] = json!("review-again-blocked-001");
    call(&a, &t, INTEREST, new, 409).await;
}
#[tokio::test]
async fn activation_does_not_bypass_account_privileges_link_restrictions_or_stale_balances() {
    let (a, t, _) = demo_with_admin().await;
    let v = reviewed(&a, &t, 1).await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    let selection = json!({"patient_id":1,"offer_id":v["offer_id"],"revision":2,"decision_id":v["decision_id"]});
    call(&a, &limited, PREVIEW, selection, 403).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, ACTIVATE, v.clone(), 403).await;
    }
    for k in ["finance_plan_id", "finance_period", "finance_reversal_id"] {
        let mut forged = json!({"patient_id":1,"amount_cents":200,"description":"Fictional","kind":"adjustment"});
        forged[k] = json!(1);
        call(&a, &t, "/api/ledger", forged, 422).await;
    }
    call(&a,&t,"/api/ledger",json!({"patient_id":1,"amount_cents":-1,"description":"Credit before activation","kind":"payment"}),201).await;
    call(&a, &t, ACTIVATE, v, 409).await;
    assert_eq!(state(&a, &t).await["payment_plans"], json!([]));
}
#[tokio::test]
async fn activation_permissions_rollback_and_closure_freeze_the_schedule() {
    let (a, t, db) = demo_with_admin().await;
    let plan = start(&a, &t).await;
    let staff = super::permissions::setup(&a, &t, "billing", json!(["adjust"])).await;
    let d = details(&a, &t, &plan).await;
    let request = review(&d, "post");
    call(&a, &staff, INTEREST, request.clone(), 403).await;
    db.lock().unwrap().execute_batch("CREATE TRIGGER decline_event BEFORE INSERT ON records WHEN NEW.kind='plan_interest_events' BEGIN SELECT RAISE(ABORT,'failure'); END;").unwrap();
    call(&a, &t, INTEREST, request.clone(), 500).await;
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER decline_event")
        .unwrap();
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(s["plan_interest_events"], json!([]));
    call(&a, &t, INTEREST, request, 200).await;
    let posted = details(&a, &t, &plan).await;
    call(
        &a,
        &t,
        &format!("/api/payment-plans/{}/close", plan["id"]),
        json!({"revision":1,"reason":"Closing example"}),
        200,
    )
    .await;
    let closed = details(&a, &t, &plan).await;
    assert_eq!(closed["balances_frozen"], true);
    assert_eq!(closed["remaining_cents"], 121000);
    assert_eq!(closed["schedule"], posted["schedule"]);
    call(&a, &t, INTEREST, review(&closed, "reverse"), 409).await;
    assert_eq!(
        state(&a, &t).await["financing_offers"][0]["status"],
        "closed"
    );
}
#[tokio::test]
async fn activation_statement_contains_no_ledger_text_or_staff_reference_and_respects_holds() {
    let (a, t, _) = demo_with_admin().await;
    let p = start(&a, &t).await;
    let d = details(&a, &t, &p).await;
    call(&a, &t, INTEREST, review(&d, "post"), 200).await;
    let path = format!("/api/financing/statement/{}", p["id"]);
    let r = call(&a, &t, &path, Value::Null, 200).await;
    assert_eq!(r["due_cents"], 28885);
    assert_eq!(r["interest_cents"], 1000);
    assert_eq!(r["schedule"][1]["principal_cents"], 7885);
    for private in [
        "Private lab",
        "document 017",
        "Agreed schedule",
        "interest_events",
        "actor",
        "request_id",
        "digest",
        "snapshot",
        "intent",
        "loan",
    ] {
        assert!(!r.to_string().contains(private));
    }
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"hold","note":"Stop","expected_balance_cents":121000,"request_id":"pause-plan-summary-001"}),201).await;
    call(&a, &t, &path, Value::Null, 409).await;
}
