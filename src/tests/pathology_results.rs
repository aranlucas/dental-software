use super::implants::state;
use super::ortho::{call, date_at};
use super::pathology::{ORDER, UPDATE, dispatch, prepare, step};
use super::sharing::add;
use super::surgery_time::at;
use super::*;
pub(super) async fn ready(a: &Router, t: &str) -> Value {
    let (_, q) = prepare(a, t).await;
    let order = call(a, t, ORDER, q, 200).await;
    dispatch(a, t, &order).await;
    let mut context = order.clone();
    context["receipt_id"] = state(a, t).await["pathology_cases"][0]["receipt_id"].clone();
    context
}
pub(super) fn report(o: &Value, n: i64, prior: &Value) -> Value {
    let mut q = step(o, n, "result", "11:30");
    q["data"] = json!({"receipt_id":o["receipt_id"],"accession":"LAB-27","result_id":prior["result_id"],"review_id":prior["review_id"],"reported_at":at("11:00"),"author":"Dr. Example","items":[{"label":"A","site":"Fictional left site","report":"Reported A"},{"label":"B","site":"Right side","report":"Reported B"}],"due_date":date_at(-1),"owner_id":o["owner"]["id"],"priority":"priority","matched":true,"amendment":if prior["result_id"].is_i64(){"Updated text from lab"}else{""}});
    q
}
pub(super) fn review(o: &Value, n: i64, report: &Value) -> Value {
    let mut q = step(o, n, "acknowledge", "11:45");
    q["data"] = json!({"result_id":report["id"],"acknowledged":true,"plan":"Arrange contact","due_date":date_at(0)});
    q
}
pub(super) async fn reviewed(a: &Router, t: &str) -> (Value, Value, Value) {
    let order = ready(a, t).await;
    let signed = call(a, t, UPDATE, report(&order, 3, &Value::Null), 200).await;
    let ack = call(a, t, UPDATE, review(&order, 4, &signed), 200).await;
    (order, signed, ack)
}
#[tokio::test]
async fn pathology_report_requires_confirmed_accession_matching_labels_and_all_sites() {
    let (a, t, _) = demo_with_admin().await;
    let o = ready(&a, &t).await;
    let data = report(&o, 3, &Value::Null);
    for (k, bad, status) in [
        ("accession", json!("OTHER"), 409),
        ("matched", json!(false), 409),
        ("receipt_id", json!(7), 409),
        ("items", json!([]), 422),
        ("reported_at", at("09:33"), 422),
        ("reported_at", at("12:00"), 422),
    ] {
        let mut q = data.clone();
        q["data"][k] = bad;
        call(&a, &t, UPDATE, q, status).await;
    }
    let mut wrong = data.clone();
    wrong["data"]["items"][0]["site"] = json!("Different");
    call(&a, &t, UPDATE, wrong, 409).await;
    let mut missing = data.clone();
    missing["data"]["items"][1]["report"] = json!("");
    call(&a, &t, UPDATE, missing, 422).await;
    let r = call(&a, &t, UPDATE, data.clone(), 200).await;
    assert_eq!(r["stage"], "reported");
    assert_eq!(r, call(&a, &t, UPDATE, data, 200).await);
    let clinician = demo_staff(&a, &t, "clinician").await;
    call(&a, &clinician, UPDATE, review(&o, 4, &r), 409).await;
    call(&a, &t, UPDATE, step(&o, 4, "cancel", "13:00"), 409).await;
    call(&a, &t, UPDATE, step(&o, 4, "undo", "13:00"), 409).await;
    let ack = call(&a, &t, UPDATE, review(&o, 4, &r), 200).await;
    assert_eq!(ack["stage"], "reviewed");
    let mut corrected = review(&o, 5, &r);
    corrected["data"]["review_id"] = ack["id"].clone();
    call(&a, &t, UPDATE, corrected.clone(), 422).await;
    corrected["data"]["amendment"] = json!("New plan");
    let latest = call(&a, &t, UPDATE, corrected, 200).await;
    assert_eq!(latest["supersedes_id"], ack["id"]);
}
#[tokio::test]
async fn pathology_report_amendment_requires_new_review_and_preserves_preceding_text() {
    let (a, t, _) = demo_with_admin().await;
    let (o, signed, ack) = reviewed(&a, &t).await;
    let s = state(&a, &t).await;
    let mut amendment = report(&o, 5, &s["pathology_cases"][0]);
    amendment["at"] = at("12:00");
    amendment["data"]["items"][0]["report"] = json!("Updated text");
    let corrected = call(&a, &t, UPDATE, amendment, 200).await;
    assert_eq!(corrected["supersedes_id"], signed["id"]);
    assert_eq!(corrected["previous_review_id"], ack["id"]);
    let s = state(&a, &t).await;
    assert!(s["pathology_cases"][0]["review_id"].is_null());
    assert_eq!(s["pathology_events"][3]["items"][0]["report"], "Reported A");
    let mut stale = review(&o, 6, &signed);
    stale["at"] = at("12:15");
    call(&a, &t, UPDATE, stale, 409).await;
    let mut q = step(&o, 6, "withdraw", "12:40");
    q["data"] = json!({"result_id":corrected["id"],"due_date":date_at(0)});
    let voided = call(&a, &t, UPDATE, q, 200).await;
    assert_eq!(voided["stage"], "received");
    assert_eq!(voided["supersedes_id"], corrected["id"]);
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=pathology_events&q=Updated%20text",
        Value::Null,
        200,
    )
    .await;
    assert!(h.to_string().contains("superseded"));
}
#[tokio::test]
async fn pathology_document_stays_in_one_chart_and_current_at_acknowledgment() {
    let (a, t, _) = demo_with_admin().await;
    let o = ready(&a, &t).await;
    let mut q = report(&o, 3, &Value::Null);
    let other = add(&a, &t, 4, true).await;
    q["data"]["document"] = json!({"document_id":other["document_id"],"revision":1});
    call(&a, &t, UPDATE, q.clone(), 422).await;
    let doc = add(&a, &t, 1, true).await;
    let id = &doc["document_id"];
    q["data"]["document"] = json!({"document_id":id,"revision":1});
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    call(&a, &limited, UPDATE, q.clone(), 403).await;
    let saved = call(&a, &t, UPDATE, q, 200).await;
    assert_eq!(saved["document"]["document_id"], *id);
    assert_eq!(
        authenticated_request(
            &a,
            &t,
            "PUT",
            &format!("/api/documents/{id}/metadata"),
            json!({"revision":1,"note":"Corrected"})
        )
        .await
        .0,
        200
    );
    call(&a, &t, UPDATE, review(&o, 4, &saved), 409).await;
    let mut amended = report(&o, 4, &state(&a, &t).await["pathology_cases"][0]);
    amended["data"]["document"] = json!({"document_id":id,"revision":2});
    let updated = call(&a, &t, UPDATE, amended, 200).await;
    call(&a, &t, UPDATE, review(&o, 5, &updated), 200).await;
}
