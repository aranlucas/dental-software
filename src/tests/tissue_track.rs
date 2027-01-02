use super::implants::state;
use super::ortho::{call, date_at};
use super::tissue::{SIGN, correct, exam};
use super::*;
pub(super) const API: &str = "/api/tissue/follow";
async fn prepare(a: &Router, t: &str) -> (Value, Value) {
    let e = call(a, t, SIGN, exam(), 200).await;
    let s = state(a, t).await;
    let staff = s["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["role"] == "admin")
        .unwrap();
    let q = json!({"action":"start","patient_id":1,"identity":e["identity"],"exam_id":e["id"],"number":1,"note":"Review this region","owner_id":staff["id"],"priority":"priority","next_date":date_at(0),"links":{},"request_id":"tissue-track-recording-start","confirm":true});
    (e, q)
}
fn next(q: &Value, old: &Value, op: &str) -> Value {
    let mut x = q.clone();
    x["action"] = json!(op);
    x["thread_id"] = old["thread_id"]
        .as_i64()
        .map_or_else(|| old["id"].clone(), |id| json!(id));
    x["previous_id"] = old["id"].clone();
    x["request_id"] = json!(format!("tissue-tracking-{op}-{}", old["id"]));
    if matches!(op, "close" | "void") {
        for k in ["owner_id", "next_date", "priority"] {
            x.as_object_mut().unwrap().remove(k);
        }
        x["complete"] = json!(true);
        x["links"] = old["links"].clone();
    }
    x
}
#[tokio::test]
async fn tissue_track_distinguishes_explicit_review_from_omission_and_compares_same_area_only() {
    let (a, t, _) = demo_with_admin().await;
    let (_, q) = prepare(&a, &t).await;
    let start = call(&a, &t, API, q.clone(), 200).await;
    assert_eq!(start, call(&a, &t, API, q.clone(), 200).await);
    let mut again = q.clone();
    again["request_id"] = json!("open-second-matching-course");
    call(&a, &t, API, again, 409).await;
    let mut later = exam();
    later["service_date"] = date_at(-1);
    later["request_id"] = json!("tissue-later-exam-for-review");
    later["findings"] = json!([]);
    let e = call(&a, &t, SIGN, later.clone(), 200).await;
    let mut review = next(&q, &start, "review");
    review["exam_id"] = e["id"].clone();
    review["number"] = json!(0);
    call(&a, &t, API, review.clone(), 409).await;
    let mut fix = correct(&later, &e);
    fix["reviewed"] = json!(["right_buccal"]);
    let change = call(&a, &t, SIGN, fix, 200).await;
    review["exam_id"] = change["id"].clone();
    let current = call(&a, &t, API, review.clone(), 200).await;
    assert_eq!(current["source"]["name"], "Examined without a finding");
    assert_eq!(current["source"]["region"], "right_buccal");
    let close = next(&review, &current, "close");
    call(&a, &t, API, next(&q, &start, "close"), 409).await;
    let u = demo_staff(&a, &t, "clinician").await;
    call(&a, &u, API, close.clone(), 409).await;
    call(&a, &u, API, next(&review, &current, "void"), 409).await;
    let end = call(&a, &t, API, close, 200).await;
    assert_eq!(end["status"], "closed");
    call(&a, &t, API, next(&review, &end, "reopen"), 200).await;
    let history = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=tissue_followups",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(history["total"], 4);
    assert!(!history.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn tissue_track_prevents_signoff_after_corrections_or_referral_changes() {
    let (a, t, _) = demo_with_admin().await;
    let (e, mut q) = prepare(&a, &t).await;
    let referral = super::consults::start(&a, &t, "outgoing").await;
    q["links"]["referral"] =
        json!({"id":referral["id"],"revision":1,"contact":referral["contact"],"status":"open"});
    let r = call(&a, &t, API, q.clone(), 200).await;
    let end = next(&q, &r, "close");
    call(&a, &t, API, end.clone(), 409).await;
    super::consults::progress(&a, &t, &referral, 1, "closed", 200).await;
    call(&a, &t, API, end, 409).await;
    let mut x = next(&q, &r, "plan");
    x["links"]["referral"]["revision"] = json!(2);
    x["links"]["referral"]["status"] = json!("closed");
    let plan = call(&a, &t, API, x.clone(), 200).await;
    let mut fix = correct(&exam(), &e);
    fix["findings"][0]["length"] = json!("5.1");
    let revision = call(&a, &t, SIGN, fix, 200).await;
    call(&a, &t, API, next(&x, &plan, "close"), 409).await;
    let mut review = next(&x, &plan, "review");
    review["exam_id"] = revision["id"].clone();
    review["number"] = json!(2);
    call(&a, &t, API, review.clone(), 409).await;
    review["number"] = json!(1);
    let changed = call(&a, &t, API, review.clone(), 200).await;
    assert_eq!(changed["source"]["measurements"]["length"], "5.1");
    call(&a, &t, API, next(&review, &changed, "close"), 200).await;
}
#[tokio::test]
async fn tissue_track_checks_current_specimen_and_visit_and_keeps_notes_off_the_shared_task_list() {
    let (a, t, _) = demo_with_admin().await;
    let (_, mut q) = prepare(&a, &t).await;
    let (_, order) = super::pathology::prepare(&a, &t).await;
    let entry = call(&a, &t, super::pathology::ORDER, order, 200).await;
    let before = state(&a, &t).await;
    q["links"]["specimen"] = json!({"id":entry["case_id"],"order_id":entry["id"],"revision":1,"reference":"ORAL-22","label":"A","site":"Wrong site","stage":"registered"});
    call(&a, &t, API, q.clone(), 409).await;
    q["links"]["specimen"]["site"] = json!("Fictional left site");
    q["links"]["visit"] = json!({"id":5,"provider":"Dr. Morgan","start":before["appointments"][1]["start"],"status":"scheduled"});
    call(&a, &t, API, q.clone(), 422).await;
    q["links"]["visit"] = Value::Null;
    let u = demo_staff(&a, &t, "receptionist").await;
    call(&a, &u, API, q.clone(), 403).await;
    let start = call(&a, &t, API, q.clone(), 200).await;
    call(&a, &t, API, next(&q, &start, "close"), 409).await;
    super::pathology::dispatch(&a, &t, &entry).await;
    call(&a, &t, API, next(&q, &start, "plan"), 409).await;
    call(&a, &t, API, next(&q, &start, "void"), 200).await;
    let reception = state(&a, &u).await;
    assert_eq!(reception["tissue_followups"], json!([]));
    assert_eq!(reception["tasks"], before["tasks"]);
}
#[tokio::test]
async fn tissue_track_requires_the_current_photo_and_respects_clinical_write_limits() {
    let (a, t, _) = demo_with_admin().await;
    let (e, mut q) = prepare(&a, &t).await;
    let picture = super::sharing::add(&a, &t, 1, false).await;
    let id = picture["document_id"].as_i64().unwrap();
    let mut fix = correct(&exam(), &e);
    fix["photos"] = json!([{"document_id":id,"revision":1}]);
    fix["findings"][0]["photo_id"] = json!(id);
    let latest = call(&a, &t, SIGN, fix.clone(), 200).await;
    q["exam_id"] = latest["id"].clone();
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &limited, API, q.clone(), 403).await;
    let r = call(&a, &t, API, q.clone(), 200).await;
    let closed = call(&a, &t, API, next(&q, &r, "close"), 200).await;
    let (status, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/documents/{id}/metadata"),
        json!({"revision":1,"note":"Current file"}),
    )
    .await;
    assert_eq!(status, 200);
    let mut reopen = next(&q, &closed, "reopen");
    call(&a, &t, API, reopen.clone(), 409).await;
    fix["photos"][0]["revision"] = json!(2);
    let replacement = call(&a, &t, SIGN, correct(&fix, &latest), 200).await;
    reopen["exam_id"] = replacement["id"].clone();
    let changed = call(&a, &t, API, reopen, 200).await;
    assert_eq!(changed["source"]["photo_id"], id);
    assert_eq!(changed["source"]["root_id"], e["id"]);
}
