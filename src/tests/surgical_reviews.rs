use super::implants::state;
use super::operative::{RECORD, reading};
use super::ortho::call;
use super::surgery_time::{SIGN, add, at, begin, request, retract};
use super::*;
pub(super) const REVIEW: &str = "/api/surgery/review";
pub(super) fn review(e: &Value, n: i64, t: &str) -> Value {
    let mut req = request(e, n, "recovery_review", t);
    req.as_object_mut().unwrap().remove("notes");
    req["assessment"] = json!({"provider":"Dr. Fiction","status":"observing","observation":"Fictional findings","plan":"Review with team"});
    req
}
pub(super) async fn recovery(a: &Router, t: &str) -> (Value, Value) {
    let e = begin(a, t).await;
    let transfer = add(a, t, &e, 2, "recovery", "10:00").await;
    (e, transfer)
}
fn points() -> Value {
    json!({"activity":2,"respiration":0,"consciousness":1,"circulation":2,"oxygenation":1})
}
#[tokio::test]
async fn surgical_reviews_require_explicit_components_and_do_not_release_patients() {
    let (a, t, _) = demo_with_admin().await;
    let (e, _) = recovery(&a, &t).await;
    let d = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    let mut req = review(&e, 3, "10:04");
    for k in [
        "activity",
        "respiration",
        "circulation",
        "oxygenation",
        "consciousness",
    ] {
        for wrong in [Value::Null, json!(-1), json!(3), json!(0.5), json!("1")] {
            req["components"] = points();
            req["components"][k] = wrong;
            call(&a, &d, REVIEW, req.clone(), 422).await;
        }
    }
    req["components"] = points();
    req["components"]["total"] = json!(10);
    call(&a, &d, REVIEW, req.clone(), 422).await;
    req["components"] = points();
    req["assessment"]["interventions"] = json!("Fictional intervention");
    call(&a, &d, REVIEW, req.clone(), 422).await;
    req["assessment"]["response"] = json!("Under review");
    let signed = call(&a, &d, REVIEW, req.clone(), 200).await;
    assert_eq!(signed, call(&a, &d, REVIEW, req, 200).await);
    assert_eq!(signed["score"]["total"], 6);
    assert!(
        signed["surgery_summary"]
            .as_str()
            .unwrap()
            .contains("Respiration 0")
    );
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_cases"][0]["stage"], "recovery");
    for k in ["ledger", "appointments", "procedures", "vital_signs"] {
        assert_eq!(s[k], before[k]);
    }
    let second = call(&a, &d, REVIEW, review(&e, 4, "10:40"), 200).await;
    assert!(second["score"].is_null());
    let history = call(
        &a,
        &d,
        "/api/patients/1/clinical-history/print?kind=surgery_events&q=Aldrete",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(history["total"], 1);
    assert!(!history.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn surgical_reviews_protect_the_transfer_and_the_exact_referenced_reading_until_revised() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    call(&a, &t, REVIEW, review(&e, 2, "10:05"), 409).await;
    let transfer = add(&a, &t, &e, 2, "recovery", "10:00").await;
    let early = call(&a, &t, RECORD, reading(&e, 3, "09:59"), 200).await;
    let obs = call(&a, &t, RECORD, reading(&e, 4, "10:05"), 200).await;
    call(&a, &t, REVIEW, review(&e, 5, "09:58"), 409).await;
    let mut r = review(&e, 5, "10:03");
    r["measurement_id"] = e["id"].clone();
    call(&a, &t, REVIEW, r.clone(), 409).await;
    for id in [&early["id"], &obs["id"]] {
        r["measurement_id"] = id.clone();
        call(&a, &t, REVIEW, r.clone(), 422).await;
    }
    r["at"] = at("10:06");
    let signed = call(&a, &t, REVIEW, r, 200).await;
    assert_eq!(signed["measurement"]["measurements"], obs["measurements"]);
    call(&a, &t, SIGN, retract(&e, 6, &obs), 409).await;
    call(&a, &t, SIGN, retract(&e, 6, &transfer), 409).await;
    let mut shift = request(&e, 6, "recovery", "10:06");
    shift["supersedes_id"] = transfer["id"].clone();
    shift["reason"] = json!("Corrected time");
    call(&a, &t, SIGN, shift, 409).await;
    let mut replace = reading(&e, 6, "10:01");
    replace["supersedes_id"] = obs["id"].clone();
    replace["reason"] = json!("Minute changed");
    call(&a, &t, RECORD, replace, 409).await;
    call(&a, &t, REVIEW, review(&e, 6, "10:06"), 409).await;
    let mut update = review(&e, 6, "10:06");
    update["reason"] = json!("Unlink for correction");
    update["supersedes_id"] = signed["id"].clone();
    call(&a, &t, REVIEW, update, 200).await;
    call(&a, &t, SIGN, retract(&e, 7, &obs), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_events"][5], signed);
    assert_eq!(s["surgery_cases"][0]["revision"], 8);
}
#[tokio::test]
async fn surgical_reviews_require_own_case_visit_observer_and_current_revision() {
    let (a, t, _) = demo_with_admin().await;
    let (e, _) = recovery(&a, &t).await;
    for role in ["read_only", "billing", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, REVIEW, review(&e, 3, "10:01"), 403).await;
    }
    for k in ["provider", "observation", "plan", "status"] {
        let mut q = review(&e, 3, "10:02");
        q["assessment"][k] = json!(" ");
        call(&a, &t, REVIEW, q, 422).await;
    }
    let mut q = review(&e, 3, "10:02");
    q["patient_id"] = json!(4);
    call(&a, &t, REVIEW, q, 422).await;
    call(&a, &t, REVIEW, review(&e, 2, "10:05"), 409).await;
    assert_eq!(
        state(&a, &t).await["surgery_events"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}
