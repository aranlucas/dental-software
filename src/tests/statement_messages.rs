use super::cycles::{SAVE, edit, line, prefs, ready, row};
use super::family_statements::{CHECK, PREPARE, PREVIEW, form, issue, items, prepare};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const RULE: &str = "/api/cycles/messages";
fn rule(priority: i64) -> Value {
    json!({"enabled":true,"confirm":true,"request_id":format!("practice-billing-rule-{priority}"),
 "rule":{"name":"Internal reminder","priority":priority,"billing_type":"standard","minimum_cents":500,"age":"any","claims":"any","plans":"any","missed":0,
 "last_payment":"any","body":"Please review {amount} by {due_date}.","emphasis":"strong"}})
}
fn update(old: &Value, id: i64) -> Value {
    json!({"root_id":old["root_id"].as_i64().unwrap_or(old["id"].as_i64().unwrap()),"last_id":old["id"],"rule":old["rule"],"enabled":true,"request_id":format!("revise-statement-note-{id}"),"confirm":true})
}
async fn enable(a: &Router, t: &str) {
    let r = row(a, t, 1).await;
    let mut b = prefs(&r);
    for k in ["include_notice", "defer_future", "estimate_pending"] {
        b["settings"][k] = json!(true);
    }
    call(a, t, SAVE, b, 200).await;
}
#[tokio::test]
async fn statement_messages_choose_one_current_edition_and_stop_outdated_printing() {
    let (a, t, _) = demo_with_admin().await;
    line(&a, &t, 1, 7890).await;
    let x = call(&a, &t, RULE, rule(99), 200).await;
    assert_eq!(x, call(&a, &t, RULE, rule(99), 200).await);
    assert!(ready(&a, &t, 1).await["notice"].is_null());
    enable(&a, &t).await;
    let first = call(&a, &t, PREVIEW, form(), 200).await;
    let snap = &first["copies"][0]["snapshot"];
    assert_eq!(
        snap["notice"],
        format!("Please review $78.90 by {}.", date_at(30).as_str().unwrap())
    );
    assert_eq!(snap["emphasis"], "strong");
    assert!(!snap.to_string().contains("Internal reminder"));
    assert_eq!(snap["message"], "Call the front desk with questions.");
    let mut v = rule(2);
    v["rule"]["body"] = json!("Help with {amount}.");
    v["rule"]["age"] = json!("current");
    let second = call(&a, &t, RULE, v, 200).await;
    call(&a, &t, PREPARE, prepare(&form(), &first), 409).await;
    let copies = issue(&a, &t, &form()).await;
    assert_eq!(copies[0]["notice_rule_id"], second["id"]);
    assert_eq!(copies[0]["snapshot"]["notice"], "Help with $78.90.");
    let mut other = rule(3);
    other["rule"]["age"] = json!("61");
    call(&a, &t, RULE, other, 200).await;
    call(&a, &t, CHECK, items(&copies), 200).await;
    let mut change = update(&second, 1);
    change["rule"]["body"] = json!("Corrected wording.");
    let latest = call(&a, &t, RULE, change, 200).await;
    call(&a, &t, RULE, update(&second, 2), 409).await;
    call(&a, &t, CHECK, items(&copies), 409).await;
    assert_eq!(state(&a, &t).await["family_statements"], copies);
    let mut retire = update(&latest, 3);
    retire["enabled"] = json!(false);
    retire["rule"] = Value::Null;
    call(&a, &t, RULE, retire, 200).await;
    assert_eq!(row(&a, &t, 1).await["notice"]["rule_id"], x["id"]);
}
#[tokio::test]
async fn statement_messages_use_net_household_receipts_and_only_the_portion_due_today() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    let _ = super::manager::plan(&a, &t, 1, 15000).await;
    enable(&a, &t).await;
    let mut input = rule(1);
    input["rule"]["plans"] = json!("active");
    input["rule"]["missed"] = json!(1);
    call(&a, &t, RULE, input, 200).await;
    assert!(row(&a, &t, 1).await["notice"].is_null());
    let mut input = rule(2);
    input["rule"]["last_payment"] = json!("never");
    let msg = call(&a, &t, RULE, input, 200).await;
    let r = row(&a, &t, 1).await;
    assert_eq!(r["notice"]["rule_id"], msg["id"]);
    assert!(r["notice"]["body"].as_str().unwrap().contains("$75.00"));
    let payment = line(&a, &t, 4, -1700).await;
    assert!(row(&a, &t, 1).await["notice"].is_null());
    call(&a,&t,"/api/refunds/create",json!({"patient_id":4,"payment_id":payment["id"],"amount_cents":1700,"reason":"Payment returned","request_id":"family-notice-refund-123"}),201).await;
    assert_eq!(row(&a, &t, 1).await["notice"]["rule_id"], msg["id"]);
}
#[tokio::test]
async fn statement_messages_admin_versions_validate_filters_placeholders_and_priorities() {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let read = demo_staff(&a, &t, "read_only").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    for user in [&bill, &read, &doc] {
        call(&a, user, RULE, rule(5), 403).await;
    }
    for (k, value) in [
        ("body", json!("{diagnoses}")),
        ("body", json!("}")),
        ("priority", json!(0)),
        ("age", json!("90")),
        ("minimum_cents", json!(-1)),
        ("missed", json!(1)),
        ("claims", json!("insured")),
        ("site_id", json!(999)),
    ] {
        let mut v = rule(4);
        v["rule"][k] = value;
        call(&a, &t, RULE, v, 422).await;
    }
    call(&a, &t, RULE, rule(10), 200).await;
    let mut v = rule(10);
    v["request_id"] = json!("another-message-with-same-priority");
    call(&a, &t, RULE, v, 409).await;
    assert_eq!(state(&a, &doc).await["statement_messages"], json!([]));
    assert_eq!(
        state(&a, &bill).await["statement_messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
