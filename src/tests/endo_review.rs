use super::endo::{RECORD, exam, next, void};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const TRACK: &str = "/api/endo/followup";
pub(super) fn review(e: &Value, n: i64) -> Value {
    let mut q = next(e, n);
    q.as_object_mut().unwrap().remove("assessment");
    q["action"] = json!("review");
    q["service_date"] = date_at(-1);
    q["next_date"] = date_at(0);
    q["stage"] = json!("monitor");
    q["review"] = json!({"period":"Demo recall","symptoms":"Review response","examination":"Example findings","imaging":"Example image interpretation","restoration":"Restoration history","outcome":"healing","findings":"Recorded by clinician","priority":"priority","report_note":"Brief office update"});
    q
}
fn entry(s: &Value, action: &str, id: &str) -> Value {
    let c = &s["endo_cases"][0];
    let last = s["endo_followups"]
        .as_array()
        .and_then(|a| a.last())
        .map(|r| &r["id"]);
    json!({"patient_id":1,"case_id":c["id"],"revision":c["revision"],"event_id":c["current_event_id"],"last_id":last,"action":action,"request_id":format!("endo-track-request-{id}"),"confirm":true})
}
fn link(s: &Value, index: usize, id: &str) -> Value {
    let mut q = entry(s, "link", id);
    let v = &s["appointments"][index];
    q["appointment_id"] = v["id"].clone();
    for k in ["start", "provider", "status"] {
        q[k] = v[k].clone();
    }
    q
}
#[tokio::test]
async fn endo_review_preserves_clinician_findings_priority_corrections_and_case_disposition() {
    let (a, t, _) = demo_with_admin().await;
    let e = call(&a, &t, RECORD, exam(), 200).await;
    let mut r = review(&e, 1);
    r["assessment"] = exam()["assessment"].clone();
    call(&a, &t, RECORD, r, 422).await;
    for (field, v) in [
        ("outcome", "unsupported"),
        ("examination", ""),
        ("findings", ""),
        ("priority", "other"),
        ("symptoms", " "),
    ] {
        let mut q = review(&e, 1);
        q["review"][field] = json!(v);
        call(&a, &t, RECORD, q, 422).await;
    }
    let first = call(&a, &t, RECORD, review(&e, 1), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["endo_cases"][0]["priority"], "priority");
    assert_eq!(s["endo_cases"][0]["next_date"], date_at(0));
    let mut change = review(&e, 2);
    change["review"]["priority"] = json!("routine");
    change["review"]["outcome"] = json!("uncertain");
    change["supersedes_id"] = first["id"].clone();
    change["reason"] = json!("Wrong recorded observation");
    change["stage"] = json!("closed");
    change["next_date"] = json!("");
    let amended = call(&a, &t, RECORD, change, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["endo_cases"][0]["stage"], "closed");
    assert_eq!(s["endo_cases"][0]["priority"], "routine");
    call(&a, &t, TRACK, link(&s, 0, "closed"), 409).await;
    call(&a, &t, RECORD, void(&amended, 3), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["endo_cases"][0]["current_event_id"], e["id"]);
    assert_eq!(s["endo_cases"][0]["stage"], "planned");
    let print = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=endo_events&q=restoration%20history",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(print["total"], 2);
    assert_eq!(print["events"][0]["record"]["status"], "superseded");
}
#[tokio::test]
async fn endo_review_rechecks_clinical_visit_and_booking_before_attaching_without_changing_either()
{
    let (a, t, _) = demo_with_admin().await;
    let e = call(&a, &t, RECORD, exam(), 200).await;
    let before = state(&a, &t).await;
    let stale = link(&before, 0, "before");
    let r = call(&a, &t, RECORD, review(&e, 1), 200).await;
    let s = state(&a, &t).await;
    call(&a, &t, TRACK, stale, 409).await;
    call(&a, &t, TRACK, link(&s, 1, "other"), 422).await;
    let mut q = link(&s, 0, "current");
    q["provider"] = json!("Changed");
    call(&a, &t, TRACK, q, 409).await;
    let q = link(&s, 0, "correct");
    let mark = call(&a, &t, TRACK, q.clone(), 200).await;
    assert_eq!(mark, call(&a, &t, TRACK, q, 200).await);
    assert_eq!(mark["appointment_id"], 2);
    assert_eq!(mark["case_revision"], 2);
    assert_eq!(mark["event_id"], r["id"]);
    call(&a, &t, TRACK, link(&s, 0, "race"), 409).await;
    let s = state(&a, &t).await;
    call(&a, &t, TRACK, link(&s, 0, "twice"), 409).await;
    let mut unlink = entry(&s, "unlink", "unlink");
    call(&a, &t, TRACK, unlink.clone(), 422).await;
    unlink["reason"] = json!("Changed the follow-up appointment");
    let event = call(&a, &t, TRACK, unlink, 200).await;
    assert_eq!(event["prior_link_id"], mark["id"]);
    let s = state(&a, &t).await;
    assert_eq!(s["appointments"], before["appointments"]);
    assert_eq!(s["ledger"], before["ledger"]);
    assert_eq!(s["endo_events"][1], r);
}
#[tokio::test]
async fn endo_review_queue_delegates_a_generic_task_once_without_sharing_findings() {
    let (a, t, _) = demo_with_admin().await;
    let e = call(&a, &t, RECORD, exam(), 200).await;
    call(&a, &t, RECORD, review(&e, 1), 200).await;
    let u = demo_staff(&a, &t, "receptionist").await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    let s = state(&a, &t).await;
    let mut q = entry(&s, "task", "coordinator");
    q["due_date"] = date_at(1);
    q["assignee_id"] = s["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["role"] == "receptionist")
        .unwrap()["id"]
        .clone();
    call(&a, &u, TRACK, q.clone(), 403).await;
    call(&a, &restricted, TRACK, q.clone(), 403).await;
    let event = call(&a, &t, TRACK, q.clone(), 200).await;
    assert_eq!(event, call(&a, &t, TRACK, q.clone(), 200).await);
    q["last_id"] = event["id"].clone();
    q["request_id"] = json!("another-task-endo");
    call(&a, &t, TRACK, q, 409).await;
    let front = state(&a, &u).await;
    let task = front["tasks"].as_array().unwrap().last().unwrap();
    assert_eq!(task["id"], event["task_id"]);
    assert_eq!(task["priority"], "urgent");
    assert_eq!(task["assignee"]["role"], "receptionist");
    assert_eq!(front["endo_followups"], json!([]));
    assert!(!front.to_string().contains("Brief office update"));
    assert!(!task.to_string().contains("healing"));
    assert_eq!(front["tasks"].as_array().unwrap().len(), 2);
}
