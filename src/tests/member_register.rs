use super::implants::state;
use super::member_benefits::{REVERSE, activate, service, undo};
use super::member_offers::{OFFER, PREVIEW, SIGN, family, paper, proposal, selection};
use super::memberships::{PUBLISH, publish, terms};
use super::ortho::call;
use super::*;
const REGISTER: &str = "/api/memberships/register";
const PREF: &str = "/api/memberships/preference";
async fn monthly(a: &Router, t: &str) -> (Value, Value) {
    let mut d = terms();
    d["months"] = json!(1);
    let p = call(a, t, PUBLISH, publish(d, &Value::Null, "month"), 200).await;
    let mut q = selection(&p);
    q["billing"] = json!("once");
    let receipt = activate(a, t, &q).await;
    q["renewal_of"] = state(a, t).await["membership_terms"][0]["id"].clone();
    q["start"] = json!(date(&receipt, "through").ok().unwrap().succ_opt().unwrap());
    (q, p)
}
fn pref(row: &Value, stop: bool) -> Value {
    json!({"patient_id":row["patient_id"],"term_id":row["id"],"prior_id":row["preference_id"],"preference":if stop{"stop"}else{"review"},"reason":"Reviewed with patient","confirm":true,"request_id":format!("record-renewal-preference-{}-{}",row["id"],row["preference_id"])})
}
async fn index(a: &Router, t: &str) -> Value {
    call(a, t, REGISTER, Value::Null, 200).await["rows"].clone()
}
#[tokio::test]
async fn member_register_tracks_renewal_reviews_pending_choices_and_preference_updates() {
    let (a, t, _) = demo_with_admin().await;
    let (q, _) = monthly(&a, &t).await;
    let billing = demo_staff(&a, &t, "billing").await;
    let rows = index(&a, &billing).await;
    let r = &rows[0];
    assert_eq!(r["renewal"], "ready");
    assert_eq!(r["renewal_start"], q["start"]);
    assert_eq!(r["status"], "current");
    assert_eq!(r["bill"]["status"], "due");
    assert_eq!(r["bill"]["due_cents"], 15000);
    let stale = proposal(&a, &billing, &q).await;
    let opt = pref(r, true);
    let x = call(&a, &billing, PREF, opt.clone(), 200).await;
    assert_eq!(x, call(&a, &billing, PREF, opt, 200).await);
    call(&a, &billing, OFFER, stale, 409).await;
    let held = &index(&a, &billing).await[0];
    assert_eq!(held["renewal"], "stop");
    let mut changed = pref(held, false);
    changed["prior_id"] = json!(0);
    call(&a, &billing, PREF, changed, 409).await;
    call(&a, &billing, PREF, pref(held, false), 200).await;
    let mut q2 = proposal(&a, &billing, &q).await;
    q2["request_id"] = json!("renew-temp-all-months");
    let renewal = call(&a, &billing, OFFER, q2, 200).await;
    let after = &index(&a, &billing).await[0];
    assert_eq!(after["renewal"], "pending");
    assert_eq!(after["pending"]["id"], renewal["id"]);
    let mut v = pref(after, true);
    v["request_id"] = json!("another-stop-agreement-request");
    call(&a, &billing, PREF, v, 200).await;
    let mut sign = paper(&renewal);
    sign["request_id"] = json!("sign-prior-agreement-renewal");
    call(&a, &billing, SIGN, sign, 409).await;
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn member_register_counts_service_adjustments_and_full_household_obligations() {
    let (a, t, _) = demo_with_admin().await;
    let q = family(&a, &t).await;
    let signup = activate(&a, &t, &q).await;
    let before = index(&a, &t).await;
    assert_eq!(before[0]["bill"], before[1]["bill"]);
    assert_eq!(before[0]["bill"]["due_cents"], 2125);
    assert_eq!(before[0]["bill"]["balance_cents"], 25500);
    assert_eq!(before[0]["renewal"], "later");
    let payment = call(
        &a,
        &t,
        "/api/ledger",
        json!({"patient_id":1,"amount_cents":1500,"kind":"payment","description":"Cash"}),
        201,
    )
    .await;
    call(&a,&t,"/api/allocations/create",json!({"patient_id":1,"amount_cents":1500,"charge_id":signup["charge_id"],"credit_id":payment["id"]}),201).await;
    service(&a, &t, 1, "REVIEW", 2850).await;
    service(&a, &t, 4, "REVIEW", 4500).await;
    let r = index(&a, &t).await;
    assert_eq!(r[1]["saved_cents"], 4500);
    assert_eq!(r[0]["services"], 1);
    assert_eq!(r[0]["saved_cents"], 2850);
    assert_eq!(r[1]["bill"]["balance_cents"], 24000);
    assert_eq!(r[0]["bill"]["due_cents"], 625);
    let x = &state(&a, &t).await["membership_uses"][0];
    call(&a, &t, REVERSE, undo(x), 200).await;
    let r = index(&a, &t).await;
    assert_eq!(r[0]["saved_cents"], 0);
    assert_eq!(r[0]["discounted"], 0);
    assert_eq!(r[0]["original_cents"], 2850);
    assert_eq!(r[1]["saved_cents"], 4500);
}
#[tokio::test]
async fn member_register_role_limits_and_refresh_when_insurance_or_plans_change() {
    let (a, t, _) = demo_with_admin().await;
    let (q, p) = monthly(&a, &t).await;
    for role in ["clinician", "receptionist"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, REGISTER, Value::Null, 403).await;
    }
    let read = demo_staff(&a, &t, "read_only").await;
    let view = index(&a, &read).await;
    call(&a, &read, PREF, pref(&view[0], true), 403).await;
    let mut wrong = q.clone();
    wrong["renewal_of"] = json!(99999);
    call(&a, &t, PREVIEW, wrong, 404).await;
    let mut other = terms();
    other["code"] = json!("SAVINGS");
    let alt = call(
        &a,
        &t,
        PUBLISH,
        publish(other, &Value::Null, "different"),
        200,
    )
    .await;
    let mut swap = q.clone();
    swap["plan_id"] = alt["id"].clone();
    call(&a, &t, PREVIEW, swap, 409).await;
    let plan = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Dental","plan_name":"Coverage"}),
        201,
    )
    .await;
    call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"EX-2","effective_date":q["start"]}),201).await;
    assert_eq!(index(&a, &read).await[0]["renewal"], "insurance");
    call(&a,&t,PUBLISH,json!({"action":"archive","prior_id":p["id"],"confirm":true,"reason":"End offer","request_id":"archive-membership-version-2"}),200).await;
    assert_eq!(index(&a, &read).await[0]["renewal"], "retired");
}
