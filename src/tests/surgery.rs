use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const EVALUATE: &str = "/api/surgery/evaluation";
pub(super) fn visit(r: &Value) -> Value {
    json!({"id":r["id"],"provider":r["provider"],"start":r["start"],"end":r["end"],"operatory":r["operatory"],"office_id":r["office_id"],"procedure_ids":r["procedure_ids"]})
}
pub(super) async fn proposal(a: &Router, t: &str) -> Value {
    let state = state(a, t).await;
    let p = &state["patients"][0];
    json!({"action":"evaluate","patient_id":1,"identity":{"name":p["name"],"dob":p["dob"]},"appointment_id":2,"visit":visit(&state["appointments"][0]),
     "form_ids":[],"procedure_ids":[],"service_date":date_at(0),"stage":"evaluation","revision":0,"confirm":true,"request_id":"surgery-evaluation-one",
     "evaluation":{"procedure":"Example surgical visit","site":"Upper left","teeth":["14","15"],"surgeon":"Dr. Morgan","anesthesia_lead":"Dr. Example","method":"local",
       "history":"Fictional history","prior_reactions":"Patient history reviewed","airway":"Documented observation","consent":"Reviewed external form","assessment":"Clinician decision for demonstration only"}})
}
pub(super) async fn start(a: &Router, t: &str) -> Value {
    call(a, t, EVALUATE, proposal(a, t).await, 200).await
}
pub(super) fn revise(mut v: Value, prior: &Value, n: i64) -> Value {
    v["revision"] = json!(n);
    v["case_id"] = prior["case_id"].clone();
    v["previous_id"] = prior["id"].clone();
    v["reason"] = json!("Additional consultation");
    v["request_id"] = json!(format!("new-surgery-evaluation-{n}"));
    v
}
pub(super) fn cancellation(prior: &Value, n: i64) -> Value {
    json!({"action":"cancel","patient_id":1,"case_id":prior["case_id"],"previous_id":prior["id"],"revision":n,"reason":"Changed plan","request_id":format!("cancel-surgical-record-{n}"),"confirm":true})
}
pub(super) async fn consent(a: &Router, t: &str) -> Value {
    let form=call(a,t,"/api/form-templates/create",json!({"title":"Surgery discussion","kind":"consent","body":"Example only","fields":[{"key":"comment","label":"Comment","type":"text","required":false}]}),201).await;
    let draft = call(
        a,
        t,
        "/api/patient-forms/create",
        json!({"patient_id":1,"template_id":form["id"]}),
        201,
    )
    .await;
    let id = draft["id"].clone();
    let (s, save) = authenticated_request(
        a,
        t,
        "PUT",
        &format!("/api/patient-forms/{id}"),
        json!({"revision":1,"answers":{"comment":"Private signature details"}}),
    )
    .await;
    assert_eq!(s, 200, "{save}");
    call(a,t,&format!("/api/patient-forms/{id}/finalize"),json!({"revision":save["revision"],"signature_method":"typed","signer_name":"Alex Rivera","signer_role":"patient","acknowledged":true,"strokes":[]}),200).await
}
#[tokio::test]
async fn surgery_evaluation_keeps_visit_services_consent_and_baseline_links_and_never_posts_treatment()
 {
    let (a, t, _) = demo_with_admin().await;
    let v = call(&a, &t, super::vitals::SUBMIT, super::vitals::example(), 200).await;
    let signed = consent(&a, &t).await;
    let chart = state(&a, &t).await;
    call(&a,&t,"/api/appointments/2/edit",json!({"expected_appointment":chart["appointments"][0],"procedure_ids":[3],"time_locked":true}),200).await;
    let u = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    let mut q = proposal(&a, &t).await;
    q["form_ids"] = json!([signed["id"]]);
    q["vital_id"] = v["id"].clone();
    q["procedure_ids"] = json!([3]);
    let p = &before["procedures"][0];
    q["selected_services"] = json!([{"id":3,"code":p["code"],"description":"Stale procedure","tooth":p["tooth"],"surfaces":p["surfaces"],"provider":p["provider"]}]);
    call(&a, &u, EVALUATE, q.clone(), 409).await;
    q["selected_services"][0]["description"] = p["description"].clone();
    let e = call(&a, &u, EVALUATE, q.clone(), 200).await;
    assert_eq!(e, call(&a, &u, EVALUATE, q.clone(), 200).await);
    assert!(e["vital_reading"].as_str().unwrap().contains("72 bpm"));
    assert_eq!(e["forms"][0]["checksum"], signed["sha256"]);
    assert_eq!(e["services"][0]["code"], "DEMO-EXAM");
    assert_eq!(e["recorded_by"]["role"], "clinician");
    assert!(!e.to_string().contains("Private signature details"));
    assert!(!e.to_string().contains("fee_cents"));
    q["request_id"] = json!("new-visit-duplicate");
    call(&a, &t, EVALUATE, q.clone(), 409).await;
    let s = state(&a, &t).await;
    for k in [
        "procedures",
        "appointments",
        "patient_forms",
        "ledger",
        "vital_signs",
    ] {
        assert_eq!(s[k], before[k]);
    }
    let print = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=surgery_events&q=airway",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(print["total"], 1);
    assert!(print.to_string().contains("DEMO-EXAM"));
    assert!(!print.to_string().contains("request_id"));
    call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/correct", signed["id"]),
        json!({"revision":signed["revision"],"reason":"Missing entry"}),
        201,
    )
    .await;
    call(&a, &t, EVALUATE, revise(q, &e, 1), 409).await;
}
#[tokio::test]
async fn surgery_evaluation_only_changes_via_an_attributed_new_version_or_cancellation() {
    let (a, t, _) = demo_with_admin().await;
    let q = proposal(&a, &t).await;
    let previous = state(&a, &t).await;
    let first = start(&a, &t).await;
    let mut v = revise(q.clone(), &first, 1);
    v["stage"] = json!("hold");
    let second = call(&a, &t, EVALUATE, v, 200).await;
    assert_eq!(second["supersedes_id"], first["id"]);
    call(&a, &t, EVALUATE, cancellation(&first, 1), 409).await;
    call(&a, &t, EVALUATE, cancellation(&first, 2), 409).await;
    let stop = call(&a, &t, EVALUATE, cancellation(&second, 2), 200).await;
    assert_eq!(stop["void"], true);
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_cases"][0]["stage"], "cancelled");
    assert_eq!(s["surgery_events"][0], first);
    assert_eq!(s["surgery_events"][1], second);
    assert_eq!(s["appointments"], previous["appointments"]);
    let mut fresh = q;
    fresh["request_id"] = json!("new-after-cancellation");
    assert_ne!(
        call(&a, &t, EVALUATE, fresh, 200).await["case_id"],
        first["case_id"]
    );
}
#[tokio::test]
async fn surgery_evaluation_requires_current_identity_health_appointment_and_clinical_permission() {
    let (a, t, _) = demo_with_admin().await;
    let q = proposal(&a, &t).await;
    for role in ["billing", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, EVALUATE, q.clone(), 403).await;
    }
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &restricted, EVALUATE, q.clone(), 403).await;
    for (path, value, expected) in [
        ("/identity/name", json!("Other"), 409),
        ("/visit/provider", json!("New provider"), 409),
        ("/appointment_id", json!(5), 422),
        ("/evaluation/teeth", json!(["3", "3"]), 422),
        ("/evaluation/teeth", json!(["0"]), 422),
        ("/evaluation/consent", json!(""), 422),
        ("/procedure_ids", json!([3]), 422),
        ("/procedure_ids", json!([6]), 422),
        ("/stage", json!("signed"), 422),
        ("/stage", json!("hold "), 422),
        ("/evaluation/method", json!(" pending"), 422),
        ("/evaluation/method", json!("unsupported"), 422),
        ("/confirm", json!(false), 422),
    ] {
        let mut v = q.clone();
        *v.pointer_mut(path).unwrap() = value;
        call(&a, &t, EVALUATE, v, expected).await;
    }
    let allergy = super::summaries::allergy(&a, &t).await;
    call(&a, &t, EVALUATE, q.clone(), 409).await;
    assert_eq!(state(&a, &t).await["surgery_cases"], json!([]));
    let mut valid = q;
    valid["medical_snapshot"] = json!({"entry_ids":[allergy["id"]],"review_id":null});
    call(&a, &t, EVALUATE, valid, 200).await;
}
