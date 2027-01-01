use super::benefits::plan;
use super::implants::state;
use super::limits::{HISTORY, SET, outside, publish, sample};
use super::ortho::{call, date_at};
use super::projections::item;
use super::*;
const LIVE: &str = "/api/benefits/visit";
const LIST: &str = "/api/benefits/schedule";
const ACTION: &str = "/api/benefits/action";
async fn policy(a: &Router, t: &str) -> Value {
    let (p, e) = plan(a, t).await;
    let mut r = sample();
    r["frequency"] = json!({"tooth":false,"period":"rolling","quantity":1,"months":6});
    call(a, t, SET, publish(&p, json!([r])), 200).await;
    e
}
fn at(n: i64, time: &str) -> String {
    format!("{}T{time}", date_at(n).as_str().unwrap())
}
fn range() -> Value {
    json!({"from":date_at(0),"through":date_at(6)})
}
fn early(pid: i64) -> Value {
    json!({"patient_id":pid,"start":at(1,"10:00"),"procedure_ids":[3]})
}
fn action(row: &Value, name: &str) -> Value {
    json!({"appointment_id":row["appointment_id"],"patient_id":row["patient_id"],"digest":row["digest"],
 "previous_id":row["history"][0]["id"],"confirm":true,"request_id":format!("visit-benefits-{}-{}",row["appointment_id"],name),"status":name})
}
async fn visit(a: &Router, t: &str, id: &Value, n: i64) -> Value {
    call(a,t,"/api/appointments",json!({"patient_id":1,"procedure_ids":[id],"start":at(n,"10:00"),"end":at(n,"10:45"),
 "provider":"Dr. Morgan","operatory":"Room 1","time_locked":true,"reason":"Private booking reference"}),201).await
}
#[tokio::test]
async fn coverage_visits_warn_clinicians_and_front_desk_without_disclosing_rule_details_or_money() {
    let (a, t, _) = demo_with_admin().await;
    let e = policy(&a, &t).await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let viewer = demo_staff(&a, &t, "read_only").await;
    let report = call(&a, &doc, LIVE, early(1), 200).await;
    assert_eq!(report["status"], "checked");
    call(&a, &doc, LIVE, early(4), 422).await;
    call(&a, &desk, LIVE, early(1), 403).await;
    call(
        &a,
        &t,
        HISTORY,
        outside(&e, date_at(0).as_str().unwrap()),
        200,
    )
    .await;
    let flagged = call(&a, &doc, LIVE, early(1), 200).await;
    assert_eq!(flagged["messages"], json!(["frequency"]));
    let ap = visit(&a, &t, &json!(3), 1).await;
    let data = call(&a, &desk, LIST, range(), 200).await;
    let row = &data["rows"][0];
    assert_eq!(row["assessment"]["status"], "flagged");
    assert_eq!(row["appointment_id"], ap["id"]);
    assert_eq!(row["status"], "open");
    for needle in [
        "Mock",
        "Private",
        "DEMO",
        "procedure",
        "cents",
        "Outside terms",
        "subscriber",
        "Covered exams",
        "enrollment",
    ] {
        assert!(!data.to_string().contains(needle), "{needle}");
        assert!(!flagged.to_string().contains(needle));
    }
    let req = action(row, "discuss");
    call(&a, &viewer, ACTION, req.clone(), 403).await;
    let old = call(&a, &desk, ACTION, req.clone(), 200).await;
    assert_eq!(old, call(&a, &desk, ACTION, req, 200).await);
    call(&a, &t, ACTION, action(row, "verified"), 409).await;
    let reviewed = call(&a, &viewer, LIST, range(), 200).await;
    assert_eq!(reviewed["rows"][0]["status"], "discuss");
    let resolved = action(&reviewed["rows"][0], "verified");
    call(&a, &doc, ACTION, resolved, 200).await;
    assert_eq!(
        call(&a, &desk, LIST, range(), 200).await["rows"][0]["history"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn coverage_visits_earlier_planned_services_tentatively_consume_one_use_and_rescheduling_rechecks_history()
 {
    let (a, t, _) = demo_with_admin().await;
    let e = policy(&a, &t).await;
    let second = item(&a, &t, "MOCK", 12500).await;
    let first = visit(&a, &t, &json!(3), 1).await;
    let later = visit(&a, &t, &second["id"], 2).await;
    let report = call(&a, &t, LIST, range(), 200).await;
    assert_eq!(report["rows"][0]["assessment"]["status"], "checked");
    let row = &report["rows"][1];
    assert_eq!(
        row["assessment"]["messages"],
        json!(["frequency", "scheduled"])
    );
    call(&a, &t, ACTION, action(row, "verified"), 200).await;
    let plan = json!({"expected_appointment":later,"start":at(3,"13:00"),"end":at(3,"13:45"),"provider":"Dr. Morgan","operatory":"Room 1"});
    let base = format!("/api/calendar/{}", later["id"]);
    let checked = call(&a, &t, &format!("{base}/preview"), plan.clone(), 200).await;
    assert_eq!(checked["coverage"]["flagged"], 1);
    assert!(!checked["coverage"].to_string().contains("MOCK"));
    call(
        &a,
        &t,
        HISTORY,
        outside(&e, date_at(0).as_str().unwrap()),
        200,
    )
    .await;
    call(
        &a,
        &t,
        &format!("{base}/move"),
        json!({"plan":plan,"expected":checked,"confirm":true}),
        409,
    )
    .await;
    let fresh = call(&a, &t, LIST, range(), 200).await;
    assert_eq!(fresh["rows"][1]["status"], "open");
    assert_eq!(fresh["rows"][1]["history"][0]["current"], false);
    let changed = call(&a, &t, &format!("{base}/preview"), plan.clone(), 200).await;
    let booked = call(
        &a,
        &t,
        &format!("{base}/move"),
        json!({"plan":plan,"expected":changed,"confirm":true}),
        200,
    )
    .await;
    assert_eq!(booked["start"], at(3, "13:00"));
    assert_eq!(booked["procedure_ids"][0], second["id"]);
    let mut wrong = early(1);
    wrong["appointment_id"] = first["id"].clone();
    wrong["procedure_ids"] = json!([3, 3]);
    call(&a, &t, LIVE, wrong, 422).await;
}
#[tokio::test]
async fn coverage_visits_block_replay_after_cancellation_and_respect_restricted_roles() {
    let (a, t, _) = demo_with_admin().await;
    let e = policy(&a, &t).await;
    call(
        &a,
        &t,
        HISTORY,
        outside(&e, date_at(0).as_str().unwrap()),
        200,
    )
    .await;
    let ap = visit(&a, &t, &json!(3), 1).await;
    let billing = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    let report = call(&a, &billing, LIST, range(), 200).await;
    let req = action(&report["rows"][0], "informed");
    call(&a, &billing, ACTION, req.clone(), 403).await;
    call(
        &a,
        &t,
        LIST,
        json!({"from":date_at(0),"through":date_at(31)}),
        422,
    )
    .await;
    let (status, v) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/appointments/{}", ap["id"]),
        json!({"expected_appointment":ap,"status":"cancelled","cancellation_reason":"Reschedule"}),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    call(&a, &t, ACTION, req, 409).await;
    assert_eq!(call(&a, &t, LIST, range(), 200).await["rows"], json!([]));
}
