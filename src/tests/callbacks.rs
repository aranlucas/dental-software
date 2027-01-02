use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const LOG: &str = "/api/callbacks/log";
const POLICY: &str = "/api/callbacks/policy";
fn item(s: &Value, i: usize) -> Value {
    let a = &s["appointments"][i];
    let p = s["patients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == a["patient_id"])
        .unwrap();
    let last = s["visit_callbacks"]
        .as_array()
        .unwrap()
        .iter()
        .rfind(|e| e["appointment_id"] == a["id"]);
    json!({"visit":crate::callbacks::snapshot(a),"identity":{"name":p["name"],"dob":p["dob"]},"patient_id":p["id"],"appointment_id":a["id"],"last_id":last.map(|e|&e["id"])})
}
fn payload(selected: Value, action: &str, key: &str) -> Value {
    let mut q = json!({"items":selected,"action":action,"request_id":format!("visit-callback-request-{action}-{key}"),"confirm":true,"notes":"Private callback note"});
    if matches!(action, "flag" | "attempt" | "assign" | "reopen") {
        q["priority"] = json!("priority");
        q["due_date"] = date_at(2);
    }
    q
}
async fn visit(a: &Router, t: &str, i: usize, days: i64, kind: &Value) -> Value {
    let v = state(a, t).await["appointments"][i].clone();
    let d = date_at(days);
    let day = d.as_str().unwrap();
    let start = format!("{day}T{:02}:00", 9 + i);
    let end = format!("{day}T{:02}:30", 9 + i);
    call(
        a,
        t,
        &format!("/api/appointments/{}/edit", v["id"]),
        json!({"expected_appointment":v,"visit_type_id":kind["id"],"start":start,"end":end}),
        200,
    )
    .await
}
#[tokio::test]
async fn callbacks_apply_to_exact_type_versions_keep_today_and_recheck_stale_rule_selection() {
    let (a, t, _) = demo_with_admin().await;
    let kind=call(&a,&t,"/api/office/types",json!({"name":"Consult","active":true,"reason":"Review","minutes":30,"color":"teal","priority":"normal","provider":"","room":""}),201).await;
    let q = json!({"visit_type_id":kind["id"],"type_revision":1,"active":true,"days":0,"effective":date_at(0),"priority":"priority","instruction":"Ask about the visit","confirm":true,"request_id":"follow-up-new-visit-rule"});
    let u = demo_staff(&a, &t, "clinician").await;
    call(&a, &u, POLICY, q.clone(), 403).await;
    let r = call(&a, &t, POLICY, q.clone(), 200).await;
    assert_eq!(call(&a, &t, POLICY, q, 200).await, r);
    visit(&a, &t, 0, 0, &kind).await;
    visit(&a, &t, 1, 1, &kind).await;
    let mut off = json!({"visit_type_id":kind["id"],"type_revision":1,"active":false,"effective":date_at(0),"previous_id":r["id"],"reason":"Change of plan","confirm":true,"request_id":"disable-visit-callbacks"});
    call(&a, &t, POLICY, off.clone(), 422).await;
    off["effective"] = date_at(1);
    call(&a, &t, POLICY, off, 200).await;
    let s = state(&a, &t).await;
    let mut first = item(&s, 0);
    let mut second = item(&s, 1);
    call(
        &a,
        &u,
        LOG,
        payload(json!([first]), "dismiss", "today"),
        409,
    )
    .await;
    first["rule_id"] = r["id"].clone();
    call(
        &a,
        &u,
        LOG,
        payload(json!([first]), "dismiss", "today"),
        200,
    )
    .await;
    second["rule_id"] = r["id"].clone();
    call(
        &a,
        &u,
        LOG,
        payload(json!([second]), "dismiss", "tomorrow"),
        409,
    )
    .await;
    second["rule_id"] = Value::Null;
    call(
        &a,
        &u,
        LOG,
        payload(json!([second]), "dismiss", "tomorrow"),
        409,
    )
    .await;
    call(
        &a,
        &u,
        LOG,
        payload(json!([second]), "flag", "tomorrow"),
        200,
    )
    .await;
}
#[tokio::test]
async fn callbacks_only_close_rechecked_batches_and_never_write_private_notes_to_shared_tasks() {
    let (a, t, _) = demo_with_admin().await;
    let staff = demo_staff(&a, &t, "receptionist").await;
    let u = demo_staff(&a, &t, "clinician").await;
    visit(&a, &t, 0, -2, &Value::Null).await;
    visit(&a, &t, 1, -2, &Value::Null).await;
    let initial = state(&a, &t).await;
    for i in [0, 1] {
        let q = payload(json!([item(&initial, i)]), "flag", &format!("flag-{i}"));
        call(&a, &staff, LOG, q.clone(), 403).await;
        call(&a, &u, LOG, q, 200).await;
    }
    let s = state(&a, &t).await;
    let batch = payload(json!([item(&s, 0), item(&s, 1)]), "complete", "pair");
    visit(&a, &t, 1, -1, &Value::Null).await;
    call(&a, &u, LOG, batch, 409).await;
    let updated = state(&a, &t).await;
    assert_eq!(s["visit_callbacks"], updated["visit_callbacks"]);
    let both = payload(
        json!([item(&updated, 0), item(&updated, 1)]),
        "complete",
        "pair",
    );
    let done = call(&a, &u, LOG, both.clone(), 200).await;
    assert_eq!(done, call(&a, &u, LOG, both, 200).await);
    let current = state(&a, &t).await;
    assert_eq!(current["visit_callbacks"].as_array().unwrap().len(), 4);
    assert_eq!(current["visit_callbacks"][3]["closed"], true);
    for k in [
        "tasks",
        "communications",
        "ledger",
        "procedures",
        "appointments",
    ] {
        assert_eq!(current[k], updated[k]);
    }
    assert!(
        !state(&a, &staff)
            .await
            .to_string()
            .contains("Private callback note")
    );
    let h = call(
        &a,
        &u,
        "/api/patients/1/clinical-history/print?kind=visit_callbacks&q=private",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 2);
    call(
        &a,
        &t,
        LOG,
        payload(json!([item(&current, 0)]), "reopen", "reopened"),
        200,
    )
    .await;
}
#[tokio::test]
async fn callbacks_check_identity_contacts_confirmed_attempts_and_require_a_real_past_encounter() {
    let (a, t, _) = demo_with_admin().await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    visit(&a, &t, 0, 1, &Value::Null).await;
    let s = state(&a, &t).await;
    let req = payload(json!([item(&s, 0)]), "flag", "a");
    call(&a, &restricted, LOG, req.clone(), 403).await;
    call(&a, &t, LOG, req, 200).await;
    let future = state(&a, &t).await;
    call(
        &a,
        &t,
        LOG,
        payload(json!([item(&future, 0)]), "complete", "f"),
        409,
    )
    .await;
    visit(&a, &t, 0, -2, &Value::Null).await;
    let s = state(&a, &t).await;
    let mut q = payload(json!([item(&s, 0)]), "reached", "conversation");
    q["channel"] = json!("phone");
    q["at"] = json!(format!("{}T13:00", date_at(-1).as_str().unwrap()));
    q["resolved"] = json!(true);
    call(&a, &t, LOG, q.clone(), 422).await;
    q["verified"] = json!(true);
    let mut bad = q.clone();
    bad["items"][0]["identity"]["name"] = json!("Incorrect patient");
    call(&a, &t, LOG, bad, 409).await;
    call(&a, &t, LOG, q, 200).await;
    let s = state(&a, &t).await;
    call(
        &a,
        &t,
        LOG,
        payload(json!([item(&s, 0)]), "addendum", "detail"),
        200,
    )
    .await;
    assert_eq!(state(&a, &t).await["visit_callbacks"][2]["closed"], true);
}
