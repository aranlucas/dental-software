use super::compare_openings::{at, init, query, window};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const NORTH: &str = "North chair";
const SOUTH: &str = "South chair";
const EXTRA: &str = "Side chair";
const NURSE: &str = "Hygienist Sam";
const VISIT: &str = "/api/appointments";
const DOC: &str = "Dr. Parker";
const SEARCH: &str = "/api/scheduling/compare";
const ASSIGN: &str = "/api/office/rooms";
fn both(start: &str, end: &str) -> Value {
    json!({"patient_id":4,"provider":NURSE,"secondary_provider":DOC,"operatory":NORTH,"start":at(3,start),"end":at(3,end),"reason":"Visit"})
}
async fn open(a: &Router, t: &str) -> (Value, Value) {
    let result = init(a, t).await;
    call(
        a,
        t,
        "/api/operatories",
        json!({"name":EXTRA,"active":true}),
        201,
    )
    .await;
    window(a, t, NORTH, NURSE, "08:00", "12:00", "working").await;
    window(a, t, SOUTH, DOC, "08:00", "12:00", "working").await;
    result
}
async fn chair(a: &Router, t: &str, x: &Value) -> Value {
    call(
        a,
        t,
        ASSIGN,
        json!({"site_id":x["id"],"room":EXTRA,"effective":date_at(2),"reason":"First assignment"}),
        201,
    )
    .await
}
async fn options(a: &Router, t: &str, count: i64) {
    let mut q = query();
    q["secondary_provider"] = json!(DOC);
    q["provider"] = json!(NURSE);
    let both = call(a, t, SEARCH, q, 200).await;
    assert_eq!(both["total"], count);
    let url = format!(
        "/api/scheduling/slots?date_from={0}&date_to={0}&operatory=North%20chair&provider=Hygienist%20Sam&secondary_provider=Dr.%20Parker&duration_minutes=30&step_minutes=30",
        date_at(3).as_str().unwrap()
    );
    let one = call(a, t, &url, Value::Null, 200).await;
    assert_eq!(one["total"], count);
    assert_eq!(both["slots"][0]["start"], one["slots"][0]["start"]);
}
#[tokio::test]
async fn location_coverage_requires_the_visiting_provider_at_the_treating_site_only_while_needed() {
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = open(&a, &t).await;
    options(&a, &t, 0).await;
    let v = both("09:30", "10:30");
    let e = call(&a, &t, VISIT, v.clone(), 409).await;
    assert!(e["error"].as_str().unwrap().contains("at this office"));
    chair(&a, &t, &x).await;
    window(&a, &t, EXTRA, DOC, "10:00", "11:00", "working").await;
    options(&a, &t, 2).await;
    call(&a, &t, VISIT, v.clone(), 409).await;
    let mut exam = v;
    exam["pattern_secondary"] = json!("//////XXX///");
    call(&a, &t, VISIT, exam, 201).await;
    let mut hygiene = both("10:30", "11:30");
    hygiene["provider"] = json!(DOC);
    hygiene["secondary_provider"] = json!(NURSE);
    hygiene["is_hygiene"] = json!(true);
    call(&a, &t, VISIT, hygiene.clone(), 409).await;
    hygiene["pattern_secondary"] = json!("XXXXXX//////");
    call(&a, &t, VISIT, hygiene, 201).await;
}
#[tokio::test]
async fn location_coverage_prevents_moving_a_supporting_chair_without_visits_when_the_dentist_is_needed_elsewhere()
 {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = open(&a, &t).await;
    let first = chair(&a, &t, &x).await;
    window(&a, &t, EXTRA, DOC, "08:00", "10:00", "working").await;
    let visit = call(&a, &t, VISIT, both("08:30", "09:00"), 201).await;
    let mut change = json!({"site_id":y["id"],"room":EXTRA,"effective":date_at(3),"last_id":first["id"],"reason":"New office"});
    let e = call(&a, &t, ASSIGN, change.clone(), 409).await;
    assert!(e["error"].as_str().unwrap().contains("visiting provider"));
    let after = state(&a, &t).await;
    assert_eq!(after["room_placements"].as_array().unwrap().len(), 3);
    assert_eq!(
        after["appointments"].as_array().unwrap().last().unwrap(),
        &visit
    );
    change["effective"] = date_at(4);
    call(&a, &t, ASSIGN, change, 201).await;
}
#[tokio::test]
async fn location_coverage_protects_visits_during_initial_setup_without_changing_standalone_practices()
 {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = open(&a, &t).await;
    window(&a, &t, EXTRA, DOC, "08:00", "10:00", "working").await;
    options(&a, &t, 4).await;
    call(&a, &t, VISIT, both("08:30", "09:00"), 201).await;
    call(
        &a,
        &t,
        ASSIGN,
        json!({"site_id":y["id"],"room":EXTRA,"effective":date_at(2),"reason":"First use"}),
        409,
    )
    .await;
    chair(&a, &t, &x).await;
    options(&a, &t, 3).await;
}
#[tokio::test]
async fn location_coverage_splits_night_shifts_at_dated_assignment_changes() {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = init(&a, &t).await;
    call(
        &a,
        &t,
        "/api/operatories",
        json!({"name":EXTRA,"active":true}),
        201,
    )
    .await;
    let first = chair(&a, &t, &x).await;
    call(&a,&t,ASSIGN,json!({"site_id":y["id"],"room":EXTRA,"effective":date_at(4),"last_id":first["id"],"reason":"Scheduled move"}),201).await;
    for (room, p) in [(NORTH, NURSE), (EXTRA, DOC)] {
        call(&a,&t,"/api/schedules",json!({"start":at(3,"22:30"),"end":at(4,"01:00"),"kind":"working","operatory":room,"provider":p,"reason":"Overnight","status":"active"}),201).await;
    }
    let mut v = both("23:30", "23:55");
    v["end"] = json!(at(4, "00:30"));
    call(&a, &t, VISIT, v.clone(), 409).await;
    v["pattern_secondary"] = json!("XXXXXX//////");
    call(&a, &t, VISIT, v, 201).await;
}
