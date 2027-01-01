use super::implants::state;
use super::ortho::{call, date_at};
use super::unbooked::{TASKS, assignment, finder};
use super::*;
pub(super) const INDEX: &str = "/api/unbooked/queue";
pub(super) const LOG: &str = "/api/unbooked/record";
pub(super) async fn first(a: &Router, t: &str) -> Value {
    call(a, t, INDEX, Value::Null, 200).await["rows"][0].clone()
}
pub(super) fn action(r: &Value, kind: &str) -> Value {
    let mut v = json!({"patient_id":r["patient_id"],"digest":r["digest"],"action":kind,"note":"Fictional contact review","request_id":format!("outreach-example-{}-{}",r["patient_id"],kind),"confirm":true});
    if matches!(
        kind,
        "snooze" | "callback" | "considering" | "left_message" | "no_answer"
    ) {
        v["next_day"] = date_at(3);
        v["assignee_id"] = json!(1);
    }
    if !matches!(kind, "snooze" | "reset" | "stop" | "finish") {
        v["channel"] = json!("phone");
    }
    v
}
#[tokio::test]
async fn treatment_outreach_reuses_the_assignment_and_limits_front_desk_data() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let mut assign = assignment(&finder(&a, &t).await, 1);
    assign["due_date"] = date_at(0);
    let run = call(&a, &t, TASKS, assign, 200).await;
    let before = first(&a, &desk).await;
    for private in [
        "DEMO-EXAM",
        "penicillin",
        "fee",
        "insurance",
        "8500",
        "lines",
        "procedures",
        "balance",
    ] {
        assert!(!contains_display_value(&before, private));
    }
    assert_eq!(before["status"], "due");
    assert_eq!(before["attempts"], 0);
    assert_eq!(before["task"]["id"], run["task_ids"][0]);
    let v = action(&before, "callback");
    call(&a, &reader, LOG, v.clone(), 403).await;
    for (k, x, code) in [
        ("next_day", date_at(0), 422),
        ("assignee_id", json!(0), 422),
        ("note", json!(""), 422),
        ("channel", json!("text"), 409),
        ("confirm", json!(false), 422),
        ("contact_id", json!(555), 409),
    ] {
        let mut q = v.clone();
        q[k] = x;
        call(&a, &desk, LOG, q, code).await;
    }
    let result = call(&a, &desk, LOG, v.clone(), 200).await;
    assert_eq!(call(&a, &desk, LOG, v.clone(), 200).await, result);
    assert_eq!(result["task_id"], before["task"]["id"]);
    call(&a, &t, LOG, v, 409).await;
    let after = first(&a, &reader).await;
    assert_eq!(after["status"], "waiting");
    assert_eq!(after["next"], date_at(3));
    assert_eq!(after["attempts"], 1);
    assert_eq!(after["contact"], json!({}));
    assert_eq!(after["task"]["due"], date_at(3));
    let state = state(&a, &t).await;
    assert_eq!(state["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(state["communications"].as_array().unwrap().len(), 1);
    assert_eq!(state["communications"][0]["task_id"], after["task"]["id"]);
    assert_eq!(state["communications"][0]["delivery"], "staff_recorded");
    call(&a, &desk, LOG, action(&after, "connected"), 409).await;
    call(&a, &desk, LOG, action(&after, "stop"), 200).await;
    let stopped = first(&a, &desk).await;
    assert_eq!(stopped["status"], "stopped");
    assert_eq!(stopped["task"], Value::Null);
    assert_eq!(finder(&a, &t).await["rows"][0]["held"], true);
    call(&a, &t, LOG, action(&stopped, "reset"), 200).await;
    assert_eq!(first(&a, &desk).await["attempts"], 0);
    assert_eq!(
        first(&a, &desk).await["history"].as_array().unwrap().len(),
        3
    );
    assert_eq!(finder(&a, &t).await["rows"][0]["held"], false);
}
#[tokio::test]
async fn treatment_outreach_checks_explicit_scheduling_permission_and_both_peoples_preferences() {
    let (a, t, _) = demo_with_admin().await;
    let q = json!({"patient_id":1,"name":"Jamie Chen","relative_id":4,"relationship":"Family","phone":"555-0114","email":"demo@example.test",
    "permissions":["scheduling"],"starts_on":date_at(0),"source":"Patient review","attest":true});
    let id = call(&a, &t, "/api/people/contacts", q.clone(), 201).await["id"].clone();
    let mut emergency = q;
    emergency["name"] = json!("Sam Taylor");
    emergency["relative_id"] = json!(7);
    emergency["permissions"] = json!(["emergency"]);
    emergency["phone"] = json!("555-0199");
    call(&a, &t, "/api/people/contacts", emergency, 201).await;
    let r = first(&a, &t).await;
    assert_eq!(r["named"].as_array().unwrap().len(), 1);
    assert_eq!(r["named"][0]["routes"]["phone"], "555-0114");
    assert!(!r.to_string().contains("555-0199"));
    let mut v = action(&r, "connected");
    v["contact_id"] = id.clone();
    v["channel"] = json!("text");
    call(&a, &t, LOG, v.clone(), 409).await;
    v["channel"] = json!("phone");
    call(&a,&t,"/api/reminders/settings",json!({"patient_id":4,"blocked_channels":["phone"],"blocked_events":[],"pause_through":"","confirm":true,"note":"No calls"}),200).await;
    call(&a, &t, LOG, v.clone(), 409).await;
    let after = first(&a, &t).await;
    assert_eq!(
        after["named"][0]["routes"],
        json!({"email":"demo@example.test"})
    );
    v["digest"] = after["digest"].clone();
    call(&a, &t, LOG, v.clone(), 409).await;
    v["channel"] = json!("email");
    call(&a, &t, LOG, v, 200).await;
    let log = state(&a, &t).await["communications"][0].clone();
    assert_eq!(log["recipient"]["purpose"], "scheduling");
    assert_eq!(log["recipient"]["id"], id);
    let closed = first(&a, &t).await;
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["named"], json!([]));
    assert_eq!(finder(&a, &t).await["rows"][0]["held"], true);
    super::projections::item(&a, &t, "LATER", 5000).await;
    assert_eq!(first(&a, &t).await["status"], "ready");
}
#[tokio::test]
async fn treatment_outreach_defer_and_completion_do_not_create_fictitious_contacts() {
    let (a, t, _) = demo_with_admin().await;
    let begin = first(&a, &t).await;
    call(&a, &t, LOG, action(&begin, "snooze"), 200).await;
    let paused = first(&a, &t).await;
    assert_eq!(paused["status"], "waiting");
    assert_eq!(paused["attempts"], 0);
    assert_eq!(paused["task"]["due"], date_at(3));
    let s = state(&a, &t).await;
    assert_eq!(s["communications"], json!([]));
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    call(&a, &t, LOG, action(&paused, "finish"), 409).await;
    let done = first(&a, &t).await;
    assert_eq!(done["status"], "finish");
    assert_eq!(done["open"], 0);
    assert!(done["contact"].as_object().unwrap().is_empty());
    call(&a, &t, LOG, action(&done, "finish"), 200).await;
    let r = first(&a, &t).await;
    assert_eq!(r["status"], "resolved");
    let s = state(&a, &t).await;
    assert_eq!(s["communications"], json!([]));
    assert_eq!(s["tasks"][1]["status"], "done");
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn treatment_outreach_closed_assignment_and_declined_contact_never_changes_the_chart() {
    let (a, t, _) = demo_with_admin().await;
    let mut batch = assignment(&finder(&a, &t).await, 1);
    batch["due_date"] = date_at(0);
    call(&a, &t, TASKS, batch, 200).await;
    let old = first(&a, &t).await;
    let task = old["task"]["id"].clone();
    let (_, r) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/tasks/{task}"),
        json!({"revision":1,"due_date":date_at(5)}),
    )
    .await;
    assert_eq!(r["revision"], 2);
    call(&a, &t, LOG, action(&old, "declined"), 409).await;
    let current = first(&a, &t).await;
    assert_eq!(current["status"], "upcoming");
    call(&a, &t, LOG, action(&current, "no_answer"), 409).await;
    call(&a, &t, LOG, action(&current, "finish"), 200).await;
    let done = first(&a, &t).await;
    call(&a, &t, LOG, action(&done, "reset"), 200).await;
    let row = first(&a, &t).await;
    call(&a, &t, LOG, action(&row, "declined"), 200).await;
    assert_eq!(first(&a, &t).await["status"], "stopped");
    let s = state(&a, &t).await;
    assert_eq!(s["procedures"][0]["status"], "planned");
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn treatment_outreach_cannot_reopen_an_old_task_over_a_new_assignment() {
    let (a, t, _) = demo_with_admin().await;
    let r = first(&a, &t).await;
    let task = call(&a, &t, LOG, action(&r, "snooze"), 200).await;
    let id = &task["task_id"];
    let after = first(&a, &t).await;
    call(&a, &t, LOG, action(&after, "reset"), 200).await;
    let second = call(&a, &t, TASKS, assignment(&finder(&a, &t).await, 1), 200).await;
    assert_ne!(*id, second["task_ids"][0]);
    let (response, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/tasks/{id}"),
        json!({"revision":2,"status":"open"}),
    )
    .await;
    assert_eq!(response, 409);
    let tasks = state(&a, &t).await["tasks"].clone();
    assert_eq!(tasks[1]["treatment_outreach"], true);
    assert_eq!(tasks[1]["status"], "done");
    assert_eq!(tasks[2]["status"], "open");
}
