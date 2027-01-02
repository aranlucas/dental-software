use super::implants::state;
use super::ortho::call;
use super::*;
const CHECK: &str = "/api/access/activity";
async fn check(a: &Router, t: &str, key: &Value, changed: bool) {
    let v = call(
        a,
        t,
        CHECK,
        json!({"active":false,"workspace_token":key}),
        200,
    )
    .await;
    assert_eq!(v["workspace_changed"], changed);
    assert!(v.get("workspace_token").is_none());
    assert!(v.get("team").is_none());
    assert!(!v.to_string().contains("Rivera"));
}
#[tokio::test]
async fn workspace_changes_only_include_visible_work_and_personal_preferences() {
    let (a, t, _) = demo_with_admin().await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &front).await;
    let k = &before["workspace_token"];
    assert_eq!(k.as_str().unwrap().len(), 64);
    let clinical = state(&a, &doc).await;
    let d = &clinical["workspace_token"];
    check(&a, &front, k, false).await;
    check(&a, &doc, d, false).await;
    call(&a, &doc, super::tissue::SIGN, super::tissue::exam(), 200).await;
    check(&a, &doc, d, true).await;
    check(&a, &front, k, false).await;
    let mine = &state(&a, &doc).await["workspace_token"];
    let r = &before["tasks"][0];
    let mark = json!({"action":"read","tasks":[{"id":r["id"],"revision":r["revision"].as_i64().unwrap_or(0)}],"confirm":true,"request_id":"workspace-token-update-read"});
    call(&a, &doc, "/api/tasklists/mark", mark, 200).await;
    check(&a, &doc, mine, true).await;
    check(&a, &front, k, false).await;
    let v = call(
        &a,
        &t,
        "/api/tasks",
        json!({"title":"Coordinate new visit"}),
        201,
    )
    .await;
    check(&a, &front, k, true).await;
    let latest = state(&a, &front).await;
    check(&a, &front, &latest["workspace_token"], false).await;
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/tasks/{}", v["id"]),
        json!({"revision":1,"comment":"Important change"}),
    )
    .await;
    assert_eq!(s, 200);
    check(&a, &front, &latest["workspace_token"], true).await;
}
#[test]
fn workspace_changes_upgrade_version_eight_and_do_not_publish_rolled_back_edits() {
    let ok = |res: ApiResult<()>| assert!(res.is_ok());
    let mut c = storage::reference(8).ok().unwrap();
    c.execute("INSERT INTO records(kind,data) VALUES('tasks','{}')", [])
        .unwrap();
    ok(init(&c));
    let user = auth::Actor {
        id: 1,
        name: "A".into(),
        role: "clinician".into(),
        station: String::new(),
    };
    let read = |c: &Connection| crate::changes::marker(c, &user).ok().unwrap();
    let before = read(&c);
    let tx = c.transaction().unwrap();
    tx.execute(
        "UPDATE records SET data=? WHERE kind='tasks'",
        [r#"{"title":"Changed"}"#],
    )
    .unwrap();
    assert_ne!(before, read(&tx));
    tx.rollback().unwrap();
    assert_eq!(before, read(&c));
    c.execute("UPDATE records SET data=data WHERE kind='tasks'", [])
        .unwrap();
    assert_eq!(before, read(&c));
    c.execute("DELETE FROM records WHERE kind='tasks'", [])
        .unwrap();
    assert_ne!(before, read(&c));
}
