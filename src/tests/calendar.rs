use super::*;
use chrono::Duration;
async fn post(app: &Router, t: &str, path: &str, v: Value, code: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, code, "{path} {out}");
    out
}
fn next() -> String {
    (Local::now().date_naive() + Duration::days(2)).to_string()
}
fn view() -> Value {
    json!({"request_id":"view-example-request-1","name":"Hygiene chairs","layout":{"mode":"rooms","height":90,"step":10,"from":7,"through":19,"rooms":["Room 1","Room 2"],"providers":["Dr. Morgan"],"color":"status","initials":true}})
}
fn draft(a: &Value) -> Value {
    json!({"expected_appointment":a,"provider":a["provider"],"operatory":"Room 2","start":format!("{}T12:00",next()),"end":format!("{}T12:45",next())})
}
fn counts(db: &Db) -> (usize, i64, i64) {
    let db = db.lock().unwrap();
    let count = |k| {
        db.query_row(&format!("SELECT COUNT(*) FROM {k}"), [], |r| r.get(0))
            .unwrap()
    };
    (
        list(&db, "confirmation_events").unwrap_or_default().len(),
        count("appointment_changes"),
        count("audit"),
    )
}
async fn test_visit(app: &Router, t: &str) -> Value {
    post(app,t,"/api/appointments",json!({"start":format!("{}T10:00",next()),"end":format!("{}T10:45",next()),"patient_id":1,"procedure_ids":[3],"confirmation":"confirmed","time_locked":true}),201).await
}
#[tokio::test]
async fn calendar_views_have_strict_settings_and_admin_control() {
    let (app, t, _) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let path = "/api/calendar/views";
    let mut v = view();
    post(&app, &desk, path, v.clone(), 403).await;
    for (key, bad) in [
        ("mode", json!("all")),
        ("rooms", json!(["A", "A"])),
        ("through", json!(7)),
        ("initials", json!(0)),
        ("step", json!(7)),
        ("extra", json!("metadata")),
    ] {
        let mut change = v.clone();
        change["layout"][key] = bad;
        post(&app, &t, path, change, 422).await;
    }
    let first = post(&app, &t, path, v.clone(), 200).await;
    assert_eq!(first, post(&app, &t, path, v.clone(), 200).await);
    v["request_id"] = json!("view-example-request-2");
    post(&app, &t, path, v.clone(), 409).await;
    let state = authenticated_request(&app, &desk, "GET", "/api/state", Value::Null)
        .await
        .1;
    assert_eq!(state["calendar_views"][0]["layout"], v["layout"]);
    let url = format!("{path}/{}/archive", first["id"]);
    post(&app, &desk, &url, json!({"revision":1,"confirm":true}), 403).await;
    post(&app, &t, &url, json!({"revision":1,"confirm":true}), 200).await;
    post(&app, &t, &url, json!({"revision":1,"confirm":true}), 409).await;
    post(&app, &t, path, v, 200).await;
}
#[tokio::test]
async fn preview_does_not_change_confirmation_or_history_and_commit_retains_attached_work() {
    let (app, t, db) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let read = demo_staff(&app, &t, "read_only").await;
    let a = test_visit(&app, &t).await;
    let p = format!("/api/calendar/{}/preview", a["id"]);
    let save = format!("/api/calendar/{}/move", a["id"]);
    let mut plan = draft(&a);
    plan["end"] = json!(format!("{}T13:00", next()));
    post(&app, &read, &p, plan.clone(), 403).await;
    let before = counts(&db);
    let review = post(&app, &desk, &p, plan.clone(), 200).await;
    assert_eq!(counts(&db), before);
    assert_eq!(review["resized"], true);
    assert_eq!(review["after"]["confirmation"], "unconfirmed");
    let mut request = json!({"plan":plan,"expected":review,"confirm":true});
    request["expected"]["after"]["operatory"] = json!("Room 1");
    post(&app, &desk, &save, request.clone(), 409).await;
    assert_eq!(before, counts(&db));
    request["expected"] = review;
    let after = post(&app, &desk, &save, request.clone(), 200).await;
    assert_eq!(after["procedure_ids"], json!([3]));
    assert_eq!(after["operatory"], "Room 2");
    assert_eq!(after["confirmation"], "unconfirmed");
    assert_eq!(counts(&db).0, before.0 + 1);
    assert_eq!(counts(&db).1, before.1 + 1);
    post(&app, &desk, &save, request, 409).await;
    assert_eq!(
        list(&db.lock().unwrap(), "ledger")
            .unwrap_or_default()
            .len(),
        0
    );
}
#[tokio::test]
async fn conflicting_card_moves_and_pattern_edits_leave_the_visit_unchanged() {
    let (app, t, db) = demo_with_admin().await;
    let a = test_visit(&app, &t).await;
    let url = format!("/api/calendar/{}/preview", a["id"]);
    let mut plan = draft(&a);
    plan["procedure_ids"] = json!([]);
    post(&app, &t, &url, plan, 422).await;
    let review = post(&app, &t, &url, draft(&a), 200).await;
    post(&app,&t,"/api/appointments",json!({"start":review["after"]["start"],"end":review["after"]["end"],"patient_id":4,"operatory":"Room 2"}),201).await;
    let before = counts(&db);
    post(
        &app,
        &t,
        &format!("/api/calendar/{}/move", a["id"]),
        json!({"plan":draft(&a),"expected":review,"confirm":true}),
        409,
    )
    .await;
    assert_eq!(counts(&db), before);
    let b = post(
        &app,
        &t,
        &format!("/api/appointments/{}/edit", a["id"]),
        json!({"expected_appointment":a,"pattern":"XXX///XXX"}),
        200,
    )
    .await;
    let mut resize = draft(&b);
    resize["start"] = json!(format!("{}T13:00", next()));
    resize["end"] = json!(format!("{}T14:00", next()));
    post(&app, &t, &url, resize.clone(), 409).await;
    resize["end"] = json!(format!("{}T13:45", next()));
    post(&app, &t, &url, resize, 200).await;
    let current = record(
        &db.lock().unwrap(),
        "appointments",
        a["id"].as_i64().unwrap(),
    )
    .unwrap_or_default();
    assert_eq!(current, b);
}
#[tokio::test]
async fn lone_block_does_not_close_unrelated_hours_for_rooms_or_either_provider() {
    let (app, t, _) = demo_with_admin().await;
    let a = test_visit(&app, &t).await;
    let block = json!({"provider":"Dr. Morgan","operatory":"Room 1","start":format!("{}T09:30",next()),"end":a["start"],"kind":"block"});
    post(&app, &t, "/api/schedules", block, 201).await;
    let mut proposal = json!({"patient_id":4,"provider":"Visiting","secondary_provider":"Dr. Morgan","operatory":"Room 2","start":format!("{}T09:00",next()),"end":format!("{}T09:30",next())});
    post(&app, &t, "/api/appointments", proposal.clone(), 201).await;
    proposal["start"] = json!(format!("{}T09:30", next()));
    proposal["end"] = json!(format!("{}T10:00", next()));
    post(&app, &t, "/api/appointments", proposal.clone(), 409).await;
    proposal["secondary_provider"] = json!("");
    proposal["operatory"] = json!("Room 1");
    post(&app, &t, "/api/appointments", proposal, 409).await;
    let proposal = json!({"patient_id":4,"provider":"Dr. Morgan","operatory":"Room 1","start":a["end"],"end":format!("{}T11:00",next())});
    post(&app, &t, "/api/appointments", proposal, 201).await;
}
