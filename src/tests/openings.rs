use super::*;
use chrono::Duration;

const PREF: &str = "/api/openings/preferences";
const MATCH: &str = "/api/openings/matches";
const HOLD: &str = "/api/openings/hold";

async fn post(app: &Router, t: &str, path: &str, v: Value, code: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, code, "{path} {out}");
    out
}
async fn state(app: &Router, t: &str) -> Value {
    authenticated_request(app, t, "GET", "/api/state", Value::Null)
        .await
        .1
}
fn day(offset: i64) -> String {
    (Local::now().date_naive() + Duration::days(offset)).to_string()
}
fn opening() -> Value {
    json!({"start":format!("{}T10:00",day(3)),"minutes":60,"provider":"Dr. Morgan","operatory":"Room 1"})
}
fn visit(d: i64, pid: i64) -> Value {
    json!({"patient_id":pid,"start":format!("{}T10:00",day(d)),"end":format!("{}T10:45",day(d)),"provider":"Dr. Morgan","operatory":"Room 1","priority":"asap","reason":"Fictional recall"})
}
fn prefs() -> Value {
    json!({"patient_id":1,"days":[1,2,3,4,5,6,7],"earliest":"09:00","latest":"13:00","from":day(1),"through":day(14),"notice_minutes":120,"flexible_provider":false,"note":"Fictional contact preference","status":"available"})
}
fn intent() -> Value {
    json!({"patient_id":1,"reason":"Private scheduling notes","duration_minutes":45,"provider":"Dr. Morgan","operatory":"Room 2","priority":"asap","procedure_ids":[3]})
}
fn hold(m: &Value, channel: &str) -> Value {
    json!({"request_id":"test-one-opening-001","match":m,"opening":opening(),"minutes":30,"channel":channel,"note":"Internal offer note","confirm":true})
}
fn reply(o: &Value, decision: &str) -> Value {
    json!({"patient_id":o["patient_id"],"revision":o["revision"],"decision":decision,"note":"Confirmed with patient","confirm":true})
}
async fn portal(app: &Router, t: &str, pid: i64) -> (String, Value) {
    let issued = post(
        app,
        t,
        "/api/portal/issue",
        json!({"patient_id":pid,"form_ids":[],"show_balance":false}),
        200,
    )
    .await;
    let (s, v) = request(
        app,
        "POST",
        "/api/portal/enter",
        json!({"pass":issued["pass"]}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    (v["token"].as_str().unwrap().into(), v["view"].clone())
}
#[tokio::test]
async fn only_the_addressed_patient_can_convert_a_held_slot_preserving_the_queued_procedures() {
    let (app, t, _) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let q = post(&app, &t, "/api/appointment-queue", intent(), 201).await;
    let matches = post(&app, &desk, MATCH, opening(), 200).await;
    let selected = &matches["matches"][0];
    assert_eq!(selected["source_id"], q["id"]);
    post(&app, &desk, HOLD, hold(selected, "text"), 409).await;
    let o = post(&app, &desk, HOLD, hold(selected, "portal"), 200).await;
    assert_eq!(
        o,
        post(&app, &desk, HOLD, hold(selected, "portal"), 200).await
    );
    assert_eq!(
        post(&app, &t, MATCH, opening(), 200).await["matches"],
        json!([])
    );
    post(&app, &desk, PREF, prefs(), 409).await;
    post(&app, &t, "/api/appointments", visit(3, 7), 409).await;
    let mut other = visit(3, 7);
    other["operatory"] = json!("Room 2");
    post(&app, &t, "/api/appointments", other, 409).await;
    let (other, view) = portal(&app, &t, 4).await;
    assert_eq!(view["reservations"], json!([]));
    let action = json!({"action":"opening","id":o["id"],"start":o["slot"]["start"],"revision":1,"decision":"accepted"});
    let path = "/api/portal/action";
    post(&app, &other, path, action.clone(), 409).await;
    let (token, view) = portal(&app, &t, 1).await;
    let body = view["reservations"].to_string();
    for field in [
        "Internal offer note",
        "Private scheduling notes",
        "Room 1",
        "procedure_ids",
        "operatory",
        "priority",
    ] {
        assert!(!body.contains(field), "{body}");
    }
    assert_eq!(view["reservations"][0]["start"], opening()["start"]);
    let after = post(&app, &token, path, action.clone(), 200).await;
    assert_eq!(after["reservations"], json!([]));
    post(&app, &token, path, action, 409).await;
    let s = state(&app, &t).await;
    let a = &s["appointments"][4];
    assert_eq!(a["confirmation"], "confirmed");
    assert_eq!(a["operatory"], "Room 1");
    assert_eq!(a["procedure_ids"], json!([3]));
    assert_eq!(a["queue_id"], q["id"]);
    assert_eq!(s["appointment_queue"][0]["appointment_id"], a["id"]);
    assert_eq!(
        s["opening_offers"][0]["events"][0]["recorded_by"]["role"],
        "patient_portal"
    );
    assert_eq!(s["ledger"], json!([]));
    assert_eq!(s["procedures"][0]["status"], "planned");
}
#[tokio::test]
async fn earlier_appointment_respects_preferences_confirmation_and_concurrent_changes() {
    let (app, t, _) = demo_with_admin().await;
    let r = demo_staff(&app, &t, "read_only").await;
    post(&app, &r, MATCH, opening(), 403).await;
    let a = post(&app, &t, "/api/appointments", visit(7, 1), 201).await;
    let mut p = prefs();
    p["earliest"] = json!("10:30");
    let saved = post(&app, &t, PREF, p.clone(), 200).await;
    post(&app, &t, PREF, p.clone(), 409).await;
    assert_eq!(
        post(&app, &t, MATCH, opening(), 200).await["matches"],
        json!([])
    );
    p = prefs();
    p["prior_id"] = saved["id"].clone();
    p["notice_minutes"] = json!(10080);
    let second = post(&app, &t, PREF, p.clone(), 200).await;
    assert_eq!(
        post(&app, &t, MATCH, opening(), 200).await["matches"],
        json!([])
    );
    p["prior_id"] = second["id"].clone();
    p["notice_minutes"] = json!(0);
    post(&app, &t, PREF, p, 200).await;
    let result = post(&app, &t, MATCH, opening(), 200).await;
    let m = &result["matches"][0];
    assert_eq!(m["category"], "earlier");
    let o = post(&app, &t, HOLD, hold(m, "phone"), 200).await;
    let path = format!("/api/openings/{}/reply", o["id"]);
    post(
        &app,
        &t,
        &format!("/api/appointments/{}/edit", a["id"]),
        json!({"expected_appointment":a,"reason":"Changed after the offer"}),
        200,
    )
    .await;
    post(&app, &t, &path, reply(&o, "accepted"), 409).await;
    let s = state(&app, &t).await;
    assert_eq!(s["appointments"][4]["start"], a["start"]);
    assert_eq!(s["opening_offers"][0]["status"], "held");
    post(&app, &t, &path, reply(&o, "released"), 200).await;
    post(&app, &t, &path, reply(&o, "accepted"), 409).await;
    let m = post(&app, &t, MATCH, opening(), 200).await;
    let mut payload = hold(&m["matches"][0], "phone");
    payload["request_id"] = json!("test-second-offer-222");
    let o = post(&app, &t, HOLD, payload, 200).await;
    let final_row = post(
        &app,
        &t,
        &format!("/api/openings/{}/reply", o["id"]),
        reply(&o, "accepted"),
        200,
    )
    .await;
    assert_eq!(final_row["appointment_id"], a["id"]);
    let s = state(&app, &t).await;
    assert_eq!(s["appointments"].as_array().unwrap().len(), 5);
    assert_eq!(s["appointments"][4]["start"], opening()["start"]);
    assert_eq!(s["appointments"][4]["priority"], "normal");
    assert_eq!(s["appointments"][4]["confirmation"], "confirmed");
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn expiry_drops_resource_guard_and_declines_suppress_repeat_offers_for_the_same_time() {
    let (app, t, db) = demo_with_admin().await;
    post(&app, &t, "/api/appointment-queue", intent(), 201).await;
    let m = post(&app, &t, MATCH, opening(), 200).await;
    let o = post(&app, &t, HOLD, hold(&m["matches"][0], "phone"), 200).await;
    let id = o["id"].as_i64().unwrap();
    let path = format!("/api/openings/{id}/reply");
    let mut stale = o.clone();
    stale["expires"] = json!(1);
    save(&db.lock().unwrap(), "opening_offers", id, &stale).unwrap_or_else(|e| panic!("{}", e.1));
    post(&app, &t, &path, reply(&o, "accepted"), 409).await;
    assert_eq!(
        post(&app, &t, &path, reply(&o, "released"), 200).await["status"],
        "expired"
    );
    let s = post(&app, &t, MATCH, opening(), 200).await;
    assert_eq!(s, m);
    let mut v = hold(&s["matches"][0], "email");
    v["request_id"] = json!("test-rejected-offer-003");
    let o = post(&app, &t, HOLD, v, 200).await;
    post(
        &app,
        &t,
        &format!("/api/openings/{}/reply", o["id"]),
        reply(&o, "declined"),
        200,
    )
    .await;
    assert_eq!(
        post(&app, &t, MATCH, opening(), 200).await["matches"],
        json!([])
    );
    post(&app, &t, "/api/appointments", visit(3, 7), 201).await;
}
#[tokio::test]
async fn replace_a_missed_visit_once_and_leave_prior_attendance_history_intact() {
    let (app, t, _) = demo_with_admin().await;
    let mut past = visit(-2, 1);
    past["status"] = json!("broken");
    past["priority"] = json!("normal");
    let a = post(&app, &t, "/api/appointments", past, 201).await;
    let m = post(&app, &t, MATCH, opening(), 200).await;
    assert_eq!(m["matches"][0]["category"], "missed");
    let offer = post(&app, &t, HOLD, hold(&m["matches"][0], "phone"), 200).await;
    let out = post(
        &app,
        &t,
        &format!("/api/openings/{}/reply", offer["id"]),
        reply(&offer, "accepted"),
        200,
    )
    .await;
    let s = state(&app, &t).await;
    assert_eq!(s["appointments"][4], a);
    assert_ne!(out["appointment_id"], a["id"]);
    let mut window = opening();
    window["start"] = json!(format!("{}T10:00", day(4)));
    assert_eq!(
        post(&app, &t, MATCH, window, 200).await["matches"],
        json!([])
    );
    post(
        &app,
        &t,
        &format!("/api/appointments/{}/edit", a["id"]),
        json!({"expected_appointment":a,"status":"scheduled"}),
        409,
    )
    .await;
}
#[tokio::test]
async fn slot_search_blockouts_and_group_booking_share_reservation_checks() {
    let (app, t, _) = demo_with_admin().await;
    let mut q = intent();
    q["provider"] = json!("Dr. Byron");
    q["operatory"] = json!("Suite B");
    post(&app, &t, "/api/appointment-queue", q, 201).await;
    let d = day(5);
    let start = format!("{d}T10:00");
    let mut window = json!({"start":start,"end":format!("{d}T11:00"),"provider":"Dr. Byron","operatory":"Suite B"});
    post(&app, &t, "/api/schedules", window.clone(), 201).await;
    let path = format!(
        "/api/scheduling/slots?date_from={d}&date_to={d}&provider=Dr.%20Byron&operatory=Suite%20B&duration_minutes=30&patient_id=4"
    );
    let slots = || authenticated_request(&app, &t, "GET", &path, json!(null));
    assert_eq!(slots().await.1["total"], 3);
    let search = json!({"start":start,"provider":"Dr. Byron","operatory":"Suite B","minutes":60});
    let result = post(&app, &t, MATCH, search.clone(), 200).await;
    let mut input = hold(&result["matches"][0], "portal");
    input["opening"] = search;
    let o = post(&app, &t, HOLD, input, 200).await;
    assert_eq!(slots().await.1["total"], 0);
    window["kind"] = json!("block");
    post(&app, &t, "/api/schedules", window, 409).await;
    let group = json!({"mode":"series","patient_id":4,"start":start,"frequency":"days","every":1,"count":2,"skipped":[1],"members":[{"patient_id":4,"provider":"Dr. Byron","operatory":"Suite B","duration":30,"reason":"Series visit"}]});
    let preview = post(&app, &t, "/api/groups/preview", group, 200).await;
    assert_eq!(preview["issues"], 1);
    assert!(
        preview["rows"][0]["issue"]
            .as_str()
            .unwrap()
            .contains("reserved")
    );
    post(
        &app,
        &t,
        &format!("/api/openings/{}/reply", o["id"]),
        reply(&o, "released"),
        200,
    )
    .await;
    assert_eq!(slots().await.1["total"], 3);
}
