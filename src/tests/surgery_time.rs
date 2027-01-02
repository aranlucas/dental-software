use super::implants::state;
use super::ortho::{call, date_at};
use super::surgery::{EVALUATE, cancellation, proposal};
use super::*;
pub(super) const SIGN: &str = "/api/surgery/time";
pub(super) const EDIT: &str = "/api/appointments/2/edit";
pub(super) fn at(time: &str) -> Value {
    json!(format!("{}T{time}", date_at(-2).as_str().unwrap()))
}
pub(super) async fn before(a: &Router, t: &str, arrived: bool) -> Value {
    let visit = state(a, t).await["appointments"][0].clone();
    call(
        a,
        t,
        EDIT,
        json!({"expected_appointment":visit,"start":at("09:00"),"end":at("10:00")}),
        200,
    )
    .await;
    if arrived {
        attend(a, t).await;
    }
    let mut assessment = proposal(a, t).await;
    assessment["service_date"] = date_at(-2);
    assessment
}
pub(super) async fn attend(a: &Router, t: &str) {
    let visit = state(a, t).await["appointments"][0].clone();
    call(
        a,
        t,
        EDIT,
        json!({"expected_appointment":visit,"status":"completed"}),
        200,
    )
    .await;
}
pub(super) async fn evaluated(a: &Router, t: &str) -> Value {
    let q = before(a, t, true).await;
    call(a, t, EVALUATE, q, 200).await
}
pub(super) fn request(e: &Value, n: i64, action: &str, time: &str) -> Value {
    let mut v = json!({"case_id":e["case_id"],"patient_id":1,"evaluation_id":e["id"],"identity":e["identity"],"action":action,"at":at(time),"revision":n,"request_id":format!("surgical-timeline-{action}-{n}-{}",time.replace(':',"-")),"confirm":true,"notes":"Fictional timeline note"});
    if action == "timeout" {
        v["team"] = json!({"surgeon":"Dr. Morgan","assistants":"Assistant","witness":"Team AB","reviewed":true});
    }
    if action == "pause" {
        v["until"] = at("09:28");
    }
    v
}
pub(super) async fn add(a: &Router, t: &str, e: &Value, n: i64, action: &str, time: &str) -> Value {
    call(a, t, SIGN, request(e, n, action, time), 200).await
}
pub(super) fn retract(e: &Value, n: i64, row: &Value) -> Value {
    json!({"case_id":e["case_id"],"patient_id":1,"evaluation_id":e["id"],"identity":e["identity"],"action":"retract","revision":n,"supersedes_id":row["id"],"reason":"Wrong time","request_id":format!("surgical-retract-{n}-{}",row["id"]),"confirm":true})
}
pub(super) async fn begin(a: &Router, t: &str) -> Value {
    let e = evaluated(a, t).await;
    add(a, t, &e, 1, "timeout", "09:00").await;
    e
}
#[tokio::test]
async fn surgery_timing_carries_the_chart_review_and_separate_intervals_without_charges() {
    let (a, t, _) = demo_with_admin().await;
    let e = evaluated(&a, &t).await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    let first = add(&a, &doc, &e, 1, "timeout", "09:00").await;
    let start = add(&a, &doc, &e, 2, "anesthesia_start", "09:01").await;
    add(&a, &doc, &e, 3, "surgery_start", "09:10").await;
    let pause = add(&a, &doc, &e, 4, "pause", "09:20").await;
    call(&a, &doc, SIGN, request(&e, 5, "pause", "09:25"), 409).await;
    call(&a, &doc, SIGN, request(&e, 5, "surgery_end", "09:09"), 409).await;
    call(&a, &doc, SIGN, request(&e, 5, "recovery", "09:50"), 409).await;
    add(&a, &doc, &e, 5, "surgery_end", "09:40").await;
    add(&a, &doc, &e, 6, "anesthesia_end", "09:44").await;
    add(&a, &doc, &e, 7, "recovery", "09:46").await;
    add(&a, &doc, &e, 8, "note", "09:17").await;
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_cases"][0]["stage"], "recovery");
    let times = &s["surgery_cases"][0]["timing"];
    assert_eq!(times["surgery_minutes"], 30);
    assert_eq!(times["anesthesia_minutes"], 43);
    assert_eq!(times["break_count"], 1);
    assert_eq!(times["break_minutes"], 8);
    assert_eq!(times["source_id"], first["id"]);
    assert_eq!(times["team"], first["team"]);
    assert_eq!(s["ledger"], before["ledger"]);
    assert_eq!(s["procedures"], before["procedures"]);
    assert_eq!(s["appointments"], before["appointments"]);
    call(&a, &t, SIGN, retract(&e, 9, &start), 409).await;
    call(&a, &t, SIGN, retract(&e, 9, &first), 409).await;
    let mut change = request(&e, 9, "pause", "09:23");
    change["reason"] = json!("Review log");
    change["supersedes_id"] = pause["id"].clone();
    let latest = call(&a, &t, SIGN, change.clone(), 200).await;
    assert_eq!(call(&a, &t, SIGN, change, 200).await, latest);
    assert_eq!(
        state(&a, &t).await["surgery_cases"][0]["timing"]["break_minutes"],
        5
    );
    call(&a, &t, SIGN, retract(&e, 10, &pause), 409).await;
    call(&a, &t, SIGN, retract(&e, 10, &latest), 200).await;
    let updated = state(&a, &t).await;
    assert_eq!(updated["surgery_cases"][0]["timing"]["break_count"], 0);
    assert_eq!(updated["surgery_events"][4], pause);
    assert_eq!(updated["surgery_cases"][0]["revision"], 11);
}
#[tokio::test]
async fn surgery_timing_requires_attendance_and_current_health_identity_and_evaluation() {
    let (a, t, _) = demo_with_admin().await;
    let q = before(&a, &t, false).await;
    let e = call(&a, &t, EVALUATE, q, 200).await;
    let v = request(&e, 1, "timeout", "08:57");
    call(&a, &t, SIGN, v.clone(), 409).await;
    attend(&a, &t).await;
    let mut changed = v.clone();
    changed["team"]["reviewed"] = json!(false);
    call(&a, &t, SIGN, changed, 422).await;
    let mut mismatch = v.clone();
    mismatch["identity"]["dob"] = json!("1995-05-01");
    call(&a, &t, SIGN, mismatch, 409).await;
    for role in ["read_only", "billing", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, SIGN, v.clone(), 403).await;
    }
    super::summaries::allergy(&a, &t).await;
    call(&a, &t, SIGN, v, 409).await;
    assert_eq!(state(&a, &t).await["surgery_events"], json!([e]));
}
#[tokio::test]
async fn surgery_timing_guards_the_visit_but_allows_recovery_from_an_erroneous_start() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let e = super::surgery::start(&a, &t).await;
    call(
        &a,
        &t,
        "/api/appointments/2/attendance",
        json!({"action":"arrive","revision":0}),
        200,
    )
    .await;
    let mut v = request(&e, 1, "timeout", "00:00");
    v["at"] = json!(format!("{}T00:00", date_at(0).as_str().unwrap()));
    let first = call(&a, &doc, SIGN, v, 200).await;
    let visit = state(&a, &t).await["appointments"][0].clone();
    let move_visit = json!({"expected_appointment":visit,"start":visit["start"],"end":visit["end"],"operatory":"Room 3"});
    call(&a, &t, EDIT, move_visit.clone(), 409).await;
    call(&a, &doc, EVALUATE, cancellation(&e, 2), 409).await;
    call(&a, &doc, SIGN, retract(&e, 2, &first), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_cases"][0]["stage"], "evaluation");
    assert!(s["surgery_cases"][0]["timing"].is_null());
    call(&a, &t, EDIT, move_visit, 200).await;
}
#[tokio::test]
async fn surgery_timing_orders_entries_on_both_sides_of_midnight_and_rejects_wrong_ranges() {
    let (a, t, _) = demo_with_admin().await;
    let e = evaluated(&a, &t).await;
    call(&a, &t, SIGN, request(&e, 1, "surgery_start", "22:00"), 409).await;
    add(&a, &t, &e, 1, "timeout", "23:00").await;
    call(&a, &t, SIGN, request(&e, 2, "timeout", "23:05"), 409).await;
    call(&a, &t, SIGN, request(&e, 2, "surgery_start", "22:00"), 409).await;
    add(&a, &t, &e, 2, "surgery_start", "23:12").await;
    let mut post = request(&e, 3, "surgery_end", "00:15");
    let next = date_at(-1);
    post["at"] = json!(format!("{}T00:15", next.as_str().unwrap()));
    call(&a, &t, SIGN, post, 200).await;
    let mut late = request(&e, 4, "note", "23:58");
    late["at"] = json!(format!("{}T23:58", next.as_str().unwrap()));
    call(&a, &t, SIGN, late.clone(), 409).await;
    late["at"] = json!(format!("{}T00:01", date_at(2).as_str().unwrap()));
    call(&a, &t, SIGN, late, 422).await;
    assert_eq!(
        state(&a, &t).await["surgery_cases"][0]["timing"]["surgery_minutes"],
        63
    );
}
#[tokio::test]
async fn surgery_timing_holds_and_changed_clinical_permissions_block_start_without_new_entries() {
    let (a, t, _) = demo_with_admin().await;
    let mut q = before(&a, &t, true).await;
    q["stage"] = json!("hold");
    let e = call(&a, &t, EVALUATE, q, 200).await;
    let v = request(&e, 1, "timeout", "09:00");
    call(&a, &t, SIGN, v.clone(), 409).await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &restricted, SIGN, v, 403).await;
    assert_eq!(state(&a, &t).await["surgery_events"], json!([e]));
}
#[tokio::test]
async fn surgery_timing_respects_the_original_case_and_allows_no_backdated_record_before_review() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    let note = add(&a, &t, &e, 2, "note", "09:01").await;
    let mut wrong = request(&e, 3, "surgery_start", "09:02");
    wrong["supersedes_id"] = note["id"].clone();
    wrong["reason"] = json!("Cannot relabel");
    call(&a, &t, SIGN, wrong, 422).await;
    let mut edited = request(&e, 3, "note", "08:59");
    edited["supersedes_id"] = note["id"].clone();
    edited["reason"] = json!("Outside visit");
    call(&a, &t, SIGN, edited.clone(), 409).await;
    edited["at"] = at("09:30");
    let changed = call(&a, &t, SIGN, edited, 200).await;
    let log = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=surgery_events&q=fictional%20timeline%20note",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(log["total"], 3, "{log}");
    assert!(
        log["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["record"]["status"] == "superseded"
                && entry["record"]["replacement_id"] == changed["id"])
    );
    let other = call(
        &a,
        &t,
        "/api/patients/4/clinical-history?kind=surgery_events",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(other["total"], 0);
    let desk = demo_staff(&a, &t, "receptionist").await;
    assert_eq!(
        state(&a, &desk).await["surgery_events"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        0
    );
}
