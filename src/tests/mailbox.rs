use super::implants::state;
use super::ortho::call;
use super::portal::act;
use super::portal_accounts::open;
use super::*;
pub(super) const SEND: &str = "/api/portal/reply";
pub(super) const STATUS: &str = "/api/mailbox/status";
pub(super) fn pass(pid: i64) -> Value {
    json!({"patient_id":pid,"form_ids":[],"show_balance":false})
}
pub(super) fn inbound() -> Value {
    json!({"action":"message","subject":"Question about my visit","body":"Where is reception?","request_id":"first-message-question-1"})
}
pub(super) fn outbound(last: &Value) -> Value {
    json!({"patient_id":1,"reply_to":last["id"],"body":"On the left by reception.","publish":true,"request_id":"response-to-portal-1"})
}
pub(super) fn answer(last: &Value) -> Value {
    json!({"action":"message","reply_to":last["key"],"body":"Is there a lift?","request_id":"reply-to-office-1"})
}
pub(super) async fn all(a: &Router, t: &str) -> Vec<Value> {
    state(a, t).await["communications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["channel"] == "portal")
        .cloned()
        .collect()
}
#[tokio::test]
async fn mailbox_threads_reuse_one_open_or_completed_task_preserving_staff_assignment() {
    let (a, t, _) = demo_with_admin().await;
    let (user, _) = open(&a, &t, pass(1)).await;
    for _ in 0..2 {
        act(&a, &user, inbound(), 200).await;
    }
    let m = all(&a, &t).await;
    assert_eq!(m.len(), 1);
    let root = &m[0];
    let id = root["task_id"].as_i64().unwrap();
    let sent = call(&a, &t, SEND, outbound(root), 200).await;
    assert_eq!(sent, call(&a, &t, SEND, outbound(root), 200).await);
    assert_eq!(sent["thread_id"], root["id"]);
    assert_eq!(sent["reply_to"], root["id"]);
    assert_eq!(sent["subject"], root["subject"]);
    let (s,_)=authenticated_request(&a,&t,"PUT",&format!("/api/tasks/{id}"),json!({"revision":1,"status":"done","assignee_id":1,"priority":"urgent","comment":"Private note to colleague"})).await;
    assert_eq!(s, 200);
    let view = act(&a, &user, json!({"action":"refresh"}), 200).await;
    let row = &view["messages"][1];
    assert_eq!(row["thread"], view["messages"][0]["key"]);
    assert_eq!(row["read"], false);
    let seen = json!({"action":"read_messages","latest":row["key"]});
    for _ in 0..2 {
        let v = act(&a, &user, seen.clone(), 200).await;
        assert_eq!(v["messages"][1]["read"], true);
    }
    let reply = answer(row);
    let v = act(&a, &user, reply.clone(), 200).await;
    act(&a, &user, reply, 200).await;
    assert_eq!(v["messages"][2]["thread"], view["messages"][0]["key"]);
    for key in [
        "task_id",
        "request_id",
        "fingerprint",
        "Private note",
        "Practice Admin",
        "recorded_by",
        "assignee",
        "in_portal",
        "reply_to",
        "mail_events",
        "urgent",
        "thread_id",
    ] {
        assert!(!v["messages"].to_string().contains(key), "{key}");
    }
    let s = state(&a, &t).await;
    assert_eq!(s["mail_events"].as_array().unwrap().len(), 1);
    assert_eq!(s["tasks"].as_array().unwrap().len(), 2);
    let task = &s["tasks"][1];
    assert_eq!(task["status"], "open");
    assert_eq!(task["assignee"]["id"], 1);
    assert_eq!(task["priority"], "urgent");
    assert_eq!(s["communications"][2]["task_id"], id);
    let mut extra = answer(&v["messages"][2]);
    extra["request_id"] = json!("next-patient-thread-reply");
    let next = act(&a, &user, extra, 200).await;
    assert_eq!(next["messages"].as_array().unwrap().len(), 4);
    assert_eq!(state(&a, &t).await["tasks"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn mailbox_never_joins_matching_subjects_or_other_patients_and_refuses_stale_replies() {
    let (a, t, _) = demo_with_admin().await;
    let (u, _) = open(&a, &t, pass(1)).await;
    let (other, _) = open(&a, &t, pass(4)).await;
    let start = act(&a, &u, inbound(), 200).await;
    let first = &start["messages"][0];
    let mut fresh = inbound();
    fresh["request_id"] = json!("another-portal-query");
    let now = act(&a, &u, fresh, 200).await;
    assert_ne!(first["thread"], now["messages"][1]["thread"]);
    let m = all(&a, &t).await;
    assert_ne!(m[0]["task_id"], m[1]["task_id"]);
    let mut wrong = outbound(&m[0]);
    wrong["patient_id"] = json!(4);
    call(&a, &t, SEND, wrong, 409).await;
    let mut q = outbound(&m[0]);
    q["subject"] = json!("Different topic");
    call(&a, &t, SEND, q, 422).await;
    call(&a, &t, SEND, outbound(&m[0]), 200).await;
    act(&a, &u, answer(first), 409).await;
    act(&a, &other, answer(first), 409).await;
    act(
        &a,
        &other,
        json!({"action":"read_messages","latest":first["key"]}),
        409,
    )
    .await;
    let mut stale = outbound(&m[0]);
    stale["request_id"] = json!("staff-retry-other-key");
    call(&a, &t, SEND, stale, 409).await;
    let mut changed = outbound(&m[0]);
    changed["body"] = json!("Changed body");
    call(&a, &t, SEND, changed, 409).await;
    let mut status = json!({"patient_id":1,"latest_id":m[0]["id"],"action":"read"});
    call(&a, &t, STATUS, status.clone(), 409).await;
    status["latest_id"] = m[1]["id"].clone();
    let desk = demo_staff(&a, &t, "receptionist").await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let seen = call(&a, &desk, STATUS, status.clone(), 200).await;
    assert_eq!(seen, call(&a, &desk, STATUS, status.clone(), 200).await);
    assert_ne!(
        seen["id"],
        call(&a, &t, STATUS, status.clone(), 200).await["id"]
    );
    status["action"] = json!("unread");
    call(&a, &reader, STATUS, status.clone(), 403).await;
    call(&a, &desk, STATUS, status, 200).await;
    assert_eq!(all(&a, &t).await.len(), 3);
    assert!(
        act(&a, &other, json!({"action":"refresh"}), 200).await["messages"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
#[tokio::test]
async fn mailbox_links_only_portal_messages_and_respects_contact_permissions() {
    let (a, t, _) = demo_with_admin().await;
    let staff = super::permissions::setup(&a, &t, "clinician", json!(["outreach"])).await;
    let (u, _) = open(&a, &t, pass(1)).await;
    let private=call(&a,&t,"/api/team/contacts",json!({"patient_id":1,"channel":"phone","direction":"inbound","subject":"Private","body":"For staff only","outcome":"received"}),201).await;
    call(&a, &t, SEND, outbound(&private), 409).await;
    act(&a, &u, inbound(), 200).await;
    let rows = all(&a, &t).await;
    call(&a, &staff, SEND, outbound(&rows[0]), 403).await;
    assert_eq!(all(&a, &t).await.len(), 1);
    let mut malformed = inbound();
    malformed["thread_id"] = rows[0]["id"].clone();
    act(&a, &u, malformed, 422).await;
}
#[tokio::test]
async fn mailbox_patient_reply_does_not_reassign_an_unrelated_outreach_callback() {
    let (a, t, db) = demo_with_admin().await;
    let original = {
        let c = db.lock().unwrap();
        let task=crate::team::create_task(&c,json!({"patient_id":1,"title":"Return call about recall","due_date":super::ortho::date_at(3)})).unwrap_or_else(|e|panic!("{}",e.1));
        crate::workflow::create(&c,"communications",json!({"patient_id":1,"channel":"portal","direction":"outbound","subject":"Recall","body":"Contact us","delivery":"in_portal","outcome":"posted","task_id":task["id"]})).unwrap_or_else(|e|panic!("{}",e.1));
        task
    };
    let (u, start) = open(&a, &t, pass(1)).await;
    act(&a, &u, answer(&start["messages"][0]), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["tasks"][1], original);
    assert_ne!(s["communications"][1]["task_id"], original["id"]);
    assert_eq!(s["tasks"][2]["id"], s["communications"][1]["task_id"]);
}
