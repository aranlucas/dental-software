use super::compare_openings::{at, init, window};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
use chrono::Datelike;

const REVIEW: &str = "/api/office/hours/review";
const APPLY: &str = "/api/office/hours/apply";
const UNDO: &str = "/api/office/hours/undo";
const A: &str = "North chair";
const B: &str = "South chair";
const DOC: &str = "Dr. Lane";
fn request() -> Value {
    json!({"source":date_at(3),"target":date_at(10),"unit":"day","spacing":1,"copies":3,"mode":"fill","include_blocks":false,"provider":"","operatory":"","site_id":null})
}
async fn draft(a: &Router, t: &str, d: &Value, nonce: &str) -> Value {
    let preview = call(a, t, REVIEW, d.clone(), 200).await;
    json!({"draft":d,"confirm":true,"reason":"Review hours","request_id":format!("provider-copy-{nonce}-request"),"stamp":preview["stamp"]})
}
fn reversal(id: &Value) -> Value {
    json!({"copy_id":id,"request_id":format!("undo-provider-hours-{id}"),"confirm":true,"reason":"Revert the publication"})
}
async fn step(a: &Router, t: &str, url: &str, body: Value) -> Value {
    let saved = call(a, t, url, body.clone(), 201).await;
    assert_eq!(saved, call(a, t, url, body, 200).await);
    saved
}
async fn hours(a: &Router, t: &str, from: i64, to: i64) -> Value {
    let path = format!(
        "/api/scheduling/calendar?date_from={}&date_to={}",
        date_at(from).as_str().unwrap(),
        date_at(to).as_str().unwrap()
    );
    call(a, t, &path, Value::Null, 200).await
}
async fn working(a: &Router, t: &str, off: i64, from: &str, to: &str) -> Value {
    call(a,t,"/api/schedules",json!({"start":at(off,from),"end":at(off,to),"kind":"working","provider":DOC,"operatory":A,"status":"active","reason":"Original hours"}),201).await
}
async fn booking(a: &Router, t: &str, off: i64, start: &str, end: &str) -> Value {
    call(a,t,"/api/appointments",json!({"patient_id":4,"provider":DOC,"operatory":A,"reason":"Exam","start":at(off,start),"end":at(off,end)}),201).await
}
#[tokio::test]
async fn schedule_copy_repeats_a_week_in_compact_rules_and_keeps_prior_dates_and_exception_days() {
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = init(&a, &t).await;
    working(&a, &t, 3, "08:00", "12:00").await;
    working(&a, &t, 3, "13:00", "16:00").await;
    working(&a, &t, 5, "08:00", "11:00").await;
    window(&a, &t, B, "Dr. Park", "07:00", "10:00", "working").await;
    window(&a, &t, A, DOC, "09:00", "10:00", "block").await;
    working(&a, &t, 12, "07:00", "08:00").await;
    let mut q = request();
    q["unit"] = json!("week");
    q["site_id"] = x["id"].clone();
    q["include_blocks"] = json!(true);
    let before = state(&a, &t).await;
    let p = call(&a, &t, REVIEW, q.clone(), 200).await;
    assert_eq!(p["added"], 11);
    assert_eq!(p["patterns"], 4);
    assert_eq!(p["skipped"][0]["date"], date_at(12));
    assert_eq!(p["skipped"][0]["why"], "Existing hours");
    assert_eq!(
        state(&a, &t).await["recurring_schedules"],
        before["recurring_schedules"]
    );
    let out = step(&a, &t, APPLY, draft(&a, &t, &q, "week").await).await;
    assert_eq!(out["created_rules"].as_array().unwrap().len(), 4);
    let result = hours(&a, &t, 10, 30).await;
    assert_eq!(result["total_entries"], 12);
    assert!(
        result["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["operatory"] == A)
    );
    assert_eq!(
        hours(&a, &t, 12, 12).await["entries"][0]["start"],
        at(12, "07:00")
    );
    assert_eq!(
        hours(&a, &t, 19, 19).await["entries"][0]["start"],
        at(19, "08:00")
    );
    step(&a, &t, UNDO, reversal(&out["id"])).await;
    assert_eq!(hours(&a, &t, 10, 30).await["total_entries"], 1);
    assert_eq!(state(&a, &t).await["schedules"], before["schedules"]);
}
#[tokio::test]
async fn schedule_copy_replaces_dated_and_recurring_hours_only_after_a_preview_then_undo_restores_both()
 {
    let (a, t, _) = demo_with_admin().await;
    init(&a, &t).await;
    working(&a, &t, 3, "09:00", "17:00").await;
    working(&a, &t, 10, "07:00", "08:00").await;
    let weekday = (Local::now().date_naive() + chrono::Duration::days(10))
        .weekday()
        .number_from_monday();
    call(&a,&t,"/api/recurring-schedules/create",json!({"kind":"working","provider":DOC,"operatory":A,"status":"active","date_from":date_at(10),"date_to":date_at(40),"weekdays":[weekday],"interval_weeks":1,"start_time":"09:00","end_time":"12:00","reason":"Routine"}),201).await;
    let mut d = request();
    d["mode"] = json!("replace");
    d["copies"] = json!(1);
    let mut form = draft(&a, &t, &d, "change").await;
    call(&a, &t, APPLY, form.clone(), 422).await;
    form["confirm_replace"] = json!(true);
    let receipt = step(&a, &t, APPLY, form).await;
    assert_eq!(receipt["replaced"], 2);
    let changed = hours(&a, &t, 10, 10).await;
    assert_eq!(changed["total_entries"], 1);
    assert_eq!(changed["entries"][0]["end"], at(10, "17:00"));
    assert_eq!(
        hours(&a, &t, 17, 17).await["entries"][0]["end"],
        at(17, "12:00")
    );
    step(&a, &t, UNDO, reversal(&receipt["id"])).await;
    assert_eq!(hours(&a, &t, 10, 10).await["total_entries"], 2);
    assert_eq!(state(&a, &t).await["recurring_schedules"][0]["revision"], 3);
}
#[tokio::test]
async fn schedule_copy_requires_a_current_admin_review_and_acknowledgment_of_shared_rooms_or_providers()
 {
    let (a, t, _) = demo_with_admin().await;
    init(&a, &t).await;
    working(&a, &t, 3, "08:00", "12:00").await;
    let d = request();
    let old = draft(&a, &t, &d, "earlier").await;
    for role in ["clinician", "receptionist", "billing"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, REVIEW, d.clone(), 403).await;
        call(&a, &u, APPLY, old.clone(), 403).await;
        call(&a, &u, UNDO, reversal(&json!(1)), 403).await;
    }
    call(
        &a,
        &t,
        "/api/schedules",
        json!({"provider":DOC,"operatory":B,"start":at(10,"11:00"),"end":at(10,"15:00")}),
        201,
    )
    .await;
    call(&a, &t, APPLY, old, 409).await;
    let review = call(&a, &t, REVIEW, d.clone(), 200).await;
    assert_eq!(review["overlapping_days"], 1);
    let mut proposal = draft(&a, &t, &d, "again").await;
    call(&a, &t, APPLY, proposal.clone(), 422).await;
    proposal["confirm_overlaps"] = json!(true);
    let ok = step(&a, &t, APPLY, proposal).await;
    let rule = &ok["created_rules"][0];
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/recurring-schedules/{}", rule["id"]),
        json!({"revision":1,"end_time":"12:30"}),
    )
    .await;
    assert_eq!(s, 200);
    call(&a, &t, UNDO, reversal(&ok["id"]), 409).await;
    let read = demo_staff(&a, &t, "read_only").await;
    call(&a, &read, REVIEW, d.clone(), 403).await;
    call(&a, &read, UNDO, reversal(&ok["id"]), 403).await;
    assert!(
        state(&a, &read)
            .await
            .get("schedule_copies")
            .is_none_or(|r| r == &json!([]))
    );
}
#[tokio::test]
async fn schedule_copy_checks_the_final_calendar_for_bookings_during_replace_and_undo() {
    let (a, t, _) = demo_with_admin().await;
    init(&a, &t).await;
    working(&a, &t, 3, "09:00", "13:00").await;
    working(&a, &t, 10, "07:00", "11:00").await;
    let mut d = request();
    d["mode"] = json!("replace");
    let edit = draft(&a, &t, &d, "book").await;
    booking(&a, &t, 10, "07:30", "08:00").await;
    call(&a, &t, APPLY, edit, 409).await;
    assert_eq!(hours(&a, &t, 10, 12).await["total_entries"], 1);
    d["mode"] = json!("fill");
    let receipt = step(&a, &t, APPLY, draft(&a, &t, &d, "protected").await).await;
    booking(&a, &t, 11, "10:00", "10:30").await;
    call(&a, &t, UNDO, reversal(&receipt["id"]), 409).await;
    let now = state(&a, &t).await;
    assert_eq!(now["schedule_copy_reversals"], json!([]));
    assert_eq!(now["recurring_schedules"][0]["status"], "active");
    assert_eq!(now["ledger"], json!([]));
}
#[tokio::test]
async fn schedule_copy_does_not_silently_move_staff_or_fill_closures_or_invalid_dates() {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = init(&a, &t).await;
    working(&a, &t, 3, "09:00", "13:00").await;
    let d = request();
    let first = state(&a, &t).await["room_placements"][0]["id"].clone();
    call(&a,&t,"/api/office/rooms",json!({"room":A,"site_id":y["id"],"last_id":first,"effective":date_at(12),"reason":"New site"}),201).await;
    let closed = json!({"operation":"close","site_id":x["id"],"title":"Meeting","from":date_at(10),"through":date_at(10),"years":1,"whole_days":true});
    let review = call(&a, &t, "/api/office/closures/review", closed.clone(), 200).await;
    call(&a,&t,"/api/office/closures/save",json!({"draft":closed,"stamp":review["stamp"],"confirm":true,"request_id":"holiday-for-hours-001","reason":"Protect holiday"}),201).await;
    let plan = call(&a, &t, REVIEW, d.clone(), 200).await;
    assert_eq!(plan["skipped"][0]["why"], "Target closure");
    assert_eq!(plan["skipped"][1]["why"], "Room changed office");
    assert_eq!(plan["added"], 1);
    step(&a, &t, APPLY, draft(&a, &t, &d, "holidays").await).await;
    assert_eq!(hours(&a, &t, 11, 11).await["total_entries"], 1);
    assert_eq!(hours(&a, &t, 12, 12).await["total_entries"], 0);
    for (field, bad) in [
        ("copies", json!(53)),
        ("target", date_at(3)),
        ("mode", json!("clear")),
        ("include_blocks", json!("true")),
        ("unit", json!("month")),
        ("spacing", json!(0)),
        ("target", date_at(-1)),
    ] {
        let mut q = d.clone();
        q[field] = bad;
        call(&a, &t, REVIEW, q, 422).await;
    }
}
#[tokio::test]
async fn schedule_copy_does_not_remove_hours_under_an_active_hold() {
    let (a, t, _) = demo_with_admin().await;
    init(&a, &t).await;
    working(&a, &t, 3, "09:00", "13:00").await;
    working(&a, &t, 10, "07:00", "11:00").await;
    let mut d = request();
    d["mode"] = json!("replace");
    let edit = draft(&a, &t, &d, "hold").await;
    call(&a,&t,"/api/appointment-queue",json!({"patient_id":1,"provider":DOC,"operatory":A,"priority":"asap","duration_minutes":30,"procedure_ids":[3],"reason":"Offer"}),201).await;
    let time = json!({"provider":DOC,"operatory":A,"minutes":30,"start":at(10,"07:30")});
    let menu = call(&a, &t, "/api/openings/matches", time.clone(), 200).await;
    call(&a,&t,"/api/openings/hold",json!({"opening":time,"match":menu["matches"][0],"channel":"portal","confirm":true,"request_id":"held-during-shift-copy","minutes":30,"note":"Offer"}),200).await;
    call(&a, &t, APPLY, edit, 409).await;
    assert_eq!(hours(&a, &t, 10, 12).await["total_entries"], 1);
    assert_eq!(state(&a, &t).await["schedule_copies"], json!([]));
}
#[tokio::test]
async fn schedule_copy_warns_only_for_overlaps_that_would_remain_after_publication() {
    let (a, t, _) = demo_with_admin().await;
    init(&a, &t).await;
    working(&a, &t, 3, "08:00", "10:00").await;
    window(&a, &t, B, DOC, "10:00", "12:00", "working").await;
    call(
        &a,
        &t,
        "/api/schedules",
        json!({"operatory":B,"provider":DOC,"start":at(10,"08:00"),"end":at(10,"10:00")}),
        201,
    )
    .await;
    let mut d = request();
    d["copies"] = json!(1);
    let first = call(&a, &t, REVIEW, d.clone(), 200).await;
    assert_eq!(first["overlapping_days"], 1);
    d["mode"] = json!("replace");
    let next = call(&a, &t, REVIEW, d, 200).await;
    assert_eq!(next["replaced"], 1);
    assert_eq!(next["overlapping_days"], 0);
}
