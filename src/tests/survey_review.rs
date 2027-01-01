use super::feedback::*;
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const REVIEW: &str = "/api/feedback/review";
const EXPORT: &str = "/api/feedback/export";
async fn response(a: &Router, t: &str, ask: bool) -> Value {
    let mut v = template("visit");
    v["questions"][3]["kind"] = json!("comment");
    let f = call(a, t, EDITION, v, 200).await;
    let visit = attended(a, t).await;
    let (user, _, _) = start(a, t, linked(&f, &visit)).await;
    let mut q = answers();
    q["followup"] = json!(ask);
    q["answers"][3] = json!("Private impression");
    call(a, &user, ACT, q, 200).await;
    state(a, t).await["visit_feedback"][0].clone()
}
fn data(r: &Value, action: &str, last: &Value) -> Value {
    let mut v = json!({"patient_id":r["patient_id"],"response_id":r["id"],"action":action,"last_id":last["id"],"request_id":format!("review-feedback-{action}-once"),"confirm":true,"note":"Private handoff"});
    if action != "close" {
        v["owner_id"] = json!(1);
        v["due_date"] = date_at(1)
    }
    if action == "reply" {
        v["subject"] = json!("Following up");
        v["body"] = json!("Thank you. We can help.");
        v["publish"] = json!(true);
        v["patient_name"] = json!("Alex Rivera")
    }
    v
}
#[tokio::test]
async fn survey_review_is_private_and_only_a_requested_separate_reply_enters_the_portal() {
    let (a, t, _) = demo_with_admin().await;
    let r = response(&a, &t, true).await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let q = data(&r, "assign", &Value::Null);
    call(&a, &desk, REVIEW, q.clone(), 403).await;
    for (k, val, expected) in [
        ("owner_id", json!(2), 422),
        ("patient_id", json!(4), 422),
        ("due_date", date_at(-1), 422),
    ] {
        let mut bad = q.clone();
        bad[k] = val;
        call(&a, &t, REVIEW, bad, expected).await;
    }
    let first = call(&a, &t, REVIEW, q, 200).await;
    call(&a, &t, REVIEW, data(&r, "note", &Value::Null), 409).await;
    let q = data(&r, "reply", &first);
    for (k, val, code) in [
        ("publish", json!(false), 409),
        ("patient_name", json!("Wrong"), 409),
        ("answers", json!([5]), 422),
    ] {
        let mut bad = q.clone();
        bad[k] = val;
        call(&a, &t, REVIEW, bad, code).await;
    }
    assert_eq!(state(&a, &t).await["communications"], json!([]));
    let mail = call(&a, &t, REVIEW, q.clone(), 200).await;
    assert_eq!(mail, call(&a, &t, REVIEW, q, 200).await);
    assert_eq!(
        state(&a, &t).await["communications"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let (_, view) = super::portal_accounts::open(
        &a,
        &t,
        json!({"patient_id":1,"form_ids":[],"show_balance":false}),
    )
    .await;
    assert!(view.to_string().contains("Thank you. We can help."));
    assert!(!view.to_string().contains("Private"));
    let safe = state(&a, &desk).await;
    assert_eq!(safe["survey_reviews"], json!([]));
    assert!(!safe.to_string().contains("Private impression"));
    let mut q = data(&r, "close", &mail);
    q["resolution"] = json!("reviewed");
    call(&a, &t, REVIEW, q.clone(), 422).await;
    q["resolution"] = json!("resolved");
    let end = call(&a, &t, REVIEW, q, 200).await;
    call(&a, &t, REVIEW, data(&r, "note", &end), 409).await;
    let open = call(&a, &t, REVIEW, data(&r, "reopen", &end), 200).await;
    assert_eq!(open["status"], "open");
    assert_eq!(state(&a, &t).await["visit_feedback"][0], r);
}
#[tokio::test]
async fn survey_review_requires_explicit_request_for_contact_and_limits_extracts_to_confirmed_fields()
 {
    let (a, t, _) = demo_with_admin().await;
    let r = response(&a, &t, false).await;
    for k in ["contact", "reply"] {
        call(&a, &t, REVIEW, data(&r, k, &Value::Null), 409).await;
    }
    let item = json!({"patient_id":1,"name":"Alex Rivera","response_id":r["id"]});
    let mut ask = json!({"edition_id":r["edition_id"],"selection":[item],"reason":"Evaluation","confirm":true,"request_id":"export-survey-numeric","comments":false,"names":false});
    let other = demo_staff(&a, &t, "read_only").await;
    call(&a, &other, EXPORT, ask.clone(), 403).await;
    let mut bad = ask.clone();
    bad["selection"][0]["name"] = json!("Other patient");
    call(&a, &t, EXPORT, bad, 409).await;
    let mut bad = ask.clone();
    bad["selection"] = json!([item, item]);
    call(&a, &t, EXPORT, bad, 409).await;
    let numeric = call(&a, &t, EXPORT, ask.clone(), 200).await;
    for s in [
        "Alex",
        "Rivera",
        "Private",
        "comment",
        "patient_id",
        "appointment_id",
    ] {
        assert!(!numeric.to_string().contains(s))
    }
    assert_eq!(numeric["rows"][0]["answers"].as_array().unwrap().len(), 3);
    ask["names"] = json!(true);
    ask["comments"] = json!(true);
    call(&a, &t, EXPORT, ask.clone(), 409).await;
    ask["request_id"] = json!("export-survey-confirmed");
    let release = call(&a, &t, EXPORT, ask, 200).await;
    assert_eq!(release["rows"][0]["name"], "Alex Rivera");
    assert_eq!(release["rows"][0]["answers"][3], "Private impression");
    let s = state(&a, &t).await;
    assert_eq!(s["survey_extracts"].as_array().unwrap().len(), 2);
    assert!(!s["survey_extracts"].to_string().contains("Private"));
}
