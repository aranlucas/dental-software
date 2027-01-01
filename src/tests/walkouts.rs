use super::ortho::{call, date_at};
use super::*;
const PREVIEW: &str = "/api/cashier/walkouts/preview";
const SAVE: &str = "/api/cashier/walkouts/save";
fn path(s: &Value) -> String {
    format!("/api/cashier/walkouts/{}", s["id"])
}
fn options() -> Value {
    json!({"day":date_at(0),"patient_id":1,"guarantor_id":1,"members":[1],"message":"Thank you for coming in.","show_next":true,"show_balance":true})
}
async fn entry(a: &Router, t: &str, pid: i64, kind: &str, n: i64, days: i64) {
    call(a,t,"/api/ledger",json!({"patient_id":pid,"kind":kind,"amount_cents":n,"service_date":date_at(days),"description":"Internal insurance review 875","provider":"Office"}),201).await;
}
fn issue(v: &Value, p: &Value) -> Value {
    json!({"selection":v,"digest":p["digest"],"request_id":"issue-walkout-example-1","confirm":true})
}
async fn visit(a: &Router, t: &str) {
    let day = date_at(3);
    let d = day.as_str().unwrap();
    call(a,t,"/api/appointments",json!({"patient_id":1,"start":format!("{d}T09:00"),"end":format!("{d}T10:00"),"provider":"Dr. Morgan","operatory":"Room 1","reason":"Private detail 339"}),201).await;
}
#[tokio::test]
async fn walkouts_reconcile_date_scope_activity_and_reprints_without_raw_reasons_or_account_mutations()
 {
    let (a, t, _) = demo_with_admin().await;
    entry(&a, &t, 1, "charge", 3000, -2).await;
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    entry(&a, &t, 1, "payment", -1500, 0).await;
    entry(&a, &t, 1, "adjustment", -525, 0).await;
    entry(&a, &t, 4, "charge", 700, 0).await;
    visit(&a, &t).await;
    let before = call(&a, &t, "/api/state", Value::Null, 200).await;
    let v = options();
    let b = demo_staff(&a, &t, "billing").await;
    let p = call(&a, &b, PREVIEW, v.clone(), 200).await;
    let snap = &p["snapshot"];
    let total = &snap["amounts"];
    assert_eq!(total["prior"], 3000);
    assert_eq!(total["charges"], 8500);
    assert_eq!(total["patient_payments"], 1500);
    assert_eq!(total["adjustments"], -525);
    assert_eq!(total["balance"], 9475);
    assert_eq!(snap["members"][0]["entries"].as_array().unwrap().len(), 3);
    assert_eq!(
        snap["members"][0]["entries"][0]["treatment"]["code"],
        "DEMO-EXAM"
    );
    assert!(snap["members"][0]["appointment"]["start"].is_string());
    for secret in [
        "Private detail",
        "Internal insurance",
        "Jamie Chen",
        "subscriber_id",
        "claim_id",
        "recorded_by",
        "clinical_note",
    ] {
        assert!(!snap.to_string().contains(secret))
    }
    let input = issue(&v, &p);
    let saved = call(&a, &b, SAVE, input.clone(), 200).await;
    assert_eq!(call(&a, &b, SAVE, input, 200).await, saved);
    let after = call(&a, &t, "/api/state", Value::Null, 200).await;
    for k in [
        "ledger",
        "procedures",
        "appointments",
        "claims",
        "statements",
        "allocations",
    ] {
        assert_eq!(before[k], after[k])
    }
    entry(&a, &t, 1, "payment", -1000, 0).await;
    let copy = call(&a, &b, &path(&saved), Value::Null, 200).await;
    assert_eq!(&copy["snapshot"], snap);
    let mut selected = v.clone();
    selected["day"] = date_at(-2);
    selected["show_next"] = json!(false);
    let past = call(&a, &t, PREVIEW, selected, 200).await;
    assert_eq!(past["snapshot"]["amounts"]["balance"], 3000);
    assert!(past["snapshot"]["members"][0]["appointment"].is_null());
}
#[tokio::test]
async fn walkouts_check_household_hold_and_recipient_changes_and_allow_balance_omission() {
    let (a, t, _) = demo_with_admin().await;
    let m = call(
        &a,
        &t,
        "/api/patients",
        json!({"name":"Family Member","guarantor_id":1}),
        201,
    )
    .await;
    let k = m["id"].as_i64().unwrap();
    entry(&a, &t, 1, "charge", 10000, -2).await;
    entry(&a, &t, 1, "charge", 4000, 0).await;
    entry(&a, &t, k, "payment", -2000, 0).await;
    let mut v = options();
    v["show_balance"] = json!(false);
    for (ids, code) in [
        (json!([1, 4]), 409),
        (json!([1, 1]), 422),
        (json!([k]), 422),
    ] {
        v["members"] = ids;
        call(&a, &t, PREVIEW, v.clone(), code).await;
    }
    v["members"] = json!([1, k]);
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let snap = &p["snapshot"];
    assert!(snap["amounts"]["prior"].is_null() && snap["amounts"]["balance"].is_null());
    assert!(!contains_display_value(snap, "10000"));
    assert_eq!(snap["members"][0]["amounts"]["balance"], Value::Null);
    assert_eq!(snap["amounts"]["charges"], 4000);
    assert_eq!(snap["amounts"]["patient_payments"], 2000);
    let input = issue(&v, &p);
    let s = call(&a, &t, SAVE, input.clone(), 200).await;
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":k,"status":"hold","note":"Sensitive office comment","expected_balance_cents":-2000,"request_id":"Hold-member-0001"}),201).await;
    call(&a, &t, PREVIEW, v, 409).await;
    call(&a, &t, SAVE, input, 409).await;
    call(&a, &t, &path(&s), Value::Null, 409).await;
    let lone = call(&a, &t, PREVIEW, options(), 200).await;
    assert!(!lone.to_string().contains("Family Member"));
    assert!(!lone.to_string().contains("Sensitive office"));
}
#[tokio::test]
async fn walkouts_permissions_withdrawal_and_retry_keep_the_original_snapshot_and_ledger() {
    let (a, t, _) = demo_with_admin().await;
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    let v = options();
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let input = issue(&v, &p);
    let limited = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    call(&a, &limited, SAVE, input.clone(), 403).await;
    let s = call(&a, &t, SAVE, input.clone(), 200).await;
    let close = path(&s) + "/withdraw";
    let data = json!({"patient_id":1,"revision":1,"reason":"New copy requested","confirm":true});
    for role in ["read_only", "clinician", "receptionist"] {
        let token = demo_staff(&a, &t, role).await;
        let allowed = role == "read_only";
        call(&a, &token, PREVIEW, v.clone(), 403).await;
        call(&a, &token, SAVE, input.clone(), 403).await;
        call(
            &a,
            &token,
            &path(&s),
            Value::Null,
            if allowed { 200 } else { 403 },
        )
        .await;
        call(&a, &token, &close, data.clone(), 403).await;
        let state = call(&a, &token, "/api/state", Value::Null, 200).await;
        assert_eq!(
            state["walkouts"].as_array().unwrap().len(),
            usize::from(allowed)
        );
    }
    call(&a, &limited, &close, data.clone(), 403).await;
    let mut wrong = data.clone();
    wrong["patient_id"] = json!(4);
    call(&a, &t, &close, wrong, 422).await;
    let out = call(&a, &t, &close, data.clone(), 200).await;
    assert_eq!(out["status"], "withdrawn");
    assert_eq!(out["snapshot"], s["snapshot"]);
    call(&a, &t, &close, data, 409).await;
    call(&a, &t, &path(&s), Value::Null, 409).await;
    call(&a, &t, SAVE, input, 409).await;
    let state = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(state["walkouts"].as_array().unwrap().len(), 1);
    assert_eq!(state["ledger"][0]["amount_cents"], 8500);
}
#[tokio::test]
async fn walkouts_recheck_changes_in_zero_charge_treatment_and_household_before_release() {
    let (a, t, _) = demo_with_admin().await;
    let mut v = options();
    call(&a, &t, PREVIEW, v.clone(), 422).await;
    let free=call(&a,&t,"/api/procedures",json!({"patient_id":1,"code":"DEMO-REVIEW","description":"Example no charge","fee_cents":0}),201).await;
    call(
        &a,
        &t,
        &format!("/api/procedures/{}/complete", free["id"]),
        json!({}),
        200,
    )
    .await;
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    assert_eq!(
        p["snapshot"]["members"][0]["entries"][0]["label"],
        "No charge"
    );
    assert_eq!(p["snapshot"]["amounts"]["balance"], 0);
    let m = call(
        &a,
        &t,
        "/api/patients",
        json!({"name":"Family Member","guarantor_id":1}),
        201,
    )
    .await;
    v["members"] = json!([1, m["id"]]);
    let q = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let mut invalid = issue(&v, &q);
    invalid["selection"]["message"] = json!("Changed content");
    call(&a, &t, SAVE, invalid, 409).await;
    let saved = call(&a, &t, SAVE, issue(&v, &q), 200).await;
    let (code, item) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/patients/{}", m["id"]),
        json!({"guarantor_id":4}),
    )
    .await;
    assert_eq!(code, 200, "{item}");
    call(&a, &t, &path(&saved), Value::Null, 409).await;
    call(&a, &t, PREVIEW, v, 409).await;
    let state = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(state["ledger"], json!([]));
}
#[tokio::test]
async fn walkouts_report_payer_and_patient_receipts_separately_and_reject_different_dates() {
    let (a, t, _) = demo_with_admin().await;
    let file = super::exchange::recorded(&a, &t, 1).await;
    let id = &file["items"][0]["source"]["packet"]["claim_id"];
    call(
        &a,
        &t,
        &format!("/api/claims/{id}/receive"),
        json!({"amount_cents":4000}),
        200,
    )
    .await;
    entry(&a, &t, 1, "payment", -4500, 0).await;
    let mut v = options();
    let result = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let a1 = &result["snapshot"]["amounts"];
    assert_eq!(a1["insurance_payments"], 4000);
    assert_eq!(a1["patient_payments"], 4500);
    assert_eq!(a1["balance"], 0);
    assert!(!result.to_string().contains("EX-1"));
    assert!(!result.to_string().contains("Fictional Dental"));
    v["day"] = date_at(1);
    call(&a, &t, PREVIEW, v, 422).await;
}
#[tokio::test]
async fn walkouts_portal_shares_only_an_explicit_personal_copy_and_rechecks_on_refresh() {
    use super::portal::{act, enter};
    let (a, t, _) = demo_with_admin().await;
    let dep = call(
        &a,
        &t,
        "/api/patients",
        json!({"name":"Family Member","guarantor_id":1}),
        201,
    )
    .await;
    entry(&a, &t, 1, "payment", -2100, 0).await;
    let mut v = options();
    v["show_balance"] = json!(false);
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let s = call(&a, &t, SAVE, issue(&v, &p), 200).await;
    let mut pass = json!({"patient_id":1,"form_ids":[],"show_balance":false,"walkout_id":s["id"]});
    let desk = demo_staff(&a, &t, "receptionist").await;
    let create = "/api/portal/issue";
    call(&a, &desk, create, pass.clone(), 403).await;
    pass["patient_id"] = json!(4);
    call(&a, &t, create, pass.clone(), 422).await;
    pass["patient_id"] = json!(1);
    v["members"] = json!([1, dep["id"]]);
    let group = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let mut input = issue(&v, &group);
    input["request_id"] = json!("walkout-other-test-family");
    let family = call(&a, &t, SAVE, input, 200).await;
    pass["walkout_id"] = family["id"].clone();
    call(&a, &t, create, pass.clone(), 422).await;
    pass["walkout_id"] = Value::Null;
    let grant = call(&a, &t, create, pass.clone(), 200).await;
    let (_, view) = enter(&a, json!({"pass":grant["pass"]})).await;
    assert!(view["walkout"].is_null());
    pass["walkout_id"] = s["id"].clone();
    let grant = call(&a, &t, create, pass, 200).await;
    let (token, view) = enter(&a, json!({"pass":grant["pass"]})).await;
    assert_eq!(view["walkout"]["entries"][0]["amount_cents"], -2100);
    assert!(view["walkout"]["balance"].is_null() && view["billing"].is_null());
    for k in [
        "Family Member",
        "Internal insurance",
        "request_id",
        "recorded_by",
        "guarantor_id",
        "claim_id",
    ] {
        assert!(!view["walkout"].to_string().contains(k))
    }
    let close = path(&s) + "/withdraw";
    call(
        &a,
        &t,
        &close,
        json!({"patient_id":1,"revision":1,"reason":"Replaced","confirm":true}),
        200,
    )
    .await;
    let after = act(&a, &token, json!({"action":"refresh"}), 200).await;
    assert!(after["walkout"].is_null());
}
