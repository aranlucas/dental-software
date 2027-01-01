use super::*;
const CLOCK: &str = "/api/workforce/clock";
const CHANGES: &str = "/api/workforce/corrections";
const ROSTER: &str = "/api/workforce/shifts";
const LEAVE: &str = "/api/workforce/leave";
const SUBMIT: &str = "/api/workforce/submit";
const VIEW: &str = "/api/workforce/view?from=2021-01-04&to=2021-01-10";
async fn call(app: &Router, token: &str, path: &str, data: Value, expected: u16) -> Value {
    let (status, result) = authenticated_request(
        app,
        token,
        if data.is_null() { "GET" } else { "POST" },
        path,
        data,
    )
    .await;
    assert_eq!(status, expected, "{path} {result}");
    result
}
async fn post(app: &Router, t: &str, path: &str, data: Value) -> Value {
    call(app, t, path, data, 201).await
}
async fn get(app: &Router, t: &str, path: &str) -> Value {
    call(app, t, path, Value::Null, 200).await
}
async fn uid(app: &Router, t: &str) -> i64 {
    get(app, t, "/api/auth/me").await["id"].as_i64().unwrap()
}
fn approve() -> Value {
    json!({"revision":1,"status":"approved","note":"Reviewed"})
}
fn punch(action: &str, n: i64, entry: &Value) -> Value {
    json!({"request_id":format!("clock-request-{n:05}"),"action":action,"entry_id":entry["entry_id"],"revision":entry["entry_revision"],"paid":false})
}
fn additional(staff: i64) -> Value {
    json!({"staff_id":staff,"request_id":"clock-change-A-001","kind":"add","start":"2021-01-04T08:00","end":"2021-01-04T17:00","reason":"Forgot to clock in",
        "breaks":[{"paid":true,"start":"2021-01-04T10:00","end":"2021-01-04T10:15"},{"paid":false,"start":"2021-01-04T12:00","end":"2021-01-04T13:00"}]})
}
async fn approve_change(app: &Router, admin: &str, row: &Value) -> Value {
    call(
        app,
        admin,
        &format!("{CHANGES}/{}/review", row["id"]),
        approve(),
        200,
    )
    .await
}
#[tokio::test]
async fn staff_clock_is_identity_bound_and_stale_breaks_cannot_be_replayed() {
    let (app, admin, _) = demo_with_admin().await;
    let token = demo_staff(&app, &admin, "receptionist").await;
    let observer = demo_staff(&app, &admin, "read_only").await;
    let mut spoof = punch("in", 1, &Value::Null);
    spoof["staff_id"] = json!(1);
    call(&app, &token, CLOCK, spoof, 422).await;
    let start = punch("in", 1, &Value::Null);
    call(&app, &observer, CLOCK, start.clone(), 403).await;
    let inside = post(&app, &token, CLOCK, start.clone()).await;
    assert_eq!(call(&app, &token, CLOCK, start.clone(), 200).await, inside);
    assert_eq!(inside["staff_id"], uid(&app, &token).await);
    call(&app, &admin, CLOCK, start, 409).await;
    call(&app, &token, CLOCK, punch("in", 2, &Value::Null), 409).await;
    let pause = post(&app, &token, CLOCK, punch("break", 3, &inside)).await;
    assert_eq!(pause["status"], "on_break");
    call(&app, &token, CLOCK, punch("out", 4, &inside), 409).await;
    call(&app, &token, CLOCK, punch("out", 4, &pause), 409).await;
    let resumed = post(&app, &token, CLOCK, punch("resume", 5, &pause)).await;
    let worked = post(&app, &token, CLOCK, punch("out", 6, &resumed)).await;
    assert_eq!(worked["status"], "closed");
    let today = Local::now().date_naive();
    let s = get(
        &app,
        &token,
        &format!(
            "/api/workforce/view?from={}&to={today}",
            today.pred_opt().unwrap()
        ),
    )
    .await;
    assert_eq!(s["entries"].as_array().unwrap().len(), 1);
    assert_eq!(s["entries"][0]["breaks"][0]["paid"], false);
    assert!(s["current"].is_null());
    assert_eq!(s["entries"][0]["events"].as_array().unwrap().len(), 3);
}
#[tokio::test]
async fn requested_corrections_remain_private_and_apply_only_once_after_review() {
    let (app, admin, _) = demo_with_admin().await;
    let staff = demo_staff(&app, &admin, "clinician").await;
    let someone = demo_staff(&app, &admin, "billing").await;
    let id = uid(&app, &staff).await;
    let mut q = additional(id);
    call(&app, &someone, CHANGES, q.clone(), 403).await;
    let row = post(&app, &staff, CHANGES, q.clone()).await;
    assert_eq!(get(&app, &staff, VIEW).await["entries"], json!([]));
    assert_eq!(get(&app, &someone, VIEW).await["changes"], json!([]));
    call(
        &app,
        &someone,
        &format!("{VIEW}&staff_id={id}"),
        Value::Null,
        403,
    )
    .await;
    let state = get(&app, &admin, "/api/state").await;
    for k in crate::workforce::PRIVATE {
        assert!(state.get(*k).is_none())
    }
    let path = format!("{CHANGES}/{}/review", row["id"]);
    call(&app, &staff, &path, approve(), 403).await;
    let accepted = approve_change(&app, &admin, &row).await;
    call(&app, &admin, &path, approve(), 409).await;
    let s = get(&app, &staff, VIEW).await;
    assert_eq!(s["summary"]["work_seconds"], 8 * 3600);
    assert_eq!(s["summary"]["break_seconds"], 75 * 60);
    assert_eq!(s["summary"]["unpaid_seconds"], 60 * 60);
    q["request_id"] = json!("clock-change-B-001");
    call(&app, &staff, CHANGES, q.clone(), 409).await;
    q["kind"] = json!("correct");
    q["revision"] = json!(1);
    q["entry_id"] = accepted["result_entry_id"].clone();
    q["end"] = json!("2021-01-04T18:00");
    let fix = post(&app, &staff, CHANGES, q).await;
    approve_change(&app, &admin, &fix).await;
    let s = get(&app, &staff, VIEW).await;
    assert_eq!(s["summary"]["paid_seconds"], 9 * 3600);
    assert_eq!(s["changes"][1]["prior"]["paid_seconds"], 8 * 3600);
    let cancel=post(&app,&staff,CHANGES,json!({"entry_id":accepted["result_entry_id"],"revision":2,"kind":"void","request_id":"cancel-shift-00001","staff_id":id,"reason":"Duplicate"})).await;
    approve_change(&app, &admin, &cancel).await;
    assert_eq!(get(&app, &staff, VIEW).await["summary"]["paid_seconds"], 0);
}
fn leave(staff: i64) -> Value {
    json!({"staff_id":staff,"request_id":"staff-leave-00001","category":"holiday","reason":"Personal leave","from":"2021-01-05","to":"2021-01-06","paid_minutes_per_day":480})
}
fn scheduled(staff: i64) -> Value {
    json!({"staff_id":staff,"request_id":"roster-entry-0001","job":"Chair","location":"Example","start":"2021-01-05T08:00","end":"2021-01-05T15:30","repeats":3})
}
#[tokio::test]
async fn leave_and_recurring_staff_shifts_cannot_overlap_and_failed_series_roll_back() {
    let (app, admin, _) = demo_with_admin().await;
    let staff = demo_staff(&app, &admin, "clinician").await;
    let id = uid(&app, &staff).await;
    let shift = scheduled(id);
    call(&app, &staff, ROSTER, shift.clone(), 403).await;
    let r = post(&app, &admin, ROSTER, shift.clone()).await;
    assert_eq!(r["shift_ids"].as_array().unwrap().len(), 3);
    let time = post(&app, &staff, LEAVE, leave(id)).await;
    let path = format!("{LEAVE}/{}/review", time["id"]);
    call(&app, &admin, &path, approve(), 409).await;
    let cancel = format!("{ROSTER}/{}/cancel", r["shift_ids"][0]);
    call(
        &app,
        &admin,
        &cancel,
        json!({"revision":1,"remaining":true,"reason":"No longer working"}),
        200,
    )
    .await;
    call(&app, &admin, &path, approve(), 200).await;
    let mut another = scheduled(id);
    another["request_id"] = json!("roster-entry-0002");
    another["start"] = json!("2020-12-29T07:00");
    another["end"] = json!("2020-12-29T17:00");
    call(&app, &admin, ROSTER, another, 409).await;
    let s = get(
        &app,
        &staff,
        "/api/workforce/view?from=2020-12-29&to=2021-01-24",
    )
    .await;
    assert_eq!(s["shifts"], json!([]));
    assert_eq!(s["summary"]["paid_leave_seconds"], 16 * 3600);
    let other = demo_staff(&app, &admin, "receptionist").await;
    assert_eq!(get(&app, &other, VIEW).await["leave"], json!([]));
}
#[tokio::test]
async fn approved_time_locks_hours_and_leave_and_reopening_preserves_the_first_card() {
    let (app, admin, _) = demo_with_admin().await;
    let staff = demo_staff(&app, &admin, "billing").await;
    let id = uid(&app, &staff).await;
    let q = additional(id);
    let edit = post(&app, &staff, CHANGES, q).await;
    let prior = get(&app, &staff, VIEW).await;
    let mut card = json!({"request_id":"submit-time-01001","staff_id":id,"from":"2021-01-04","to":"2021-01-10","snapshot":prior["summary"],"confirm":true});
    call(&app, &staff, SUBMIT, card.clone(), 409).await;
    let accepted = approve_change(&app, &admin, &edit).await;
    call(&app, &staff, SUBMIT, card.clone(), 409).await;
    let time = post(&app, &staff, LEAVE, leave(id)).await;
    call(
        &app,
        &admin,
        &format!("{LEAVE}/{}/review", time["id"]),
        approve(),
        200,
    )
    .await;
    card["snapshot"] = get(&app, &staff, VIEW).await["summary"].clone();
    let submit = post(&app, &staff, SUBMIT, card.clone()).await;
    let path = format!("/api/workforce/periods/{}/review", submit["id"]);
    let mut approval = json!({"status":"approved","revision":1,"rate_cents":2400,"premium_rate_cents":3600,"premium_minutes":600,"note":"Checked","confirm":true});
    call(&app, &admin, &path, approval.clone(), 422).await;
    approval["premium_minutes"] = json!(60);
    let approved = call(&app, &admin, &path, approval, 200).await;
    assert_eq!(approved["estimate"]["estimated_cents"], 58800);
    let request = json!({"staff_id":id,"entry_id":accepted["result_entry_id"],"revision":1,"request_id":"void-after-approval","kind":"void","reason":"Duplicate"});
    call(&app, &staff, CHANGES, request.clone(), 409).await;
    call(
        &app,
        &admin,
        &format!("{LEAVE}/{}/review", time["id"]),
        json!({"status":"cancelled","revision":2,"note":"Cancel"}),
        409,
    )
    .await;
    card["request_id"] = json!("submit-time-01002");
    call(&app, &staff, SUBMIT, card, 409).await;
    let result = call(
        &app,
        &admin,
        &path,
        json!({"revision":2,"status":"reopened","note":"Correction needed"}),
        200,
    )
    .await;
    assert_eq!(result["snapshot"], approved["snapshot"]);
    assert_eq!(result["estimate"], approved["estimate"]);
    post(&app, &staff, CHANGES, request).await;
}
