use super::*;
use chrono::Days;
const INFO: &str = "/api/office/setup";
const CHECK: &str = "/api/office/setup-preview";
const APPLY: &str = "/api/office/setup-apply";
async fn call(a: &Router, t: &str, path: &str, v: Value, code: u16) -> Value {
    let (s, out) =
        authenticated_request(a, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, code, "{path} {out}");
    out
}
fn plan() -> Value {
    let today = Local::now().date_naive();
    json!({"office":{"name":"Example Family Dental","email":"front@example.test","phone":"202-555-0148","address":"10 Sample Ave","show_letterhead":true,"footer":"Review only"},
 "site":"Downtown","code":"dt",
 "providers":[{"name":"Dr. Morgan","abbreviation":"DM"},{"name":"Avery Hill","abbreviation":"AH"}],
 "rooms":[{"name":"Room 1","provider":"Dr. Morgan","is_hygiene":false},{"name":"Room 2","provider":"Avery Hill","is_hygiene":true}],
 "visits":[{"name":"Routine","reason":"Routine visit","color":"teal","priority":"normal","minutes":30}],
 "hours":{"weekdays":[1,2,3,4,5,6,7],"date_from":today,"date_to":today.checked_add_days(Days::new(90)),"start_time":"08:00","end_time":"17:00","pause_start":"13:00","pause_end":"14:00"}})
}
fn approval(draft: &Value, expected: &Value) -> Value {
    json!({"draft":draft,"expected":expected,"confirm":true,"request_id":"setup-initial-office-0001"})
}
fn counts(db: &Db) -> (i64, i64) {
    let c = db.lock().unwrap();
    c.query_row(
        "SELECT (SELECT count(*) FROM records),(SELECT count(*) FROM audit)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}
fn next_visit(pid: i64, provider: &str, room: &str, start: &str, end: &str) -> Value {
    let day = Local::now()
        .date_naive()
        .checked_add_days(Days::new(5))
        .unwrap();
    json!({"patient_id":pid,"provider":provider,"operatory":room,"start":format!("{day}T{start}"),"end":format!("{day}T{end}")})
}
#[tokio::test]
async fn setup_guide_is_private_and_rehearses_the_entire_practice_without_creating_any_records() {
    let (a, t, db) = demo_with_admin().await;
    let b = demo_staff(&a, &t, "clinician").await;
    for (path, v) in [
        (INFO, Value::Null),
        (CHECK, json!({"draft":plan()})),
        (APPLY, approval(&plan(), &Value::Null)),
    ] {
        call(&a, &b, path, v, 403).await;
    }
    for (room, start, end) in [("Room 1", "08:30", "09:15"), ("Room 2", "09:15", "09:45")] {
        call(
            &a,
            &t,
            "/api/appointments",
            next_visit(1, "Dr. Morgan", room, start, end),
            201,
        )
        .await;
    }
    let info = call(&a, &t, INFO, Value::Null, 200).await;
    assert_eq!(info["existing"]["rooms"], json!(["Room 1", "Room 2"]));
    assert_eq!(info["existing"]["providers"], json!(["Dr. Morgan"]));
    assert_eq!(info["counts"]["staff"], 2);
    let original = call(&a, &t, "/api/state", Value::Null, 200).await;
    let before = counts(&db);
    let d = plan();
    let check = call(&a, &t, CHECK, json!({"draft":d}), 200).await;
    assert_eq!(check["code"], "DT");
    assert_eq!(check["hours"], 8);
    assert_eq!(counts(&db), before);
    let mut tampered = approval(&d, &check);
    tampered["draft"]["office"]["phone"] = json!("202-555-0135");
    call(&a, &t, APPLY, tampered, 409).await;
    assert_eq!(counts(&db), before);
    let body = approval(&d, &check);
    let result = call(&a, &t, APPLY, body.clone(), 200).await;
    let final_counts = counts(&db);
    assert_eq!(call(&a, &t, APPLY, body, 200).await, result);
    assert_eq!(counts(&db), final_counts);
    call(&a, &t, CHECK, json!({"draft":d}), 409).await;
    let state = call(&a, &t, "/api/state", Value::Null, 200).await;
    for k in ["appointments", "procedures", "patients", "ledger"] {
        assert_eq!(state[k], original[k])
    }
    assert_eq!(state["room_placements"].as_array().unwrap().len(), 2);
    assert_eq!(
        state["office_profiles"][0]["primary_site_id"],
        state["office_sites"][0]["id"]
    );
    assert_eq!(state["visit_types"][0]["minutes"], 30);
    assert_eq!(state["operatories"][1]["is_hygiene"], true);
    let info = call(&a, &t, INFO, Value::Null, 200).await;
    assert_eq!(info["available"], false);
    assert_eq!(info["counts"]["hours"], 8);
    assert_eq!(info["last"]["review"], result);
    call(
        &a,
        &t,
        "/api/appointments",
        next_visit(4, "Avery Hill", "Room 2", "13:15", "13:45"),
        409,
    )
    .await;
    call(
        &a,
        &t,
        "/api/appointments",
        next_visit(4, "Avery Hill", "Room 2", "14:00", "14:30"),
        201,
    )
    .await;
}
#[tokio::test]
async fn setup_rejects_unavailable_hours_incomplete_rosters_and_invalid_late_changes_atomically() {
    let (a, t, db) = demo_with_admin().await;
    let before = counts(&db);
    for (path, value, status) in [
        ("/providers/0/name", json!("Dr. Wrong"), 409),
        ("/providers/1/abbreviation", json!("dm"), 422),
        ("/rooms/0/provider", json!("Unknown"), 422),
        ("/rooms/1/name", json!("Wrong"), 409),
        ("/hours/weekday", json!(3), 422),
        ("/hours/weekdays", json!([1, 1]), 422),
        ("/hours/pause_end", json!("12:10"), 422),
        ("/visits/0/minutes", json!(22), 422),
        ("/visits/0/color", json!("other"), 422),
    ] {
        let mut d = plan();
        if let Some(place) = d.pointer_mut(path) {
            *place = value
        } else {
            d["hours"]["weekday"] = value
        }
        if path == "/providers/0/name" {
            d["rooms"][0]["provider"] = json!("Dr. Wrong")
        }
        call(&a, &t, CHECK, json!({"draft":d}), status).await;
        assert_eq!(counts(&db), before);
    }
    let preview = call(&a, &t, CHECK, json!({"draft":plan()}), 200).await;
    call(
        &a,
        &t,
        "/api/appointments",
        next_visit(4, "Dr. Morgan", "Room 1", "16:00", "17:00"),
        201,
    )
    .await;
    let before = counts(&db);
    call(&a, &t, APPLY, approval(&plan(), &preview), 409).await;
    let mut closed = plan();
    closed["hours"]["end_time"] = json!("15:45");
    call(&a, &t, CHECK, json!({"draft":closed}), 409).await;
    assert_eq!(counts(&db), before);
}
#[tokio::test]
async fn setup_optional_hours_leave_unconfigured_future_scheduling_open() {
    let (a, t, _) = demo_with_admin().await;
    let mut d = plan();
    d["hours"] = Value::Null;
    d["visits"] = json!([]);
    let report = call(&a, &t, CHECK, json!({"draft":d}), 200).await;
    call(&a, &t, APPLY, approval(&d, &report), 200).await;
    call(
        &a,
        &t,
        "/api/appointments",
        next_visit(1, "Dr. Morgan", "Room 1", "18:00", "18:30"),
        201,
    )
    .await;
}
