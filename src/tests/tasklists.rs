use super::implants::state;
use super::ortho::call;
use super::*;
pub(super) const LIST: &str = "/api/tasklists/list";
const MARK: &str = "/api/tasklists/mark";
const MOVE: &str = "/api/tasklists/move";

pub(super) fn link(d: &Value) -> Value {
    json!({"id":d["id"],"path":[[d["id"],d["revision"]]]})
}
fn reference(t: &Value) -> Value {
    json!({"id":t["id"],"revision":t["revision"].as_i64().unwrap_or(0)})
}
pub(super) async fn add(a: &Router, t: &str, name: &str) -> Value {
    call(
        a,
        t,
        LIST,
        json!({"action":"save","name":name,"purpose":"Working queue"}),
        200,
    )
    .await
}
async fn task(a: &Router, t: &str, d: &Value) -> Value {
    call(
        a,
        t,
        "/api/tasks",
        json!({"title":"Practice checkout","task_list":link(d),"patient_id":1}),
        201,
    )
    .await
}
async fn change(a: &Router, t: &str, r: &Value, v: Value, expected: u16) -> Value {
    let uri = format!("/api/tasks/{}", r["id"]);
    let (s, item) = authenticated_request(a, t, "PUT", &uri, v).await;
    assert_eq!(s, expected, "{item}");
    item
}
#[tokio::test]
async fn tasklists_validate_the_path_and_keep_open_work_out_of_archived_lists() {
    let (a, t, _) = demo_with_admin().await;
    let person = demo_staff(&a, &t, "receptionist").await;
    call(
        &a,
        &person,
        LIST,
        json!({"name":"Desk","action":"save"}),
        403,
    )
    .await;
    let desk = add(&a, &t, "Desk").await;
    call(&a, &t, LIST, json!({"name":" desk ","action":"save"}), 409).await;
    let child = call(
        &a,
        &t,
        LIST,
        json!({"name":"Returns","action":"save","parent":link(&desk)}),
        200,
    )
    .await;
    let route = json!({"id":child["id"],"path":[[child["id"],1],[desk["id"],1]]});
    call(
        &a,
        &t,
        LIST,
        json!({"id":desk["id"],"revision":1,"name":"Check-in","action":"save","parent":route}),
        422,
    )
    .await;
    let archive = json!({"id":desk["id"],"action":"archive","revision":1});
    call(&a, &t, LIST, archive.clone(), 409).await;
    let rename = json!({"id":desk["id"],"revision":1,"action":"save","name":"Reception"});
    call(&a, &t, LIST, rename, 200).await;
    call(
        &a,
        &person,
        "/api/tasks",
        json!({"title":"Test","task_list":route}),
        409,
    )
    .await;
    let mut current = route.clone();
    current["path"][1][1] = json!(2);
    let r = call(
        &a,
        &person,
        "/api/tasks",
        json!({"title":"Test","task_list":current}),
        201,
    )
    .await;
    let close = json!({"id":child["id"],"action":"archive","revision":1});
    call(&a, &t, LIST, close.clone(), 409).await;
    change(&a, &t, &r, json!({"status":"done"}), 422).await;
    let finished = change(&a, &t, &r, json!({"revision":1,"status":"done"}), 200).await;
    call(&a, &t, LIST, close, 200).await;
    change(
        &a,
        &person,
        &finished,
        json!({"status":"open","revision":2}),
        409,
    )
    .await;
    let moved = change(
        &a,
        &person,
        &finished,
        json!({"status":"open","revision":2,"task_list":null}),
        200,
    )
    .await;
    assert_eq!(moved["events"][1]["before"]["task_list_id"], child["id"]);
    assert!(moved["task_list_id"].is_null());
}
#[tokio::test]
async fn tasklists_personal_triage_is_private_idempotent_and_new_revisions_are_unread() {
    let (a, t, _) = demo_with_admin().await;
    let other = demo_staff(&a, &t, "clinician").await;
    let list = add(&a, &t, "Desk").await;
    let r = task(&a, &t, &list).await;
    let subscribe = json!({"action":"subscribe","list_id":list["id"],"revision":1,"confirm":true,"request_id":"task-list-subscribe-example"});
    let started = call(&a, &other, MARK, subscribe.clone(), 200).await;
    assert_eq!(started, call(&a, &other, MARK, subscribe, 200).await);
    let mut seen = json!({"action":"read","tasks":[reference(&r)],"request_id":"task-list-reading-check","confirm":true});
    call(&a, &other, MARK, seen.clone(), 409).await;
    seen["previous_id"] = started["id"].clone();
    let read = call(&a, &other, MARK, seen.clone(), 200).await;
    let mine = state(&a, &other).await;
    let theirs = state(&a, &t).await;
    let id = r["id"].to_string();
    assert_eq!(mine["task_inbox"]["seen"][&id], 1);
    assert!(theirs["task_inbox"]["seen"][&id].is_null());
    assert_eq!(mine["task_inbox"]["subscriptions"], json!([list["id"]]));
    assert_eq!(theirs["task_inbox"]["subscriptions"], json!([]));
    assert!(mine.get("task_inbox_updates").is_none());
    assert!(!theirs.to_string().contains("task-list-reading-check"));
    assert_eq!(mine["tasks"], theirs["tasks"]);
    let later = change(&a, &t, &r, json!({"revision":1,"comment":"Handoff"}), 200).await;
    assert_eq!(later["revision"], 2);
    seen["previous_id"] = read["id"].clone();
    seen["request_id"] = json!("read-old-version-check");
    call(&a, &other, MARK, seen.clone(), 409).await;
    seen["action"] = json!("watch");
    seen["tasks"] = json!([reference(&later)]);
    call(&a, &other, MARK, seen, 200).await;
    let personal = state(&a, &other).await;
    assert_eq!(personal["task_inbox"]["seen"][&id], 1);
    assert_eq!(personal["task_inbox"]["watching"], json!([r["id"]]));
}
#[tokio::test]
async fn tasklists_links_check_visit_scope_and_batches_require_the_entire_current_selection() {
    let (a, t, _) = demo_with_admin().await;
    let list = add(&a, &t, "Chair team").await;
    let other = add(&a, &t, "Front desk").await;
    let first = task(&a, &t, &list).await;
    let s = state(&a, &t).await;
    let visit = |r: &Value| json!({"id":r["id"],"start":r["start"],"provider":r["provider"],"status":r["status"]});
    let mut v = json!({"title":"Care coordination","patient_id":1,"appointment":visit(&s["appointments"][1])});
    call(&a, &t, "/api/tasks", v.clone(), 422).await;
    v["appointment"] = visit(&s["appointments"][0]);
    v["appointment"]["provider"] = json!("Dr. Wrong");
    call(&a, &t, "/api/tasks", v.clone(), 409).await;
    v["appointment"] = visit(&s["appointments"][0]);
    let second = call(&a, &t, "/api/tasks", v, 201).await;
    let latest = change(
        &a,
        &t,
        &second,
        json!({"revision":1,"priority":"urgent"}),
        200,
    )
    .await;
    let mut batch = json!({"tasks":[reference(&first),reference(&second)],"task_list":link(&other),"comment":"Handoff"});
    call(&a, &t, MOVE, batch.clone(), 409).await;
    let allowed = super::permissions::setup(&a, &t, "receptionist", json!(["tasks"])).await;
    batch["tasks"][1] = reference(&latest);
    call(&a, &allowed, MOVE, batch.clone(), 403).await;
    let before = state(&a, &t).await;
    assert_eq!(before["tasks"][1], first);
    let saved = call(&a, &t, MOVE, batch, 200).await;
    assert_eq!(saved["moved"], json!([first["id"], second["id"]]));
    let after = state(&a, &t).await;
    assert_eq!(
        after["tasks"][2]["appointment"],
        visit(&s["appointments"][0])
    );
    assert_eq!(after["tasks"][2]["task_list_id"], other["id"]);
    assert_eq!(after["tasks"][2]["priority"], "urgent");
}
