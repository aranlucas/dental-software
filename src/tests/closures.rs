use super::compare_openings::{at, init, query, window};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const REVIEW: &str = "/api/office/closures/review";
const SAVE: &str = "/api/office/closures/save";
const APPT: &str = "/api/appointments";
const NORTH: &str = "North chair";
const SOUTH: &str = "South chair";
const DOC: &str = "Dr. Lane";
fn draft(id: &Value) -> Value {
    json!({"operation":"close","title":"Team meeting","site_id":id,"from":date_at(3),"through":date_at(3),"whole_days":false,"start_time":"09:00","end_time":"10:00","years":1})
}
fn visit(room: &str, time: &str, until: &str) -> Value {
    json!({"patient_id":4,"provider":DOC,"operatory":room,"reason":"Confidential visit","start":at(3,time),"end":at(3,until),"status":"scheduled"})
}
fn release(v: &Value, n: usize, all: bool) -> Value {
    json!({"operation":"reopen","closure_id":v["id"],"occurrence":n,"remaining":all})
}
async fn review(a: &Router, t: &str, d: &Value, nonce: &str) -> Value {
    let view = call(a, t, REVIEW, d.clone(), 200).await;
    json!({"stamp":view["stamp"],"draft":d,"reason":"Fictional practice review","request_id":format!("closure-control-test-{nonce}"),"confirm":true,"keep_bookings":false})
}
async fn apply(a: &Router, t: &str, d: &Value, nonce: &str) -> Value {
    let v = review(a, t, d, nonce).await;
    let out = call(a, t, SAVE, v.clone(), 201).await;
    assert_eq!(call(a, t, SAVE, v, 200).await, out);
    out
}
async fn modify(a: &Router, t: &str, visit: &Value, mut patch: Value, status: u16) -> Value {
    let path = format!("{APPT}/{}", visit["id"]);
    let current = state(a, t).await;
    patch["expected_appointment"] = current["appointments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == visit["id"])
        .unwrap()
        .clone();
    let (s, out) = authenticated_request(a, t, "PUT", &path, patch).await;
    assert_eq!(s, status, "{out}");
    out
}
#[tokio::test]
async fn closures_block_only_the_requested_office_and_update_search_chair_hours_and_capacity() {
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = init(&a, &t).await;
    for r in [NORTH, SOUTH] {
        window(&a, &t, r, DOC, "08:00", "11:00", "working").await;
    }
    let close = apply(&a, &t, &draft(&x["id"]), "schedule").await;
    let on = date_at(3);
    let d = on.as_str().unwrap();
    let url = format!("/api/scheduling/calendar?date_from={d}&date_to={d}");
    let cal = call(&a, &t, &url, Value::Null, 200).await;
    let blocks: Vec<_> = cal["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["kind"] == "block")
        .collect();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["source_kind"], "office_closures");
    assert_eq!(blocks[0]["source_id"], close["id"]);
    assert_eq!(blocks[0]["operatory"], NORTH);
    let capacity = call(
        &a,
        &t,
        &format!("/api/insights/capacity?from={d}&to={d}"),
        Value::Null,
        200,
    )
    .await;
    for row in capacity["rows"].as_array().unwrap() {
        if row["room"] == NORTH {
            assert_eq!(row["open"], 7200);
            assert_eq!(row["blocked"], 3600);
        } else {
            assert_eq!(row["open"], 10800);
            assert_eq!(row["blocked"], 0);
        }
    }
    let slots=call(&a,&t,&format!("/api/scheduling/slots?date_from={d}&date_to={d}&operatory=North%20chair&provider=Dr.%20Lane&duration_minutes=30&step_minutes=30"),Value::Null,200).await;
    assert_eq!(slots["total"], 4);
    let two = call(&a, &t, "/api/scheduling/compare", query(), 200).await;
    assert_eq!(two["total"], 10);
    call(&a, &t, APPT, visit(NORTH, "09:30", "10:00"), 409).await;
    call(&a, &t, APPT, visit(SOUTH, "09:00", "10:00"), 201).await;
    call(&a, &t, APPT, visit(NORTH, "08:30", "09:00"), 201).await;
    call(&a, &t, APPT, visit(NORTH, "10:00", "10:30"), 201).await;
    call(&a, &t, REVIEW, draft(&x["id"]), 409).await;
    apply(&a, &t, &release(&close, 0, false), "restore").await;
    let restored = call(&a, &t, &url, Value::Null, 200).await;
    assert_eq!(restored["total_entries"], 2);
}
#[tokio::test]
async fn closures_require_a_current_review_and_an_explicit_decision_to_retain_bookings() {
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = init(&a, &t).await;
    let body = draft(&x["id"]);
    let stale = review(&a, &t, &body, "old").await;
    let appt = call(&a, &t, APPT, visit(NORTH, "09:30", "10:00"), 201).await;
    call(&a, &t, SAVE, stale, 409).await;
    let view = call(&a, &t, REVIEW, body.clone(), 200).await;
    assert_eq!(view["affected"]["appointments"], 1);
    assert!(!view.to_string().contains("Confidential visit"));
    assert!(!view.to_string().contains("patient_id"));
    let mut ready = review(&a, &t, &body, "ok").await;
    call(&a, &t, SAVE, ready.clone(), 409).await;
    ready["keep_bookings"] = json!(true);
    let record = call(&a, &t, SAVE, ready, 201).await;
    assert_eq!(record["retained_visits"][0]["id"], appt["id"]);
    let after = state(&a, &t).await;
    assert_eq!(
        after["appointments"].as_array().unwrap().last(),
        Some(&appt)
    );
    assert_eq!(after["ledger"], json!([]));
    modify(&a, &t, &appt, json!({"status":"confirmed"}), 200).await;
    modify(
        &a,
        &t,
        &appt,
        json!({"start":at(3,"09:15"),"end":at(3,"09:45")}),
        409,
    )
    .await;
    modify(
        &a,
        &t,
        &appt,
        json!({"start":at(3,"11:15"),"end":at(3,"11:45")}),
        200,
    )
    .await;
    modify(
        &a,
        &t,
        &appt,
        json!({"start":at(3,"09:30"),"end":at(3,"10:00")}),
        409,
    )
    .await;
}
#[tokio::test]
async fn closures_reject_held_times_and_refuse_non_administrators() {
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = init(&a, &t).await;
    let d = draft(&x["id"]);
    let body = review(&a, &t, &d, "held").await;
    for role in ["billing", "receptionist", "clinician", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, REVIEW, d.clone(), 403).await;
        call(&a, &u, SAVE, body.clone(), 403).await;
    }
    call(&a,&t,"/api/appointment-queue",json!({"patient_id":1,"provider":DOC,"operatory":NORTH,"priority":"asap","duration_minutes":30,"procedure_ids":[3],"reason":"Fictional offer"}),201).await;
    let time = json!({"provider":DOC,"operatory":NORTH,"minutes":30,"start":at(3,"09:30")});
    let menu = call(&a, &t, "/api/openings/matches", time.clone(), 200).await;
    call(&a,&t,"/api/openings/hold",json!({"opening":time,"match":menu["matches"][0],"channel":"portal","confirm":true,"request_id":"held-during-closure-010","minutes":30,"note":"Invitation"}),200).await;
    let view = call(&a, &t, REVIEW, d.clone(), 200).await;
    assert_eq!(view["affected"]["holds"], 1);
    assert_eq!(view["affected"]["entries"][0]["id"], Value::Null);
    let mut next = review(&a, &t, &d, "check").await;
    next["keep_bookings"] = json!(true);
    call(&a, &t, SAVE, next, 409).await;
    assert_eq!(state(&a, &t).await["office_closures"], json!([]));
}
#[tokio::test]
async fn closures_limit_holidays_to_valid_dates_and_reopen_one_year_or_a_remaining_series() {
    let (a, t, _) = demo_with_admin().await;
    init(&a, &t).await;
    let mut d = json!({"operation":"close","title":"Holiday","site_id":null,"whole_days":true,"from":"2096-02-29","through":"2096-02-29","years":3});
    call(&a, &t, REVIEW, d.clone(), 422).await;
    d["from"] = json!("2095-12-24");
    d["through"] = json!("2095-12-26");
    let series = apply(&a, &t, &d, "holiday").await;
    assert_eq!(series["periods"][2]["end"], "2097-12-27T00:00");
    let book = |year: i64| json!({"patient_id":1,"provider":DOC,"reason":"Consult","operatory":SOUTH,"start":format!("{year}-12-26T23:45"),"end":format!("{}-12-27T00:15",year)});
    call(&a, &t, APPT, book(2096), 409).await;
    let old = review(&a, &t, &release(&series, 0, true), "stale").await;
    let one = apply(&a, &t, &release(&series, 1, false), "one").await;
    assert_eq!(one["released"], json!([1]));
    call(&a, &t, APPT, book(2096), 201).await;
    call(&a, &t, APPT, book(2095), 409).await;
    call(&a, &t, APPT, book(2097), 409).await;
    call(&a, &t, SAVE, old, 409).await;
    let remaining = apply(&a, &t, &release(&series, 0, true), "all").await;
    assert_eq!(remaining["released"], json!([0, 2]));
    call(&a, &t, APPT, book(2095), 201).await;
    call(&a, &t, APPT, book(2097), 201).await;
    call(&a, &t, REVIEW, release(&series, 0, false), 409).await;
}
#[tokio::test]
async fn closures_current_and_new_rooms_follow_the_effective_date_without_leaking_across_offices() {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = init(&a, &t).await;
    apply(&a, &t, &draft(&x["id"]), "north").await;
    call(
        &a,
        &t,
        "/api/operatories",
        json!({"name":"Satellite","active":true}),
        201,
    )
    .await;
    call(&a, &t, APPT, visit("Satellite", "09:00", "09:30"), 201).await;
    let mut link =
        json!({"room":"Satellite","site_id":x["id"],"reason":"Opening","effective":date_at(1)});
    call(&a, &t, "/api/office/rooms", link.clone(), 409).await;
    link["site_id"] = y["id"].clone();
    call(&a, &t, "/api/office/rooms", link, 201).await;
    call(&a, &t, APPT, visit("Satellite", "09:30", "10:00"), 201).await;
    let mut all_day = json!({"operation":"close","whole_days":true,"site_id":null,"from":date_at(4),"through":date_at(4),"years":1,"title":"Office event"});
    let day = apply(&a, &t, &all_day, "event").await;
    let mut night = visit(SOUTH, "23:00", "23:45");
    night["end"] = json!(at(4, "00:10"));
    call(&a, &t, APPT, night, 409).await;
    call(&a, &t, APPT, visit(NORTH, "23:30", "23:55"), 201).await;
    all_day["site_id"] = x["id"].clone();
    apply(&a, &t, &all_day, "overlap").await;
    let combined = call(&a, &t, REVIEW, release(&day, 0, false), 200).await;
    assert_eq!(combined["overlaps"], 1);
    apply(&a, &t, &release(&day, 0, false), "partial").await;
    let mut v = visit(NORTH, "08:30", "09:00");
    v["start"] = json!(at(4, "08:30"));
    v["end"] = json!(at(4, "09:00"));
    call(&a, &t, APPT, v.clone(), 409).await;
    v["operatory"] = json!(SOUTH);
    call(&a, &t, APPT, v, 201).await;
}
