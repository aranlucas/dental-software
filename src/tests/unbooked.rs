use super::benefits::{CALENDAR, RECORD, balance, enroll, plan, terms, usage};
use super::implants::state;
use super::ortho::{call, date_at};
use super::projections::item;
use super::*;
pub(super) const FIND: &str = "/api/reports/unbooked";
pub(super) const TASKS: &str = "/api/unbooked/tasks";
pub(super) async fn finder(a: &Router, t: &str) -> Value {
    call(a, t, FIND, Value::Null, 200).await
}
pub(super) fn assignment(r: &Value, n: usize) -> Value {
    let patients = r["rows"]
        .as_array()
        .unwrap()
        .iter()
        .take(n)
        .map(|s| json!({"patient_id":s["patient_id"],"digest":s["digest"]}))
        .collect::<Vec<_>>();
    json!({"patients":patients,"assignee_id":1,"due_date":date_at(1),"confirm":true,"request_id":"unbooked-followup-00001"})
}
#[tokio::test]
async fn unbooked_excludes_proposed_cases_and_attached_visits_and_shows_accepted_phases_once() {
    let (a, t, _) = demo_with_admin().await;
    let p = item(&a, &t, "DEMO-SERVICE", 5000).await;
    let case=call(&a,&t,"/api/care/cases",json!({"patient_id":1,"name":"Private discussion","follow_up":date_at(1),"options":[
  {"name":"A","lines":[{"procedure_id":3,"fee_cents":8500,"phase":1},{"procedure_id":p["id"],"fee_cents":5000,"phase":2}]},
  {"name":"B","lines":[{"procedure_id":3,"fee_cents":8500,"phase":1}]}]}),201).await;
    let initial = finder(&a, &t).await;
    assert_eq!(initial["rows"].as_array().unwrap().len(), 3);
    assert_eq!(initial["rows"][0]["patient_id"], 4);
    call(&a,&t,&format!("/api/care/cases/{}/decision",case["id"]),json!({"patient_id":1,"revision":1,"option_index":0,"attest":true,"status":"accepted","signer":"Alex Rivera"}),200).await;
    let accepted = finder(&a, &t).await;
    let row = &accepted["rows"][0];
    assert_eq!(row["next"], date_at(0));
    assert_eq!(row["services"].as_array().unwrap().len(), 2);
    assert_eq!(
        row["services"][1]["case"],
        json!({"id":case["id"],"phase":2})
    );
    assert!(!row.to_string().contains("Private discussion"));
    let tomorrow = date_at(1);
    let when = tomorrow.as_str().unwrap();
    call(&a,&t,"/api/appointments",json!({"patient_id":1,"procedure_ids":[3],"start":format!("{when}T10:00"),"end":format!("{when}T10:45"),"provider":"Dr. Morgan","operatory":"Room 1","time_locked":true,"reason":"Private booking"}),201).await;
    let current = finder(&a, &t).await;
    assert_eq!(current["rows"][0]["services"].as_array().unwrap().len(), 1);
    assert_eq!(current["rows"][0]["services"][0]["id"], p["id"]);
    call(&a, &t, TASKS, assignment(&accepted, 1), 409).await;
    call(
        &a,
        &t,
        &format!("/api/procedures/{}/complete", p["id"]),
        json!({}),
        200,
    )
    .await;
    assert_eq!(finder(&a, &t).await["rows"][0]["patient_id"], 4);
}
#[tokio::test]
async fn unbooked_protects_family_identifiers_and_uses_available_year_after_shared_spending() {
    let (a, t, _) = demo_with_admin().await;
    let (plan, e) = plan(&a, &t).await;
    let other = enroll(&a, &t, &plan, 4, "DEMO-123").await;
    call(&a, &t, CALENDAR, terms(&plan), 200).await;
    let before = finder(&a, &t).await;
    call(
        &a,
        &t,
        RECORD,
        usage(&balance(&a, &t, &other).await, 80000, 9000),
        200,
    )
    .await;
    let after = finder(&a, &t).await;
    let active = &after["rows"][0]["coverage"][0];
    assert_eq!(active["available"], 60000);
    assert_eq!(active["individual"]["remaining"], 100000);
    assert_eq!(active["family"]["remaining"], 60000);
    assert_eq!(active["enrollment_id"], e["id"]);
    assert_eq!(active["review"], false);
    for private in ["Jamie Chen", "Private outside", "DEMO-123", "penicillin"] {
        assert!(!after["rows"][0].to_string().contains(private));
    }
    call(&a, &t, TASKS, assignment(&before, 1), 409).await;
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn unbooked_assignment_is_atomic_checked_scoped_and_replay_safe() {
    let (a, t, _) = demo_with_admin().await;
    let r = finder(&a, &t).await;
    let proposed = assignment(&r, 2);
    for role in ["read_only", "clinician", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(
            &a,
            &u,
            FIND,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &u, TASKS, proposed.clone(), 403).await;
    }
    let b = demo_staff(&a, &t, "billing").await;
    for (k, v) in [
        ("due_date", date_at(-1)),
        ("assignee_id", json!(993)),
        ("confirm", json!(false)),
        ("patients", json!([])),
        (
            "patients",
            json!([proposed["patients"][0], proposed["patients"][0]]),
        ),
    ] {
        let mut x = proposed.clone();
        x[k] = v;
        call(&a, &b, TASKS, x, 422).await;
    }
    let mut x = proposed.clone();
    x["patients"][1]["digest"] = json!("wrong");
    call(&a, &b, TASKS, x, 409).await;
    assert_eq!(state(&a, &t).await["treatment_followups"], json!([]));
    let first = call(&a, &b, TASKS, proposed.clone(), 200).await;
    assert_eq!(first["task_ids"].as_array().unwrap().len(), 2);
    assert_eq!(call(&a, &b, TASKS, proposed.clone(), 200).await, first);
    let after = finder(&a, &b).await;
    assert_eq!(after["rows"][0]["task"]["id"], first["task_ids"][0]);
    let mut again = assignment(&after, 2);
    again["request_id"] = json!("another-treatment-assignment-2");
    call(&a, &b, TASKS, again, 409).await;
    call(&a, &t, TASKS, proposed, 409).await;
    let tasks = state(&a, &t).await["tasks"].clone();
    assert_eq!(tasks.as_array().unwrap().len(), 3);
    for data in ["DEMO-EXAM", "Alex Rivera", "202-555", "8500"] {
        assert!(!tasks[1]["title"].to_string().contains(data));
    }
}
#[tokio::test]
async fn unbooked_honors_pause_preferences_and_converts_return_hold_ids_to_patients() {
    let (a, t, _) = demo_with_admin().await;
    let initial = finder(&a, &t).await;
    assert_eq!(initial["rows"][0]["contact"]["phone"], "202-555-0110");
    assert!(initial["rows"][0]["contact"]["text"].is_null());
    call(&a,&t,"/api/reminders/settings",json!({"patient_id":4,"blocked_channels":[],"blocked_events":[],"pause_through":date_at(2),"confirm":true,"note":"Patient requested break"}),200).await;
    call(&a, &t, TASKS, assignment(&initial, 2), 409).await;
    let held = finder(&a, &t).await;
    assert_eq!(held["rows"][1]["contact"], json!({}));
    assert!(!held.to_string().contains("202-555-0111"));
    call(&a, &t, TASKS, assignment(&held, 2), 409).await;
    let p = call(
        &a,
        &t,
        "/api/patients",
        json!({"name":"No calls","phone":"202-555-0188"}),
        201,
    )
    .await;
    call(
        &a,
        &t,
        "/api/procedures",
        json!({"patient_id":p["id"],"code":"T","description":"Exam","fee_cents":6000}),
        201,
    )
    .await;
    let recall = call(
        &a,
        &t,
        "/api/recalls",
        json!({"patient_id":p["id"],"kind":"Exam","due_date":date_at(0)}),
        201,
    )
    .await;
    assert_ne!(p["id"], recall["id"]);
    let queue = call(&a, &t, "/api/retention/queue", Value::Null, 200).await;
    call(&a,&t,"/api/retention/record",json!({"rows":[{"patient_id":p["id"],"digest":queue["rows"][0]["digest"]}],"outcome":"stop","note":"Stopped","request_id":"retention-unbooked-stop","confirm":true}),201).await;
    let blocked = finder(&a, &t).await;
    assert_eq!(blocked["rows"][4]["held"], true);
    assert!(!blocked.to_string().contains("202-555-0188"));
}
