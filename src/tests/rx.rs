use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const DIRECTORY: &str = "/api/rx/directory";
const PREF: &str = "/api/rx/preference";
const DRAFT: &str = "/api/rx/draft";
const PREVIEW: &str = "/api/rx/preview";
const SIGN: &str = "/api/rx/sign";
const CLOSE: &str = "/api/rx/close";
const DISCARD: &str = "/api/rx/discard";
const ITEM: &str = "/api/care/medical-items";
fn sample() -> Value {
    json!({"patient_id":1,"service_date":date_at(0),"source":"Practice simulation","purpose":"record","provider":"Fictional provider",
        "medication":{"name":"Demo formulation","strength":"Sample strength","directions":"Fictional training directions","quantity":"One fictional pack","days":"2.5","refills":0,"substitution":"Unspecified"},
        "appointment_id":2,"procedure_id":3,"reviewer_id":1,"due_date":date_at(1),"request_id":"fictional-draft-001","confirm":true})
}
fn query(d: &Value) -> Value {
    json!({"patient_id":d["patient_id"],"draft_id":d["id"]})
}
async fn ready(a: &Router, t: &str, d: &Value) -> Value {
    let mut q = query(d);
    let pending = call(a, t, PREVIEW, q.clone(), 200).await;
    q["digest"] = pending["digest"].clone();
    q["confirm"] = json!(true);
    q["request_id"] = json!(format!("confirm-draft-record-{}", d["id"]));
    q
}
fn entry() -> Value {
    json!({"patient_id":1,"category":"medication","title":"Demo formulation","source":"Prior chart","status":"active","flag":false,"body":"Reported separately","attest":true})
}
async fn pharmacy(a: &Router, t: &str) -> Value {
    call(a,t,DIRECTORY,json!({"type":"pharmacy","status":"active","name":"Demo pharmacy","address":"1 Example Way","phone":"555-0112"}),200).await
}
fn pref(p: &Value) -> Value {
    json!({"patient_id":1,"pharmacy_id":p["id"],"pharmacy_revision":p["revision"],"reason":"Patient preference","confirm":true,"request_id":"preference-sample-001"})
}
fn close(r: &Value) -> Value {
    json!({"patient_id":r["patient_id"],"previous_id":r["id"],"status":"ended","service_date":date_at(0),"reason":"Reported end","request_id":"end-recorded-demo-001","confirm":true})
}
#[tokio::test]
async fn rx_drafts_private_to_clinical_roles_immutable_assignment_and_review_snapshot() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let q = sample();
    let d = call(&a, &clinician, DRAFT, q.clone(), 200).await;
    assert_eq!(call(&a, &clinician, DRAFT, q.clone(), 200).await, d);
    call(&a, &clinician, PREVIEW, query(&d), 403).await;
    let v = ready(&a, &t, &d).await;
    call(&a, &clinician, SIGN, v.clone(), 403).await;
    for role in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, DRAFT, q.clone(), 403).await;
        call(&a, &staff, PREVIEW, query(&d), 403).await;
        call(&a, &staff, SIGN, v.clone(), 403).await;
        if role != "read_only" {
            assert_eq!(state(&a, &staff).await["rx_drafts"], json!([]));
        }
    }
    let api = "/api/patients/1/clinical-history/print?kind=rx_history";
    assert_eq!(call(&a, &t, api, Value::Null, 200).await["total"], 0);
    let signed = call(&a, &t, SIGN, v.clone(), 200).await;
    assert_eq!(call(&a, &t, SIGN, v, 200).await, signed);
    assert_eq!(signed["recorded_by"]["id"], 1);
    assert_eq!(signed["medication"]["refills"], 0);
    call(&a, &t, PREVIEW, query(&d), 409).await;
    let history = call(&a, &t, api, Value::Null, 200).await;
    assert_eq!(history["total"], 1);
    assert!(!history.to_string().contains("request_id"));
    assert_eq!(
        history["events"][0]["record"]["directions"],
        "Fictional training directions"
    );
    let s = state(&a, &t).await;
    assert_eq!(s["medical_entries"], json!([]));
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn rx_changed_health_review_or_medical_list_invalidates_signing_and_name_matches_require_explanation()
 {
    let (a, t, _) = demo_with_admin().await;
    let d = call(&a, &t, DRAFT, sample(), 200).await;
    let signing = ready(&a, &t, &d).await;
    let mut allergy = entry();
    allergy["category"] = json!("allergy");
    allergy["title"] = json!("DEMO formulation");
    allergy["severity"] = json!("Unknown");
    allergy["reaction"] = json!("Sample alert");
    let alert = call(&a, &t, ITEM, allergy, 201).await;
    call(&a, &t, SIGN, signing, 409).await;
    let signing = ready(&a, &t, &d).await;
    call(&a, &t, SIGN, signing.clone(), 422).await;
    call(&a,&t,"/api/care/health",json!({"patient_id":1,"reviewed_on":date_at(0),"allergies":"Sample alert","medications":"Unknown","conditions":"Unknown"}),201).await;
    call(&a, &t, SIGN, signing, 409).await;
    let mut fresh = ready(&a, &t, &d).await;
    fresh["note"] = json!("Recorded external report with same-name flag");
    let r = call(&a, &t, SIGN, fresh, 200).await;
    assert_eq!(r["medical_snapshot"]["entry_ids"][0], alert["id"]);
    assert_eq!(r["warnings"].as_array().unwrap().len(), 1);
    assert!(r["health_review_id"].is_i64());
}
#[tokio::test]
async fn rx_directory_and_preference_updates_invalidate_drafts_and_preserve_earlier_sources() {
    let (a, t, _) = demo_with_admin().await;
    let p = pharmacy(&a, &t).await;
    let mut q = sample();
    q["pharmacy_id"] = p["id"].clone();
    q["pharmacy_revision"] = json!(1);
    let d = call(&a, &t, DRAFT, q.clone(), 200).await;
    let sign = ready(&a, &t, &d).await;
    let preference = call(&a, &t, PREF, pref(&p), 200).await;
    call(&a, &t, SIGN, sign, 409).await;
    let updated = json!({"type":"pharmacy","status":"active","id":p["id"],"revision":1,"name":"Demo pharmacy","address":"2 Fictional Road","reason":"Moved"});
    let changed = call(&a, &t, DIRECTORY, updated.clone(), 200).await;
    call(&a, &t, DIRECTORY, updated, 409).await;
    call(&a, &t, PREVIEW, query(&d), 409).await;
    let mut stale = pref(&changed);
    stale["request_id"] = json!("preference-change-2");
    call(&a, &t, PREF, stale.clone(), 409).await;
    stale["previous_id"] = preference["id"].clone();
    call(&a, &t, PREF, stale, 200).await;
    q["prior_draft_id"] = d["id"].clone();
    q["pharmacy_revision"] = json!(2);
    q["request_id"] = json!("new-draft-version-2");
    let newer = call(&a, &t, DRAFT, q, 200).await;
    let signed = call(&a, &t, SIGN, ready(&a, &t, &newer).await, 200).await;
    assert_eq!(signed["pharmacy"]["address"], "2 Fictional Road");
    let s = state(&a, &t).await;
    assert_eq!(s["rx_drafts"][0]["pharmacy"]["address"], "1 Example Way");
    assert_eq!(s["rx_preferences"][0], preference);
}
#[tokio::test]
async fn rx_renewal_correction_and_end_preserve_each_entry_and_require_source_review_for_reported_medication()
 {
    let (a, t, _) = demo_with_admin().await;
    let d = call(&a, &t, DRAFT, sample(), 200).await;
    let signed = call(&a, &t, SIGN, ready(&a, &t, &d).await, 200).await;
    let mut q = sample();
    q["purpose"] = json!("renewal");
    q["previous_id"] = signed["id"].clone();
    q["request_id"] = json!("renew-original-entry-1");
    q["reason"] = json!("Fictional request");
    q["medication"]["name"] = json!("Other");
    call(&a, &t, DRAFT, q.clone(), 422).await;
    q["medication"]["name"] = json!("Demo formulation");
    let renew = call(&a, &t, DRAFT, q.clone(), 200).await;
    call(&a, &t, CLOSE, close(&signed), 409).await;
    let latest = call(&a, &t, SIGN, ready(&a, &t, &renew).await, 200).await;
    call(&a, &t, CLOSE, close(&signed), 409).await;
    q["purpose"] = json!("correction");
    q["previous_id"] = latest["id"].clone();
    q["request_id"] = json!("correct-renewal-entry-1");
    q["medication"]["quantity"] = json!("Demo box");
    let corr = call(&a, &t, DRAFT, q, 200).await;
    let fixed = call(&a, &t, SIGN, ready(&a, &t, &corr).await, 200).await;
    let mut linked = entry();
    linked["rx_history_id"] = latest["id"].clone();
    call(&a, &t, ITEM, linked.clone(), 409).await;
    linked["rx_history_id"] = fixed["id"].clone();
    linked["patient_id"] = json!(4);
    call(&a, &t, ITEM, linked.clone(), 422).await;
    linked["patient_id"] = json!(1);
    let report = call(&a, &t, ITEM, linked, 201).await;
    let end = call(&a, &t, CLOSE, close(&fixed), 200).await;
    assert_eq!(end["status"], "ended");
    let state = state(&a, &t).await;
    assert_eq!(state["rx_history"][0], signed);
    assert_eq!(state["rx_history"][1], latest);
    assert_eq!(state["rx_history"][2], fixed);
    assert_eq!(state["medical_entries"][0], report);
    assert_eq!(report["status"], "active");
}
#[tokio::test]
async fn rx_stale_templates_draft_duplicates_discard_and_cross_patient_links() {
    let (a, t, _) = demo_with_admin().await;
    let mut q = sample();
    let mut tmp = json!({"type":"template","name":"Example template","medication":q["medication"],"status":"active"});
    let model = call(&a, &t, DIRECTORY, tmp.clone(), 200).await;
    q["template_id"] = model["id"].clone();
    q["template_revision"] = json!(1);
    q["procedure_id"] = json!(6);
    call(&a, &t, DRAFT, q.clone(), 422).await;
    q["procedure_id"] = json!(3);
    q["medication"]["days"] = json!("-2");
    call(&a, &t, DRAFT, q.clone(), 422).await;
    q["medication"]["days"] = json!("3");
    let d = call(&a, &t, DRAFT, q.clone(), 200).await;
    q["request_id"] = json!("duplicated-draft-001");
    call(&a, &t, DRAFT, q.clone(), 409).await;
    tmp["id"] = model["id"].clone();
    tmp["revision"] = json!(1);
    tmp["reason"] = json!("Retired");
    tmp["status"] = json!("archived");
    call(&a, &t, DIRECTORY, tmp, 200).await;
    call(&a, &t, PREVIEW, query(&d), 409).await;
    q["prior_draft_id"] = d["id"].clone();
    q["template_id"] = Value::Null;
    q["template_revision"] = Value::Null;
    let replaced = call(&a, &t, DRAFT, q, 200).await;
    let mut discard = json!({"draft_id":d["id"],"patient_id":1,"confirm":true,"reason":"No longer needed","request_id":"discard-review-example"});
    call(&a, &t, DISCARD, discard.clone(), 409).await;
    discard["draft_id"] = replaced["id"].clone();
    call(&a, &t, DISCARD, discard, 200).await;
    call(&a, &t, PREVIEW, query(&replaced), 409).await;
    assert_eq!(state(&a, &t).await["rx_history"], json!([]));
}
#[tokio::test]
async fn rx_restricted_clinical_writer_and_sign_failure_do_not_mutate_the_chart() {
    let (a, t, db) = demo_with_admin().await;
    let staff = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &staff, DRAFT, sample(), 403).await;
    let d = call(&a, &t, DRAFT, sample(), 200).await;
    let v = ready(&a, &t, &d).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER abort_rx BEFORE INSERT ON audit WHEN NEW.entity='rx_history' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, SIGN, v.clone(), 500).await;
    assert_eq!(state(&a, &t).await["rx_history"], json!([]));
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER abort_rx;")
        .unwrap();
    call(&a, &t, SIGN, v, 200).await;
}
#[tokio::test]
async fn rx_reassignment_revokes_old_previews_and_transfers_review_to_named_clinician() {
    let (a, t, _) = demo_with_admin().await;
    let staff = demo_staff(&a, &t, "clinician").await;
    let id = call(&a, &staff, "/api/auth/me", Value::Null, 200).await["id"].clone();
    let mut q = sample();
    let d = call(&a, &t, DRAFT, q.clone(), 200).await;
    let old = ready(&a, &t, &d).await;
    q["prior_draft_id"] = d["id"].clone();
    q["reviewer_id"] = id.clone();
    q["request_id"] = json!("transfer-to-clinician");
    let next = call(&a, &t, DRAFT, q, 200).await;
    call(&a, &t, SIGN, old, 409).await;
    call(&a, &t, PREVIEW, query(&next), 403).await;
    let recorded = call(&a, &staff, SIGN, ready(&a, &staff, &next).await, 200).await;
    assert_eq!(recorded["recorded_by"]["id"], id);
}
