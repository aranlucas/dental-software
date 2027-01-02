use super::implants::state;
use super::ortho::{call, date_at};
use super::surgery_time::{SIGN, at, begin, request, retract};
use super::surgical_agents::{SAVE, end, gas};
use super::surgical_reviews::{REVIEW, recovery, review};
use super::*;
pub(super) const SIGN_OFF: &str = "/api/surgery/disposition";
const QUESTIONS: &str = "/api/surgery/questions";
pub(super) fn decision(e: &Value, n: i64, r: &Value) -> Value {
    let mut q = request(e, n, "disposition", "10:30");
    q.as_object_mut().unwrap().remove("notes");
    q.as_object_mut().unwrap().extend(json!({"outcome":"discharged","review_id":r["id"],"clinician":"Dr. Sample","condition":"Fictional condition","decision":"Fictional assessment","destination":"Home","escort":"Family","instructions":"Reviewed with patient","follow_up":"Return to office","follow_up_date":date_at(3)}).as_object().unwrap().clone());
    q
}
pub(super) async fn reviewed(a: &Router, t: &str) -> (Value, Value) {
    let (e, _) = recovery(a, t).await;
    let r = call(a, t, REVIEW, review(&e, 3, "10:10"), 200).await;
    (e, r)
}
#[tokio::test]
async fn surgical_departure_accepts_one_current_decision_at_the_end_and_guards_its_review() {
    let (a, t, _) = demo_with_admin().await;
    let (e, r) = reviewed(&a, &t).await;
    let before = state(&a, &t).await;
    let d = demo_staff(&a, &t, "clinician").await;
    let mut q = decision(&e, 4, &r);
    q["at"] = at("10:09");
    call(&a, &d, SIGN_OFF, q, 409).await;
    let first = decision(&e, 4, &r);
    let signed = call(&a, &d, SIGN_OFF, first.clone(), 200).await;
    assert_eq!(signed, call(&a, &d, SIGN_OFF, first, 200).await);
    let s = state(&a, &t).await;
    assert_eq!(
        s["surgery_cases"][0]["timing"]["departure"]["at"],
        at("10:30")
    );
    for k in [
        "ledger",
        "appointments",
        "departures",
        "procedures",
        "aftercare_letters",
    ] {
        assert_eq!(s[k], before[k]);
    }
    call(&a, &t, SIGN_OFF, decision(&e, 5, &r), 409).await;
    call(&a, &t, SIGN, request(&e, 5, "note", "10:31"), 409).await;
    call(&a, &t, SIGN, retract(&e, 5, &r), 409).await;
    call(&a, &t, REVIEW, review(&e, 5, "10:29"), 409).await;
    let mut changed = decision(&e, 5, &r);
    changed["reason"] = json!("Verified handoff");
    changed["supersedes_id"] = signed["id"].clone();
    changed["outcome"] = json!("transferred");
    call(&a, &t, SIGN_OFF, changed.clone(), 422).await;
    changed["handoff"] = json!("Fictional receiving team");
    let next = call(&a, &t, SIGN_OFF, changed, 200).await;
    call(&a, &t, SIGN, retract(&e, 6, &next), 200).await;
    call(&a, &t, SIGN, retract(&e, 7, &r), 200).await;
    let after = state(&a, &t).await;
    assert_eq!(after["surgery_events"][4], signed);
    assert!(after["surgery_cases"][0]["timing"]["departure"].is_null());
}
#[tokio::test]
async fn surgical_departure_checks_the_question_version_and_requires_actual_answers() {
    let (a, t, _) = demo_with_admin().await;
    let (e, r) = reviewed(&a, &t).await;
    let staff = demo_staff(&a, &t, "clinician").await;
    let prompts = json!({"questions":["How did the patient leave?"],"confirm":true,"request_id":"review-departure-version-1"});
    for role in ["receptionist", "read_only", "billing"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, QUESTIONS, prompts.clone(), 403).await;
        call(&a, &u, SIGN_OFF, decision(&e, 4, &r), 403).await;
    }
    call(&a, &staff, QUESTIONS, prompts.clone(), 403).await;
    let mut bad = prompts.clone();
    bad["questions"] = json!(["Example", "example "]);
    call(&a, &t, QUESTIONS, bad, 422).await;
    let q = call(&a, &t, QUESTIONS, prompts.clone(), 200).await;
    assert_eq!(q, call(&a, &t, QUESTIONS, prompts, 200).await);
    assert_eq!(
        state(&a, &staff).await["surgery_question_versions"][0]["id"],
        q["id"]
    );
    let mut entry = decision(&e, 4, &r);
    call(&a, &t, SIGN_OFF, entry.clone(), 409).await;
    entry["question_id"] = q["id"].clone();
    call(&a, &t, SIGN_OFF, entry.clone(), 422).await;
    entry["answers"] = json!([{"question":"Forged","response":"Wrong"}]);
    call(&a, &t, SIGN_OFF, entry.clone(), 409).await;
    entry["answers"] = json!([{"question":q["questions"][0],"response":"Recorded transport"}]);
    let signed = call(&a, &staff, SIGN_OFF, entry, 200).await;
    let off = json!({"questions":[],"previous_id":q["id"],"reason":"Retired prompt","confirm":true,"request_id":"retire-practice-questions"});
    let policy = call(&a, &t, QUESTIONS, off, 200).await;
    assert_eq!(policy["version"], 2);
    assert!(
        signed["surgery_summary"]
            .as_str()
            .unwrap()
            .contains("Recorded transport")
    );
    assert_eq!(state(&a, &t).await["surgery_events"][4], signed);
}
#[tokio::test]
async fn surgical_departure_preserves_incomplete_evidence_without_inventing_an_end_time() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    let open = call(&a, &t, SAVE, gas(&e, 2, "09:05"), 200).await;
    let mut q = decision(&e, 3, &Value::Null);
    call(&a, &t, SIGN_OFF, q.clone(), 422).await;
    q["exception"] = json!("No recovery details or end time available");
    call(&a, &t, SIGN_OFF, q, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_cases"][0]["timing"]["agents"]["open_gases"], 1);
    assert_eq!(
        s["surgery_cases"][0]["timing"]["departure"]["open_intervals"],
        true
    );
    call(&a, &t, SAVE, end(&e, 4, &open, "10:40"), 409).await;
    call(&a, &t, SAVE, end(&e, 4, &open, "09:30"), 200).await;
}
#[tokio::test]
async fn surgical_departure_rejects_different_service_day_and_past_appointment_promises() {
    let (a, t, _) = demo_with_admin().await;
    let (e, r) = reviewed(&a, &t).await;
    let letter = super::aftercare::signed(&a, &t).await;
    let mut q = decision(&e, 4, &r);
    q["follow_up_date"] = date_at(-3);
    call(&a, &t, SIGN_OFF, q.clone(), 422).await;
    q["follow_up_date"] = date_at(0);
    q["handout_id"] = letter["id"].clone();
    call(&a, &t, SIGN_OFF, q, 409).await;
    assert_eq!(state(&a, &t).await["aftercare_letters"][0], letter);
}
