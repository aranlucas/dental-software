use super::implants::state;
use super::ortho::call;
use super::*;
const SEND: &str = "/api/staff-chat/send";
const MARK: &str = "/api/staff-chat/mark";
const INBOX: &str = "/api/staff-chat/list";
const SIGNAL: &str = "/api/staff-chat/signal";
fn staff(id: i64, role: &str) -> Value {
    json!({"id":id,"name":if id==1{"Admin"}else{role},"role":role})
}
fn first(to: Value) -> Value {
    json!({"recipients":[to],"body":"Internal sample <private>","request_id":"first-message-local-0001"})
}
fn message(thread: &Value, n: i64) -> Value {
    json!({"thread_id":thread["thread_id"],"body":format!("Office entry {n}"),"request_id":format!("office-message-{n:04}")})
}
fn history(r: &Value) -> String {
    format!("/api/staff-chat/history/{}", r["thread_id"])
}
fn mark(item: &Value, action: &str) -> Value {
    json!({"thread_id":item["thread_id"],"action":action,"through":item["id"]})
}
async fn signal(a: &Router, t: &str) -> Value {
    call(a, t, SIGNAL, Value::Null, 200).await
}
#[tokio::test]
async fn direct_history_is_limited_to_participants_even_for_an_admin_and_never_enters_the_staff_snapshot()
 {
    let (a, t, db) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let billing = demo_staff(&a, &t, "billing").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let view = demo_staff(&a, &t, "read_only").await;
    let before = signal(&a, &t).await;
    let old = state(&a, &doc).await;
    let body = first(staff(3, "billing"));
    let r = call(&a, &doc, SEND, body.clone(), 201).await;
    assert_eq!(call(&a, &doc, SEND, body.clone(), 200).await, r);
    let mut replay = body;
    replay["body"] = json!("Different");
    call(&a, &doc, SEND, replay, 409).await;
    assert_eq!(signal(&a, &t).await, before);
    for user in [&t, &doc, &front, &billing, &view] {
        let s = state(&a, user).await;
        assert!(!s.to_string().contains("Internal sample"));
    }
    assert_eq!(
        old["workspace_token"],
        state(&a, &doc).await["workspace_token"]
    );
    for other in [&t, &front, &view] {
        call(&a, other, &history(&r), Value::Null, 403).await;
        call(&a, other, SEND, message(&r, 45), 403).await;
        call(&a, other, MARK, mark(&r, "read"), 403).await;
    }
    call(&a, &view, INBOX, Value::Null, 403).await;
    call(&a, &view, SIGNAL, Value::Null, 403).await;
    let inbox = call(&a, &billing, INBOX, Value::Null, 200).await;
    assert_eq!(inbox["threads"][0]["unread"], 1);
    assert!(!inbox.to_string().contains("Internal sample"));
    assert!(!inbox.to_string().contains("read_only"));
    let s = signal(&a, &billing).await;
    assert_eq!(s.as_object().unwrap().len(), 2);
    assert_eq!(s["unread"], 1);
    let thread = call(&a, &billing, &history(&r), Value::Null, 200).await;
    assert_eq!(thread["entries"][0]["body"], "Internal sample <private>");
    let answer = call(&a, &billing, SEND, first(staff(2, "clinician")), 201).await;
    assert_eq!(answer["thread_id"], r["thread_id"]);
    let c = db.lock().unwrap();
    assert!(
        c.execute("UPDATE chat_messages SET body='changed'", [])
            .is_err()
    );
    assert!(c.execute("DELETE FROM chat_messages", []).is_err());
}
#[tokio::test]
async fn read_pointers_are_monotone_archive_is_personal_and_a_new_message_returns_to_the_inbox() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let first = call(&a, &t, SEND, first(staff(2, "clinician")), 201).await;
    let second = call(&a, &t, SEND, message(&first, 2), 201).await;
    assert_eq!(signal(&a, &doc).await["unread"], 2);
    call(&a, &doc, MARK, mark(&first, "read"), 200).await;
    assert_eq!(signal(&a, &doc).await["unread"], 1);
    call(&a, &doc, MARK, mark(&first, "archive"), 409).await;
    call(&a, &doc, MARK, mark(&second, "archive"), 200).await;
    let old = call(&a, &doc, MARK, mark(&first, "read"), 200).await;
    assert_eq!(old["through"], second["id"]);
    for (u, archived) in [(&doc, true), (&t, false)] {
        let inbox = call(&a, u, INBOX, Value::Null, 200).await;
        assert_eq!(inbox["threads"][0]["archived"], archived);
        assert_eq!(inbox["threads"][0]["unread"], 0);
    }
    call(&a, &t, SEND, message(&first, 3), 201).await;
    let inbox = call(&a, &doc, INBOX, Value::Null, 200).await;
    assert_eq!(inbox["threads"][0]["archived"], false);
    assert_eq!(inbox["threads"][0]["unread"], 1);
}
#[tokio::test]
async fn only_current_participants_can_see_group_summaries_and_an_old_role_cannot_be_rejoined() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let private = call(&a, &t, SEND, first(staff(2, "clinician")), 201).await;
    let v = json!({"recipients":[staff(2,"clinician"),staff(3,"receptionist")],"title":"Huddle","body":"Meeting at four","request_id":"a-group-for-an-office"});
    let group = call(&a, &t, SEND, v, 201).await;
    let mut reply = message(&group, 2);
    reply["reply_id"] = private["id"].clone();
    call(&a, &doc, SEND, reply.clone(), 422).await;
    reply["reply_id"] = group["id"].clone();
    call(&a, &doc, SEND, reply, 201).await;
    let read = call(&a, &desk, &history(&group), Value::Null, 200).await;
    assert_eq!(read["entries"][1]["quote"]["text"], "Meeting at four");
    let mut blind = mark(&group, "read");
    blind["through"] = private["id"].clone();
    call(&a, &desk, MARK, blind, 422).await;
    let borrowed = format!("{}?before={}", history(&group), private["id"]);
    call(&a, &desk, &borrowed, Value::Null, 422).await;
    for role in ["billing", "clinician"] {
        let (s, r) =
            authenticated_request(&a, &t, "PUT", "/api/staff/2", json!({"role":role})).await;
        assert_eq!(s, 200, "{r}");
    }
    let (_, login) = request(
        &a,
        "POST",
        "/api/auth/login",
        json!({"username":"clinician","password":"Example-only-passphrase-111!"}),
    )
    .await;
    let new = login["token"].as_str().unwrap();
    call(&a, new, &history(&group), Value::Null, 403).await;
    call(&a, new, &history(&private), Value::Null, 403).await;
    call(&a, &desk, SEND, message(&group, 3), 409).await;
    assert_eq!(
        call(&a, &desk, INBOX, Value::Null, 200).await["threads"][0]["closed"],
        true
    );
    let replacement = call(&a, new, SEND, first(staff(1, "admin")), 201).await;
    assert_ne!(replacement["thread_id"], private["thread_id"]);
}
#[tokio::test]
async fn staff_chat_rejects_stale_names_duplicate_members_and_send_restrictions_but_keeps_read_receipts()
 {
    let (a, t, _) = demo_with_admin().await;
    let desk = super::permissions::setup(&a, &t, "receptionist", json!(["messaging"])).await;
    let _unused = demo_staff(&a, &t, "read_only").await;
    let mut input = first(staff(2, "receptionist"));
    input["recipients"][0]["name"] = json!("Different");
    call(&a, &t, SEND, input, 409).await;
    call(&a, &t, SEND, first(staff(3, "read_only")), 409).await;
    call(&a, &t, SEND, first(staff(1, "admin")), 422).await;
    let mut duplicates = first(staff(2, "receptionist"));
    duplicates["title"] = json!("Test");
    duplicates["recipients"] = json!([staff(2, "receptionist"), staff(2, "receptionist")]);
    call(&a, &t, SEND, duplicates, 422).await;
    call(&a, &desk, SEND, first(staff(1, "admin")), 403).await;
    let sent = call(&a, &t, SEND, first(staff(2, "receptionist")), 201).await;
    assert_eq!(
        call(&a, &desk, INBOX, Value::Null, 200).await["can_send"],
        false
    );
    call(&a, &desk, SEND, message(&sent, 99), 403).await;
    call(&a, &desk, MARK, mark(&sent, "read"), 200).await;
    assert_eq!(signal(&a, &desk).await["unread"], 0);
}
#[tokio::test]
async fn staff_chat_history_paging_is_stable_while_new_messages_arrive_and_passive_requests_never_extend_idle_limits()
 {
    let (a, t, db) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let start = call(&a, &t, SEND, first(staff(2, "clinician")), 201).await;
    for n in 1..52 {
        call(&a, &t, SEND, message(&start, n), 201).await;
    }
    let earlier = Utc::now().timestamp() - 600;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET last_active=? WHERE staff_id=2",
            [earlier],
        )
        .unwrap();
    assert_eq!(signal(&a, &doc).await["unread"], 52);
    let channels = call(&a, &doc, INBOX, Value::Null, 200).await;
    assert_eq!(channels["threads"].as_array().unwrap().len(), 1);
    let first = call(&a, &doc, &history(&start), Value::Null, 200).await;
    assert_eq!(first["earlier"], true);
    assert_eq!(first["entries"].as_array().unwrap().len(), 50);
    call(&a, &t, SEND, message(&start, 53), 201).await;
    let older = format!("{}?before={}", history(&start), first["entries"][0]["id"]);
    let last = call(&a, &doc, &older, Value::Null, 200).await;
    assert_eq!(last["earlier"], false);
    assert_eq!(last["entries"].as_array().unwrap().len(), 2);
    assert_eq!(last["entries"][0]["id"], start["id"]);
    let stamp: i64 = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT last_active FROM sessions WHERE staff_id=2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stamp, earlier);
    db.lock()
        .unwrap()
        .execute("UPDATE sessions SET last_active=0 WHERE staff_id=2", [])
        .unwrap();
    call(&a, &doc, SIGNAL, Value::Null, 401).await;
}

#[test]
fn schema_nine_has_a_checked_path_to_participant_scoped_office_messages() {
    let c = storage::reference(9).unwrap_or_else(|e| panic!("{}", e.1));
    init(&c).unwrap_or_else(|e| panic!("{}", e.1));
    init(&c).unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(
        c.query_row("SELECT count(*) FROM chat_threads", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM schema_migrations WHERE version=10",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}
