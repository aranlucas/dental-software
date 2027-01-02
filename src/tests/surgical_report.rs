use super::implants::state;
use super::ortho::call;
use super::surgery_time::{SIGN, begin, request, retract};
use super::surgical_departure::{SIGN_OFF, decision, reviewed};
use super::*;
pub(super) const PREVIEW: &str = "/api/surgery/report/preview";
pub(super) const FINAL: &str = "/api/surgery/report/lock";
const AMEND: &str = "/api/surgery/report/amend";
pub(super) fn proposal(e: &Value, n: i64) -> Value {
    json!({"case_id":e["case_id"],"patient_id":1,"identity":e["identity"],"evaluation_id":e["id"],"revision":n,"narrative":{"actual":"Fictional procedure","indication":"Example indication","findings":"Example findings","method":"Documented anesthesia","procedure":"Example technique","specimens":"Example specimen","complications":"Documented events","course":"Condition recorded","plan":"Next visit"}})
}
pub(super) fn signature(plan: &Value, preview: &Value) -> Value {
    json!({"digest":preview["digest"],"query":plan,"request_id":"sign-operative-report-123","confirm":true})
}
pub(super) async fn departed(a: &Router, t: &str) -> (Value, Value) {
    let (e, r) = reviewed(a, t).await;
    let d = call(a, t, SIGN_OFF, decision(&e, 4, &r), 200).await;
    (e, d)
}
fn url(e: &Value) -> String {
    format!("/api/surgery/report/{}", e["case_id"])
}
fn amendment(r: &Value, n: i64) -> Value {
    json!({"case_id":r["case_id"],"patient_id":1,"identity":r["identity"],"revision":n,"report_id":r["id"],"entry_id":r["evaluation_id"],"digest":r["digest"],"topic":"clarification","explanation":"Detail omitted","text":"New clarification","confirm":true,"request_id":format!("addendum-for-surgery-{n}")})
}
#[tokio::test]
async fn surgical_report_rebuilds_the_preview_freezes_timeline_and_keeps_addenda_distinct() {
    let (a, t, _) = demo_with_admin().await;
    let (e, d) = departed(&a, &t).await;
    let before = state(&a, &t).await;
    let u = demo_staff(&a, &t, "clinician").await;
    let q = proposal(&e, 5);
    let p = call(&a, &u, PREVIEW, q.clone(), 200).await;
    assert_eq!(p["document"]["timeline"].as_array().unwrap().len(), 4);
    assert!(
        p["document"]["summary"]
            .as_str()
            .unwrap()
            .contains("Example technique")
    );
    let lock = signature(&q, &p);
    call(&a, &t, FINAL, lock.clone(), 409).await;
    let r = call(&a, &u, FINAL, lock.clone(), 200).await;
    assert_eq!(call(&a, &u, FINAL, lock, 200).await, r);
    let report = call(&a, &u, &url(&e), Value::Null, 200).await;
    assert_eq!(report["document"], p["document"]);
    assert_eq!(report["report_id"], r["id"]);
    assert!(!report.to_string().contains("fingerprint"));
    call(&a, &t, SIGN, retract(&e, 6, &d), 409).await;
    call(&a, &t, SIGN, request(&e, 6, "note", "10:09"), 409).await;
    call(&a, &t, PREVIEW, proposal(&e, 6), 409).await;
    let add = amendment(&r, 6);
    let first = call(&a, &t, AMEND, add.clone(), 200).await;
    assert_eq!(first, call(&a, &t, AMEND, add, 200).await);
    let mut again = amendment(&r, 7);
    again["entry_id"] = first["id"].clone();
    again["text"] = json!("Amended detail");
    again["topic"] = json!("correction");
    call(&a, &u, AMEND, again, 200).await;
    let final_copy = call(&a, &t, &url(&e), Value::Null, 200).await;
    assert_eq!(final_copy["addenda"].as_array().unwrap().len(), 2);
    assert_eq!(final_copy["document"], p["document"]);
    assert_eq!(final_copy["digest"], r["digest"]);
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_cases"][0]["stage"], "signed");
    assert_eq!(s["surgery_cases"][0]["revision"], 8);
    for k in ["appointments", "ledger", "procedures"] {
        assert_eq!(s[k], before[k]);
    }
    assert_eq!(s["surgery_events"][5], r);
    let h = call(
        &a,
        &u,
        "/api/patients/1/clinical-history/print?kind=surgery_events&q=clarification",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 1);
}
#[tokio::test]
async fn surgical_report_checks_authorship_staleness_sources_and_narrative() {
    let (a, t, _) = demo_with_admin().await;
    let (e, _) = departed(&a, &t).await;
    let mut q = proposal(&e, 5);
    let p = call(&a, &t, PREVIEW, q.clone(), 200).await;
    let original = signature(&q, &p);
    let mut staff = vec![];
    for role in ["read_only", "receptionist", "billing"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, PREVIEW, q.clone(), 403).await;
        call(&a, &u, FINAL, original.clone(), 403).await;
        staff.push((role, u));
    }
    q["narrative"]["course"] = json!("Revised condition");
    call(&a, &t, FINAL, signature(&q, &p), 409).await;
    q["narrative"]["actual"] = json!(" ");
    call(&a, &t, PREVIEW, q, 422).await;
    call(&a, &t, SIGN, request(&e, 5, "note", "10:03"), 200).await;
    call(&a, &t, FINAL, original, 409).await;
    let plan = proposal(&e, 6);
    let next = call(&a, &t, PREVIEW, plan.clone(), 200).await;
    assert_ne!(next["digest"], p["digest"]);
    let r = call(&a, &t, FINAL, signature(&plan, &next), 200).await;
    for (role, u) in staff {
        call(
            &a,
            &u,
            &url(&e),
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &u, AMEND, amendment(&r, 7), 403).await;
    }
    let mut add = amendment(&r, 7);
    add["entry_id"] = r["id"].clone();
    call(&a, &t, AMEND, add.clone(), 422).await;
    add["entry_id"] = Value::Null;
    add["identity"]["dob"] = json!("2000-01-01");
    call(&a, &t, AMEND, add, 409).await;
    assert_eq!(
        state(&a, &t).await["surgery_events"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
}
#[tokio::test]
async fn surgical_report_requires_departure_and_acknowledgment_of_incomplete_documentation() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    call(&a, &t, PREVIEW, proposal(&e, 2), 409).await;
    let mut v = decision(&e, 2, &Value::Null);
    v["exception"] = json!("No separate recovery record");
    call(&a, &t, SIGN_OFF, v, 200).await;
    let q = proposal(&e, 3);
    let p = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(p["document"]["exceptions"].as_array().unwrap().len(), 2);
    let mut lock = signature(&q, &p);
    call(&a, &t, FINAL, lock.clone(), 422).await;
    lock["acknowledge_gaps"] = json!(true);
    let r = call(&a, &t, FINAL, lock, 200).await;
    assert_eq!(r["acknowledge_gaps"], true);
}
