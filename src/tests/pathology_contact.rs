use super::implants::state;
use super::ortho::{call, date_at};
use super::pathology::{UPDATE, step};
use super::pathology_results::{report, reviewed};
use super::surgery_time::at;
use super::*;
fn record(o: &Value, n: i64, r: &Value, v: &Value, op: &str) -> Value {
    let mut q = step(o, n, op, "12:15");
    q["data"] = json!({"result_id":r["id"],"review_id":v["id"],"verified":true,"channel":"phone","plan":"Outside contact documented","due_date":date_at(0)});
    q
}
fn close(o: &Value, n: i64, r: &Value, v: &Value, contact: &Value) -> Value {
    let mut q = step(o, n, "close", "12:30");
    q["data"] = json!({"result_id":r["id"],"review_id":v["id"],"contact_id":contact["id"],"followup":contact["followup"],"complete":true});
    q
}
#[tokio::test]
async fn pathology_requires_successful_contact_for_the_current_review_and_signoff_by_owner() {
    let (a, t, _) = demo_with_admin().await;
    let (o, r, v) = reviewed(&a, &t).await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    let attempted = call(&a, &doc, UPDATE, record(&o, 5, &r, &v, "attempt"), 200).await;
    call(&a, &t, UPDATE, close(&o, 6, &r, &v, &attempted), 409).await;
    let q = record(&o, 6, &r, &v, "communicate");
    let who = call(&a, &doc, UPDATE, q.clone(), 200).await;
    assert_eq!(who, call(&a, &doc, UPDATE, q, 200).await);
    assert_eq!(who["review_id"], v["id"]);
    let done = close(&o, 7, &r, &v, &who);
    call(&a, &doc, UPDATE, done.clone(), 409).await;
    let end = call(&a, &t, UPDATE, done, 200).await;
    assert_eq!(end["stage"], "closed");
    let s = state(&a, &t).await;
    for k in [
        "appointments",
        "ledger",
        "tasks",
        "procedures",
        "communications",
    ] {
        assert_eq!(s[k], before[k]);
    }
    let mut update = report(&o, 8, &s["pathology_cases"][0]);
    update["at"] = at("12:55");
    let corrected = call(&a, &t, UPDATE, update, 200).await;
    assert_eq!(corrected["previous_contact_id"], who["id"]);
    assert_eq!(corrected["previous_closure_id"], end["id"]);
    let state = state(&a, &t).await;
    let current = &state["pathology_cases"][0];
    assert_eq!(current["stage"], "reported");
    for key in [
        "review_id",
        "contact_id",
        "attempt_id",
        "closure_id",
        "followup",
    ] {
        assert!(current[key].is_null());
    }
    let mut stale = close(&o, 9, &r, &v, &who);
    stale["at"] = at("13:08");
    call(&a, &t, UPDATE, stale, 409).await;
}
#[tokio::test]
async fn pathology_contact_checks_recipient_and_detects_updated_return_referral() {
    let (a, t, _) = demo_with_admin().await;
    let (o, r, v) = reviewed(&a, &t).await;
    let guardian=call(&a,&t,"/api/people/contacts",json!({"patient_id":1,"name":"Jamie Chen","relative_id":4,"relationship":"Family","phone":"555-0114","permissions":["guardian","billing"],"starts_on":date_at(-1),"source":"Recorded","attest":true}),201).await;
    let mut q = record(&o, 5, &r, &v, "communicate");
    q["data"]["contact"] = json!({"id":guardian["id"],"revision":1,"permission":"guardian"});
    call(&a, &t, UPDATE, q.clone(), 409).await;
    q["at"] = json!(format!("{}T11:25", date_at(-1).as_str().unwrap()));
    q["data"]["contact"]["permission"] = json!("billing");
    call(&a, &t, UPDATE, q.clone(), 409).await;
    q["data"]["contact"]["permission"] = json!("guardian");
    let referral = super::consults::start(&a, &t, "outgoing").await;
    q["data"]["referral"] = json!({"id":referral["id"],"revision":1,"contact":referral["contact"]});
    let got = call(&a, &t, UPDATE, q, 200).await;
    assert_eq!(got["contact"]["name"], "Jamie Chen");
    assert!(got["contact"]["phone"].is_null());
    let mut done = close(&o, 6, &r, &v, &got);
    done["at"] = json!(format!("{}T12:40", date_at(-1).as_str().unwrap()));
    super::consults::progress(&a, &t, &referral, 1, "cancelled", 200).await;
    call(&a, &t, UPDATE, done, 409).await;
    let mut undo = step(&o, 6, "retract_contact", "13:00");
    undo["at"] = json!(format!("{}T13:00", date_at(-1).as_str().unwrap()));
    undo["data"] = json!({"contact_id":got["id"],"result_id":r["id"],"review_id":v["id"],"due_date":date_at(0)});
    let retracted = call(&a, &t, UPDATE, undo, 200).await;
    assert_eq!(retracted["supersedes_id"], got["id"]);
    assert_eq!(retracted["stage"], "reviewed");
}
#[tokio::test]
async fn pathology_reopening_preserves_the_previous_chain_and_requires_another_contact() {
    let (a, t, _) = demo_with_admin().await;
    let (o, r, v) = reviewed(&a, &t).await;
    let mut q = record(&o, 5, &r, &v, "communicate");
    q["data"]["visit"] =
        json!({"id":5,"status":"scheduled","provider":"Dr. Morgan","start":at("12:50")});
    call(&a, &t, UPDATE, q.clone(), 422).await;
    q["data"]["visit"] = Value::Null;
    let who = call(&a, &t, UPDATE, q, 200).await;
    let closed = call(&a, &t, UPDATE, close(&o, 6, &r, &v, &who), 200).await;
    let mut again = step(&o, 7, "reopen", "12:31");
    again["data"] = json!({"result_id":r["id"],"review_id":v["id"],"closure_id":closed["id"],"owner_id":o["owner"]["id"],"priority":"priority","due_date":date_at(2)});
    let reopened = call(&a, &t, UPDATE, again, 200).await;
    assert_eq!(reopened["stage"], "reviewed");
    let mut stale = close(&o, 8, &r, &v, &who);
    stale["at"] = at("13:00");
    call(&a, &t, UPDATE, stale, 409).await;
    let mut q = record(&o, 8, &r, &v, "communicate");
    q["at"] = at("13:05");
    call(&a, &t, UPDATE, q, 200).await;
}
