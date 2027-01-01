use super::activation::{INTEREST, details, review, start};
use super::manager::plan;
use super::ortho::{call, date_at};
use super::portal::{act, enter};
use super::*;
pub(super) const ISSUE: &str = "/api/portal/issue";
pub(super) fn pass(plan: &Value, balance: bool, history: bool) -> Value {
    json!({"patient_id":1,"form_ids":[],"show_balance":balance,"show_payments":history,"payment_plan_id":plan["id"]})
}
pub(super) async fn open(a: &Router, t: &str, grant: Value) -> (String, Value) {
    let x = call(a, t, ISSUE, grant, 200).await;
    enter(a, json!({"pass":x["pass"]})).await
}
async fn credit(a: &Router, t: &str, pid: i64, n: i64) -> Value {
    call(a,t,"/api/ledger",json!({"kind":"payment","patient_id":pid,"description":"Private cashier details","amount_cents":n}),201).await
}
fn hidden(v: &Value) {
    for key in ["billing", "payment_history", "payment_plan"] {
        assert!(v[key].is_null(), "{key} {}", v[key]);
    }
}
#[tokio::test]
async fn portal_accounts_can_share_one_plan_without_other_releases_or_private_references() {
    let (a, t, _) = demo_with_admin().await;
    let p = start(&a, &t).await;
    let other = plan(&a, &t, 1, 52000).await;
    let unrelated = plan(&a, &t, 4, 40000).await;
    call(&a, &t, ISSUE, pass(&unrelated, false, false), 422).await;
    hidden(&open(&a, &t, pass(&Value::Null, false, false)).await.1);
    let (u, v) = open(&a, &t, pass(&p, false, false)).await;
    assert_eq!(v["payment_plan"]["id"], p["id"]);
    assert_eq!(v["payment_plan"]["pending_interest"], true);
    assert_eq!(v["payment_plan"]["due_cents"], 27885);
    assert!(v["billing"].is_null() && v["payment_history"].is_null());
    assert_ne!(v["payment_plan"]["id"], other["id"]);
    let d = details(&a, &t, &p).await;
    call(&a, &t, INTEREST, review(&d, "post"), 200).await;
    let paid = credit(&a, &t, 1, 25000).await;
    call(&a,&t,&format!("/api/payment-plans/{}/payments",p["id"]),json!({"payment_id":paid["id"],"amount_cents":25000,"request_id":"apply-private-payment-1"}),201).await;
    let v = act(&a, &u, json!({"action":"refresh"}), 200).await;
    let x = &v["payment_plan"];
    assert_eq!(x["interest_cents"], 1000);
    assert_eq!(x["due_cents"], 3885);
    assert_eq!(x["remaining_cents"], 96000);
    for term in [
        "Private",
        "Jamie",
        "Practice Admin",
        "signed",
        "reference",
        "request_id",
        "charge_id",
        "description",
        "allocations",
        "ledger",
        "signer",
        "guarantor",
        "actor",
        "staff",
        "payments",
        "title",
        "provider",
    ] {
        assert!(!x.to_string().contains(term), "{term} {x}");
    }
    act(
        &a,
        &u,
        json!({"action":"refresh","payment_plan_id":other["id"]}),
        422,
    )
    .await;
    call(
        &a,
        &t,
        &format!("/api/payment-plans/{}/close", p["id"]),
        json!({"revision":1,"reason":"Replaced"}),
        200,
    )
    .await;
    hidden(&act(&a, &u, json!({"action":"refresh"}), 200).await);
    call(&a, &t, ISSUE, pass(&p, false, false), 409).await;
}
#[tokio::test]
async fn portal_accounts_receipt_history_filters_refunds_and_payments_to_the_personal_chart() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 50000).await;
    let first = credit(&a, &t, 1, 4500).await;
    credit(&a, &t, 4, 99999).await;
    call(&a,&t,"/api/refunds/create",json!({"patient_id":1,"payment_id":first["id"],"amount_cents":2500,"reason":"Private explanation","reference":"Private source","request_id":"refund-on-patient-chart-1"}),201).await;
    let (_, v) = open(&a, &t, pass(&Value::Null, false, true)).await;
    assert!(v["billing"].is_null() && v["payment_plan"].is_null());
    assert_eq!(
        v["payment_history"],
        json!({"more":false,"lines":[{"kind":"refund","date":date_at(0),"amount_cents":2500},{"kind":"payment","date":date_at(0),"amount_cents":4500}]})
    );
    let (u, v) = open(&a, &t, pass(&p, true, true)).await;
    assert_eq!(v["billing"]["balance_cents"], 48000);
    assert_eq!(v["payment_plan"]["remaining_cents"], 50000);
    assert!(!v.to_string().contains("Private"));
    for n in 1..=50 {
        credit(&a, &t, 1, n).await;
    }
    let later = act(&a, &u, json!({"action":"refresh"}), 200).await;
    let h = &later["payment_history"];
    assert_eq!(h["more"], true);
    assert_eq!(h["lines"].as_array().unwrap().len(), 50);
    assert_eq!(h["lines"][0]["amount_cents"], 50);
    let (_, v) = open(&a, &t, pass(&Value::Null, true, false)).await;
    assert!(v["payment_history"].is_null() && v["payment_plan"].is_null());
    assert_eq!(v["billing"]["lines"].as_array().unwrap().len(), 25);
}
#[tokio::test]
async fn portal_accounts_hide_financial_views_after_contact_identity_or_statement_hold_changes() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 40000).await;
    let grant = pass(&p, true, true);
    let (u, _) = open(&a, &t, grant.clone()).await;
    let hold=call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"hold","note":"Staff hold","request_id":"portal-account-hold-01","expected_balance_cents":40000}),201).await;
    let view = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert_eq!(view["visits"].as_array().unwrap().len(), 1);
    hidden(&view);
    call(&a, &t, ISSUE, grant.clone(), 409).await;
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"last_id":hold["id"],"status":"released","note":"Released","request_id":"portal-account-release-01","expected_balance_cents":40000}),201).await;
    hidden(&act(&a, &u, json!({"action":"refresh"}), 200).await);
    let (u, v) = open(&a, &t, grant.clone()).await;
    assert_eq!(v["billing"]["balance_cents"], 40000);
    assert_eq!(
        authenticated_request(&a, &t, "PUT", "/api/patients/1", json!({"guarantor_id":4}))
            .await
            .0,
        200
    );
    hidden(&act(&a, &u, json!({"action":"refresh"}), 200).await);
    call(&a, &t, ISSUE, grant, 409).await;
    call(&a, &t, ISSUE, pass(&Value::Null, false, true), 409).await;
    let (u, _) = open(&a, &t, pass(&Value::Null, true, false)).await;
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":4,"status":"hold","note":"Private hold","request_id":"guarantor-account-hold-01","expected_balance_cents":0}),201).await;
    hidden(&act(&a, &u, json!({"action":"refresh"}), 200).await);
}
#[tokio::test]
async fn portal_accounts_require_explicit_admin_grants_each_time() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 40000).await;
    for role in ["clinician", "billing", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, ISSUE, pass(&p, false, false), 403).await;
        call(&a, &u, ISSUE, pass(&Value::Null, false, true), 403).await;
    }
    let mut v = pass(&p, false, false);
    v["show_payments"] = json!("yes");
    call(&a, &t, ISSUE, v, 422).await;
    let (u, _) = open(&a, &t, pass(&p, true, true)).await;
    assert_eq!(
        authenticated_request(&a, &t, "PUT", "/api/patients/1", json!({"name":"Alex R."}))
            .await
            .0,
        200
    );
    hidden(&act(&a, &u, json!({"action":"refresh"}), 200).await);
}
