use super::compare_openings::{at, init, query, window};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const PREVIEW: &str = "/api/office/travel/review";
const SAVE: &str = "/api/office/travel/save";
const BOOK: &str = "/api/appointments";
const SEARCH: &str = "/api/scheduling/compare";
const EAST: &str = "North chair";
const WEST: &str = "South chair";
const DOC: &str = "Dr. Lane";
fn draft(x: &Value, y: &Value, m: i64) -> Value {
    json!({"first_id":x["id"],"second_id":y["id"],"minutes":m})
}
async fn confirm(a: &Router, t: &str, doc: &Value) -> Value {
    let preview = call(a, t, PREVIEW, doc.clone(), 200).await;
    json!({"request_id":format!("travel-{}-{}-{}-confirm",doc["first_id"],doc["second_id"],doc["minutes"]),
    "draft":doc,"reason":"Commute between clinics","confirm":true,"stamp":preview["stamp"]})
}
async fn set(a: &Router, t: &str, x: &Value, y: &Value, m: i64) -> Value {
    let body = confirm(a, t, &draft(x, y, m)).await;
    let result = call(a, t, SAVE, body.clone(), 201).await;
    assert_eq!(call(a, t, SAVE, body, 200).await, result);
    result
}
fn visit(room: &str, provider: &str, start: &str, end: &str, pid: i64) -> Value {
    json!({"start":at(3,start),"end":at(3,end),"operatory":room,"provider":provider,"patient_id":pid,"reason":"Private appointment","status":"scheduled"})
}
#[tokio::test]
async fn travel_intervals_apply_symmetrically_and_exclude_conflicts_from_single_and_multi_office_search()
 {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = init(&a, &t).await;
    set(&a, &t, &x, &y, 30).await;
    for room in [EAST, WEST] {
        window(&a, &t, room, DOC, "09:00", "12:00", "working").await;
    }
    call(&a, &t, BOOK, visit(EAST, DOC, "10:00", "10:30", 4), 201).await;
    let other = visit(WEST, DOC, "10:55", "11:20", 1);
    let e = call(&a, &t, BOOK, other, 409).await;
    assert!(e["error"].as_str().unwrap().contains("30 minutes"));
    call(&a, &t, BOOK, visit(WEST, DOC, "09:05", "09:35", 7), 409).await;
    let path = format!(
        "/api/scheduling/slots?date_from={}&date_to={}&provider=Dr.%20Lane&operatory=South%20chair&duration_minutes=30&step_minutes=30&patient_id=1",
        date_at(3).as_str().unwrap(),
        date_at(3).as_str().unwrap()
    );
    let single = call(&a, &t, &path, Value::Null, 200).await;
    assert_eq!(single["total"], 3);
    let mut q = query();
    q["site_ids"] = json!([y["id"]]);
    let comparison = call(&a, &t, SEARCH, q, 200).await;
    assert_eq!(comparison["total"], 3);
    for (i, m) in ["09:00", "11:00", "11:30"].iter().enumerate() {
        assert_eq!(single["slots"][i]["start"], at(3, m));
        assert_eq!(comparison["slots"][i]["start"], at(3, m));
    }
    call(&a, &t, BOOK, visit(WEST, DOC, "11:00", "11:30", 1), 201).await;
    call(&a, &t, BOOK, visit(WEST, DOC, "09:00", "09:30", 7), 201).await;
    let original = state(&a, &t).await;
    let proposed = draft(&y, &x, 35);
    let preview = call(&a, &t, PREVIEW, proposed.clone(), 200).await;
    assert_eq!(preview["conflicts"]["total"], 2);
    assert!(!preview.to_string().contains("Alex Rivera"));
    assert!(!preview.to_string().contains("Private appointment"));
    assert!(!preview.to_string().contains("patient_id"));
    call(&a, &t, SAVE, confirm(&a, &t, &proposed).await, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(
        after["office_travel_rules"],
        original["office_travel_rules"]
    );
    assert_eq!(after["appointments"], original["appointments"]);
}
#[tokio::test]
async fn travel_treating_and_visiting_segments_leave_a_gap_for_travel_and_respect_prior_settings() {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = init(&a, &t).await;
    let first = set(&a, &t, &x, &y, 15).await;
    let mut exam = visit(EAST, "Dr. Park", "09:00", "10:00", 1);
    exam["secondary_provider"] = json!(DOC);
    exam["pattern_secondary"] = json!("XXX/////////");
    call(&a, &t, BOOK, exam, 201).await;
    call(&a, &t, BOOK, visit(WEST, DOC, "09:25", "09:55", 4), 409).await;
    call(&a, &t, BOOK, visit(WEST, DOC, "09:30", "09:55", 4), 201).await;
    let mut hygiene = visit(EAST, DOC, "11:00", "12:00", 4);
    hygiene["secondary_provider"] = json!("Hygienist");
    hygiene["is_hygiene"] = json!(true);
    hygiene["pattern_secondary"] = json!("/////////XXX");
    call(&a, &t, BOOK, hygiene, 201).await;
    call(&a, &t, BOOK, visit(WEST, DOC, "11:00", "11:35", 7), 409).await;
    call(&a, &t, BOOK, visit(WEST, DOC, "11:00", "11:30", 7), 201).await;
    let disabled = set(&a, &t, &y, &x, 0).await;
    assert_eq!(disabled["last_id"], first["id"]);
    call(&a, &t, BOOK, visit(WEST, DOC, "12:00", "12:30", 10), 201).await;
}
#[tokio::test]
async fn travel_rules_recheck_review_state_active_holds_and_staff_roles() {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = init(&a, &t).await;
    let doc = draft(&x, &y, 20);
    let edit = confirm(&a, &t, &doc).await;
    for role in ["billing", "clinician", "read_only", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, PREVIEW, doc.clone(), 403).await;
        call(&a, &u, SAVE, edit.clone(), 403).await;
    }
    call(&a, &t, PREVIEW, draft(&x, &x, 20), 422).await;
    call(&a, &t, PREVIEW, draft(&x, &y, 18), 422).await;
    set(&a, &t, &y, &x, 25).await;
    call(&a, &t, SAVE, edit, 409).await;
    call(&a,&t,"/api/appointment-queue",json!({"patient_id":1,"reason":"Interview","duration_minutes":30,"provider":DOC,"operatory":EAST,"priority":"asap","procedure_ids":[3]}),201).await;
    let slot = json!({"start":at(3,"10:00"),"provider":DOC,"operatory":EAST,"minutes":30});
    let choices = call(&a, &t, "/api/openings/matches", slot.clone(), 200).await;
    let hold=call(&a,&t,"/api/openings/hold",json!({"opening":slot,"match":choices["matches"][0],"minutes":30,"channel":"portal","confirm":true,"note":"Check","request_id":"hold-for-staff-travel"}),200).await;
    call(&a, &t, BOOK, visit(WEST, DOC, "10:50", "11:30", 4), 409).await;
    call(&a, &t, BOOK, visit(WEST, DOC, "10:55", "11:30", 4), 201).await;
    let tighter = call(&a, &t, PREVIEW, draft(&x, &y, 30), 200).await;
    assert_eq!(tighter["conflicts"]["matches"][0]["first"]["held"], true);
    assert_eq!(
        tighter["conflicts"]["matches"][0]["first"]["id"],
        Value::Null
    );
    assert_ne!(hold["id"], Value::Null);
}
#[tokio::test]
async fn travel_near_midnight_applies_to_both_dates_and_room_assignment_checks_existing_visits() {
    let (a, t, _) = demo_with_admin().await;
    let (x, y) = init(&a, &t).await;
    set(&a, &t, &x, &y, 30).await;
    call(&a, &t, BOOK, visit(EAST, DOC, "23:15", "23:55", 1), 201).await;
    let next = |start: &str| json!({"patient_id":4,"provider":DOC,"operatory":WEST,"start":at(4,start),"end":at(4,"01:00"),"reason":"Shift"});
    call(&a, &t, BOOK, next("00:20"), 409).await;
    call(&a, &t, BOOK, next("00:25"), 201).await;
    call(
        &a,
        &t,
        "/api/operatories",
        json!({"name":"Unassigned"}),
        201,
    )
    .await;
    call(
        &a,
        &t,
        BOOK,
        visit("Unassigned", DOC, "22:30", "23:15", 7),
        201,
    )
    .await;
    let change =
        json!({"room":"Unassigned","site_id":y["id"],"effective":date_at(2),"reason":"Move"});
    call(&a, &t, "/api/office/rooms", change, 409).await;
    assert_eq!(
        state(&a, &t).await["room_placements"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
