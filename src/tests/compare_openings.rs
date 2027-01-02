use super::home_offices::office;
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const SEARCH: &str = "/api/scheduling/compare";
const VISIT: &str = "/api/appointments";
pub(super) async fn init(a: &Router, t: &str) -> (Value, Value) {
    let x = office(a, t, "EAST").await;
    let y = office(a, t, "WEST").await;
    for (room, site) in [("North chair", &x), ("South chair", &y)] {
        call(
            a,
            t,
            "/api/operatories",
            json!({"name":room,"active":true}),
            201,
        )
        .await;
        call(
            a,
            t,
            "/api/office/rooms",
            json!({"room":room,"site_id":site["id"],"effective":date_at(1),"reason":"Test office"}),
            201,
        )
        .await;
    }
    (x, y)
}
pub(super) fn at(offset: i64, time: &str) -> String {
    format!("{}T{time}", date_at(offset).as_str().unwrap())
}
pub(super) async fn window(
    a: &Router,
    t: &str,
    room: &str,
    p: &str,
    start: &str,
    end: &str,
    kind: &str,
) -> Value {
    call(a,t,"/api/schedules",json!({"start":at(3,start),"end":at(3,end),"kind":kind,"operatory":room,"provider":p,"reason":"Practice hours","status":"active"}),201).await
}
pub(super) fn query() -> Value {
    json!({"patient_id":1,"date_from":date_at(3),"date_to":date_at(3),"days":[],"site_ids":[],"duration_minutes":30,"step_minutes":30,"offset":0})
}
fn book(slot: &Value) -> Value {
    json!({"patient_id":slot["patient_id"],"start":slot["start"],"end":slot["end"],"operatory":slot["operatory"],"provider":slot["provider"],"secondary_provider":slot["secondary_provider"],"status":"scheduled","reason":"Exam","expected_search_office":slot["expected_search_office"]})
}
#[tokio::test]
async fn compare_openings_reports_the_first_option_per_office_with_one_ordered_list_and_no_patient_names()
 {
    let (a, t, _) = demo_with_admin().await;
    let (east, west) = init(&a, &t).await;
    window(
        &a,
        &t,
        "North chair",
        "Dr. Lane",
        "09:00",
        "11:00",
        "working",
    )
    .await;
    window(
        &a,
        &t,
        "South chair",
        "Dr. Park",
        "08:00",
        "10:00",
        "working",
    )
    .await;
    window(&a, &t, "North chair", "Dr. Lane", "09:30", "10:00", "block").await;
    let mut q = query();
    let desk = demo_staff(&a, &t, "receptionist").await;
    let before = state(&a, &t).await;
    let o = call(&a, &desk, SEARCH, q.clone(), 200).await;
    assert_eq!(o["total"], 7);
    assert_eq!(o["offices"][0]["site_id"], west["id"]);
    assert_eq!(o["offices"][0]["count"], 4);
    assert_eq!(o["offices"][1]["site_id"], east["id"]);
    assert_eq!(o["offices"][1]["first"]["start"], at(3, "09:00"));
    assert_eq!(o["slots"][0]["provider"], "Dr. Park");
    assert_eq!(o["slots"][0]["office"]["name"], "Sample WEST");
    assert!(!o.to_string().contains("Alex Rivera"));
    assert_eq!(state(&a, &t).await["appointments"], before["appointments"]);
    q["site_ids"] = json!([east["id"]]);
    q["start_after"] = json!("09:30");
    q["finish_by"] = json!("10:30");
    let results = call(&a, &desk, SEARCH, q, 200).await;
    assert_eq!(results["total"], 1);
    assert_eq!(results["slots"][0]["start"], at(3, "10:00"));
    let visit = call(&a, &desk, VISIT, book(&results["slots"][0]), 201).await;
    assert!(visit.get("expected_search_office").is_none());
    assert_eq!(call(&a, &t, SEARCH, query(), 200).await["total"], 6);
    call(&a, &desk, VISIT, book(&results["slots"][0]), 409).await;
}
#[tokio::test]
async fn compare_openings_considers_active_holds_across_providers_and_rechecks_reviewed_room() {
    let (a, t, _) = demo_with_admin().await;
    let (_, y) = init(&a, &t).await;
    window(
        &a,
        &t,
        "North chair",
        "Dr. Lane",
        "09:00",
        "11:00",
        "working",
    )
    .await;
    window(
        &a,
        &t,
        "South chair",
        "Dr. Park",
        "09:00",
        "11:00",
        "working",
    )
    .await;
    call(&a,&t,"/api/appointment-queue",json!({"patient_id":1,"reason":"Private scheduling notes","duration_minutes":30,"provider":"Dr. Lane","operatory":"North chair","priority":"asap","procedure_ids":[3]}),201).await;
    let opening =
        json!({"start":at(3,"10:00"),"minutes":30,"provider":"Dr. Lane","operatory":"North chair"});
    let picks = call(&a, &t, "/api/openings/matches", opening.clone(), 200).await;
    let m = &picks["matches"][0];
    call(&a,&t,"/api/openings/hold",json!({"request_id":"hold-office-compare-test","match":m,"opening":opening,"minutes":30,"channel":"portal","note":"No attendance yet","confirm":true}),200).await;
    let available = call(&a, &t, SEARCH, query(), 200).await;
    assert_eq!(available["total"], 6);
    assert!(
        !available["slots"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["start"] == at(3, "10:00"))
    );
    let original = book(&available["slots"][0]);
    let mut changed = original.clone();
    changed["patient_id"] = json!(4);
    call(&a, &t, VISIT, changed, 409).await;
    call(&a,&t,"/api/office/rooms",json!({"room":"North chair","site_id":y["id"],"effective":date_at(1),"reason":"Review location"}),409).await;
    let mut west = book(&available["slots"][1]);
    assert_eq!(west["operatory"], "South chair");
    let update = json!({"id":y["id"],"revision":y["revision"],"name":"Renamed office","code":"WEST","active":true,"address":"Moved practice"});
    call(&a, &t, "/api/office/sites", update, 200).await;
    call(&a, &t, VISIT, west.take(), 409).await;
    call(&a, &t, VISIT, original, 201).await;
}
#[tokio::test]
async fn compare_openings_filters_providers_weekdays_and_unassigned_rooms_without_truncating_pages()
{
    let (a, t, _) = demo_with_admin().await;
    window(
        &a,
        &t,
        "North chair",
        "Dr. Lane",
        "07:00",
        "17:00",
        "working",
    )
    .await;
    let mut q = query();
    q["step_minutes"] = json!(15);
    q["site_ids"] = json!([0]);
    let u = demo_staff(&a, &t, "clinician").await;
    let pg1 = call(&a, &u, SEARCH, q.clone(), 200).await;
    assert_eq!(pg1["total"], 39);
    assert_eq!(pg1["slots"].as_array().unwrap().len(), 30);
    assert_eq!(pg1["offices"][0]["site_id"], 0);
    q["offset"] = json!(30);
    let pg2 = call(&a, &u, SEARCH, q.clone(), 200).await;
    assert_eq!(pg2["slots"].as_array().unwrap().len(), 9);
    assert_eq!(pg2["slots"][0]["start"], at(3, "14:30"));
    let mut days = q.clone();
    use chrono::Datelike;
    days["days"] = json!([(Local::now().date_naive() + chrono::Duration::days(3))
        .weekday()
        .number_from_monday()
        % 7
        + 1]);
    assert_eq!(call(&a, &u, SEARCH, days, 200).await["total"], 0);
    let mut invalid = q.clone();
    invalid["date_to"] = date_at(17);
    call(&a, &u, SEARCH, invalid, 422).await;
    invalid = q.clone();
    invalid["start_after"] = json!("17:00");
    invalid["finish_by"] = json!("17:10");
    call(&a, &u, SEARCH, invalid, 422).await;
    let billing = demo_staff(&a, &t, "billing").await;
    call(&a, &billing, SEARCH, q.clone(), 403).await;
    let reading = demo_staff(&a, &t, "read_only").await;
    let results = call(&a, &reading, SEARCH, q, 200).await;
    call(&a, &reading, VISIT, book(&results["slots"][0]), 403).await;
}
#[tokio::test]
async fn compare_openings_filters_visiting_provider_availability_blocks_and_other_chairs() {
    let (a, t, _) = demo_with_admin().await;
    window(
        &a,
        &t,
        "North chair",
        "Dr. Lane",
        "09:00",
        "12:00",
        "working",
    )
    .await;
    window(
        &a,
        &t,
        "South chair",
        "Dr. Park",
        "10:00",
        "12:00",
        "working",
    )
    .await;
    window(&a, &t, "South chair", "Dr. Park", "10:00", "10:30", "block").await;
    call(
        &a,
        &t,
        VISIT,
        json!({"patient_id":4,"provider":"Dr. Park","operatory":"South chair","reason":"Consult",
        "start":at(3,"11:00"),"end":at(3,"11:30")}),
        201,
    )
    .await;
    let mut q = query();
    q["secondary_provider"] = json!("Dr. Park");
    let report = call(&a, &t, SEARCH, q.clone(), 200).await;
    assert_eq!(report["total"], 2);
    assert_eq!(report["offices"][0]["first"]["start"], at(3, "10:30"));
    assert_eq!(report["slots"][1]["start"], at(3, "11:30"));
    let visit = call(&a, &t, VISIT, book(&report["slots"][0]), 201).await;
    assert_eq!(visit["secondary_provider"], "Dr. Park");
    q["provider"] = json!("Dr. Park");
    call(&a, &t, SEARCH, q, 422).await;
}
