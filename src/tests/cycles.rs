use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const BOARD: &str = "/api/cycles/board";
pub(super) const SAVE: &str = "/api/cycles/preferences";
pub(super) async fn row(a: &Router, t: &str, p: i64) -> Value {
    let b = call(a, t, BOARD, Value::Null, 200).await;
    b["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["patient_id"] == p)
        .unwrap()
        .clone()
}
pub(super) async fn edit(a: &Router, t: &str, p: i64, v: Value) {
    let (status, out) = authenticated_request(a, t, "PUT", &format!("/api/patients/{p}"), v).await;
    assert_eq!(status, 200, "{out}");
}
pub(super) async fn line(a: &Router, t: &str, p: i64, n: i64) -> Value {
    call(a,t,"/api/ledger",json!({"patient_id":p,"kind":if n>0{"charge"}else{"payment"},"amount_cents":n,"description":"Private office comment"}),201).await
}
pub(super) fn prefs(r: &Value) -> Value {
    json!({"patient_id":r["patient_id"],"last_id":r["preference_id"],"identity":r["identity"],"request_id":format!("billing-cycle-request-{}-{}",r["patient_id"],r["preference_id"]),"confirm":true,
 "settings":{"billing_type":"Standard","starts_on":date_at(-4),"minimum_cents":100,"interval_days":21,"due_days":30,"activity_days":60,"method":"hand","message":"Call the front desk with questions."}})
}
pub(super) async fn ready(a: &Router, t: &str, p: i64) -> Value {
    let before = row(a, t, p).await;
    call(a, t, SAVE, prefs(&before), 200).await;
    row(a, t, p).await
}
pub(super) async fn hold(a: &Router, t: &str, p: i64, n: i64) -> Value {
    call(a,t,"/api/cashier/collections",json!({"patient_id":p,"status":"hold","note":"Verify statement handling","expected_balance_cents":n,"request_id":format!("hold-current-cycle-{p}")}),201).await
}
#[tokio::test]
async fn cycles_keep_credits_on_their_owner_and_verify_the_entire_family() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    line(&a, &t, 1, 12000).await;
    line(&a, &t, 1, -3000).await;
    line(&a, &t, 4, -20000).await;
    let b = row(&a, &t, 1).await;
    assert_eq!(b["net_due_cents"], 9000);
    assert_eq!(b["excess_credit_cents"], 20000);
    assert_eq!(b["aging"], json!([9000, 0, 0, 0]));
    assert_eq!(b["status"], "setup");
    assert!(!b.to_string().contains("Private office comment"));
    let v = prefs(&b);
    let saved = call(&a, &t, SAVE, v.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, SAVE, v, 200).await);
    let b = row(&a, &t, 1).await;
    assert_eq!(b["status"], "ready");
    assert_eq!(b["due_date"], date_at(30));
    let q = prefs(&b);
    edit(&a, &t, 4, json!({"name":"Changed member"})).await;
    call(&a, &t, SAVE, q, 409).await;
    let changed = row(&a, &t, 1).await;
    assert_eq!(changed["status"], "setup");
    assert_eq!(
        state(&a, &t).await["billing_cycles"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[tokio::test]
async fn cycles_hold_incomplete_addresses_review_active_plans_and_observe_statement_intervals() {
    let (a, t, _) = demo_with_admin().await;
    line(&a, &t, 4, 1250).await;
    let mut p = prefs(&row(&a, &t, 4).await);
    p["settings"]["method"] = json!("mail");
    call(&a, &t, SAVE, p, 200).await;
    assert_eq!(row(&a, &t, 4).await["status"], "hold");
    edit(
        &a,
        &t,
        4,
        json!({"address":"15 Example Way","city":"Demo","region":"CA","postal_code":"90000"}),
    )
    .await;
    assert_eq!(row(&a, &t, 4).await["status"], "setup");
    let mut v = prefs(&row(&a, &t, 4).await);
    v["settings"]["method"] = json!("mail");
    call(&a, &t, SAVE, v, 200).await;
    assert_eq!(row(&a, &t, 4).await["status"], "ready");
    call(
        &a,
        &t,
        "/api/statements/create",
        json!({"patient_id":4,"as_of":date_at(-30)}),
        201,
    )
    .await;
    let r = row(&a, &t, 4).await;
    assert_eq!(r["status"], "later");
    assert_eq!(r["last"], date_at(0));
    hold(&a, &t, 4, 1250).await;
    assert_eq!(row(&a, &t, 4).await["status"], "hold");
    super::manager::plan(&a, &t, 1, 9000).await;
    assert_eq!(ready(&a, &t, 1).await["status"], "review");
}
#[tokio::test]
async fn cycles_restrict_financial_views_and_protect_settings_changes() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let bill = demo_staff(&a, &t, "billing").await;
    let read = demo_staff(&a, &t, "read_only").await;
    call(&a, &desk, BOARD, Value::Null, 403).await;
    line(&a, &t, 1, 500).await;
    let v = prefs(&row(&a, &read, 1).await);
    for who in [&read, &desk] {
        call(&a, who, SAVE, v.clone(), 403).await;
    }
    for (k, n) in [
        ("minimum_cents", 0),
        ("interval_days", 91),
        ("activity_days", 366),
        ("due_days", -1),
    ] {
        let mut invalid = v.clone();
        invalid["settings"][k] = json!(n);
        call(&a, &bill, SAVE, invalid, 422).await;
    }
    let mut wait = v.clone();
    wait["settings"]["starts_on"] = date_at(1);
    call(&a, &bill, SAVE, wait, 200).await;
    assert_eq!(row(&a, &bill, 1).await["status"], "later");
    assert_eq!(state(&a, &desk).await["billing_cycles"], json!([]));
    let mut conflict = v.clone();
    conflict["request_id"] = json!("another-setting-version");
    call(&a, &bill, SAVE, conflict, 409).await;
    let mut paused = prefs(&row(&a, &bill, 1).await);
    paused["settings"]["method"] = json!("pause");
    call(&a, &bill, SAVE, paused, 200).await;
    assert_eq!(row(&a, &t, 1).await["status"], "hold");
}
