use super::implants::state;
use super::mailbox::{SEND, STATUS, all, answer, inbound, outbound, pass};
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open;
use super::*;
const ROUTE: &str = "/api/mailbox/route";
fn command(m: &Value, prior: &Value, task: &Value, action: &str) -> Value {
    let mut q = json!({"patient_id":1,"latest_id":m["id"],"action":action,
 "task_revision":task["revision"],"previous_id":prior["id"],"note":"Private handoff in the office only","confirm":true,
 "request_id":format!("conversation-{action}-{}-{}",m["id"],prior["id"])});
    if action == "route" {
        q["assignee_id"] = json!(1);
        q["priority"] = json!("urgent");
        q["due_date"] = date_at(3);
    }
    q
}
#[tokio::test]
async fn conversations_route_open_tasks_and_archive_atomically_while_protecting_internal_notes() {
    let (a, t, _) = demo_with_admin().await;
    let (u, _) = open(&a, &t, pass(1)).await;
    let v = act(&a, &u, inbound(), 200).await;
    let m = all(&a, &t).await.remove(0);
    let mut task = state(&a, &t).await["tasks"][1].clone();
    let request = command(&m, &Value::Null, &task, "route");
    let routed = call(&a, &t, ROUTE, request.clone(), 200).await;
    assert_eq!(routed["task_id"], task["id"]);
    assert_eq!(routed, call(&a, &t, ROUTE, request, 200).await);
    call(
        &a,
        &t,
        ROUTE,
        command(&m, &Value::Null, &task, "archive"),
        409,
    )
    .await;
    task = state(&a, &t).await["tasks"][1].clone();
    assert_eq!(task["priority"], "urgent");
    assert_eq!(task["assignee"]["id"], 1);
    assert_eq!(task["due_date"], date_at(3));
    let note = call(&a, &t, ROUTE, command(&m, &routed, &task, "note"), 200).await;
    let archived = call(&a, &t, ROUTE, command(&m, &note, &task, "archive"), 200).await;
    task = state(&a, &t).await["tasks"][1].clone();
    assert_eq!(task["status"], "done");
    call(&a, &t, ROUTE, command(&m, &archived, &task, "archive"), 409).await;
    let reopened = call(&a, &t, ROUTE, command(&m, &archived, &task, "reopen"), 200).await;
    task = state(&a, &t).await["tasks"][1].clone();
    assert_eq!(task["status"], "open");
    assert_eq!(task["due_date"], date_at(0));
    let close = call(&a, &t, ROUTE, command(&m, &reopened, &task, "archive"), 200).await;
    let reply = act(&a, &u, answer(&v["messages"][0]), 200).await;
    for private in [
        "Private handoff",
        "mail_routes",
        "assignee",
        "urgent",
        "Portal conversation archived",
        "Practice Admin",
    ] {
        assert!(!reply.to_string().contains(private), "{private}");
    }
    let after = state(&a, &t).await;
    assert_eq!(after["tasks"][1]["status"], "open");
    assert_eq!(after["tasks"][1]["assignee"]["id"], 1);
    assert_eq!(after["tasks"].as_array().unwrap().len(), 2);
    call(
        &a,
        &t,
        ROUTE,
        command(&m, &close, &after["tasks"][1], "note"),
        409,
    )
    .await;
}
#[tokio::test]
async fn conversations_can_follow_an_office_message_before_the_patient_replies_and_detect_manual_task_edits()
 {
    let (a, t, _) = demo_with_admin().await;
    let m=call(&a,&t,SEND,json!({"patient_id":1,"subject":"Office greeting","body":"Please contact the office","publish":true}),200).await;
    let (u, v) = open(&a, &t, pass(1)).await;
    let out = call(
        &a,
        &t,
        ROUTE,
        command(&m, &Value::Null, &Value::Null, "route"),
        200,
    )
    .await;
    let task = state(&a, &t).await["tasks"][1].clone();
    let id = task["id"].as_i64().unwrap();
    assert_eq!(out["task_id"], id);
    let (code, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/tasks/{id}"),
        json!({"revision":task["revision"],"priority":"normal"}),
    )
    .await;
    assert_eq!(code, 200);
    call(&a, &t, ROUTE, command(&m, &out, &task, "archive"), 409).await;
    act(&a, &u, answer(&v["messages"][0]), 200).await;
    let row = all(&a, &t).await.pop().unwrap();
    assert_eq!(row["task_id"], id);
    assert_eq!(state(&a, &t).await["tasks"].as_array().unwrap().len(), 2);
    let latest = call(&a, &t, SEND, outbound(&row), 200).await;
    let task = state(&a, &t).await["tasks"][1].clone();
    call(&a, &t, ROUTE, command(&latest, &out, &task, "archive"), 200).await;
    assert_eq!(state(&a, &t).await["tasks"][1]["status"], "done");
}
#[tokio::test]
async fn conversations_respect_assignments_task_restrictions_and_private_read_state() {
    let (a, t, _) = demo_with_admin().await;
    let staff = super::permissions::setup(&a, &t, "clinician", json!(["tasks"])).await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let (u, _) = open(&a, &t, pass(1)).await;
    act(&a, &u, inbound(), 200).await;
    let m = all(&a, &t).await.remove(0);
    let s = state(&a, &t).await;
    let task = &s["tasks"][1];
    let mut q = command(&m, &Value::Null, task, "route");
    call(&a, &reader, ROUTE, q.clone(), 403).await;
    call(&a, &staff, ROUTE, q.clone(), 403).await;
    call(
        &a,
        &staff,
        STATUS,
        json!({"patient_id":1,"latest_id":m["id"],"action":"read"}),
        200,
    )
    .await;
    call(
        &a,
        &staff,
        ROUTE,
        command(&m, &Value::Null, task, "note"),
        403,
    )
    .await;
    q["assignee_id"] = s["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["role"] == "read_only")
        .unwrap()["id"]
        .clone();
    call(&a, &t, ROUTE, q.clone(), 422).await;
    q["assignee_id"] = json!(1);
    q["patient_id"] = json!(4);
    call(&a, &t, ROUTE, q, 409).await;
    assert_eq!(state(&a, &t).await["tasks"][1], *task);
}
