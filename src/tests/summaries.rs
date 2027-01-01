use super::departures::{seat, step};
use super::implants::state;
use super::ortho::{call, date_at};
use super::vitals::{SUBMIT, example};
use super::*;
pub(super) const PRE: &str = "/api/summaries/preview";
pub(super) const SIGN: &str = "/api/summaries/sign";
pub(super) const CHECK: &str = "/api/summaries/check";
pub(super) const LOG: &str = "/api/summaries/action";
pub(super) fn plan() -> Value {
    json!({"query":{"patient_id":1,"sections":["visits","completed","vitals","accepted","upcoming"],"instruction_ids":[],
    "title":"Dental visit summary","office":false,"message":"Fictional patient copy.","contact":"Call the office","next_steps":"Review the agreed plan."}})
}
pub(super) async fn prepare(a: &Router, t: &str, p: Value) -> Value {
    let data = call(a, t, PRE, p.clone(), 200).await;
    json!({"plan":p,"digest":data["digest"],"request_id":format!("summary-sign-{}",data["digest"].as_str().unwrap()),"confirm":true})
}
pub(super) async fn sign(a: &Router, t: &str, p: Value) -> Value {
    call(a, t, SIGN, prepare(a, t, p).await, 200).await
}
pub(super) fn check(s: &Value) -> Value {
    json!({"patient_id":s["patient_id"],"summary_id":s["id"],"source_digest":s["source_digest"]})
}
pub(super) fn event(s: &Value, action: &str) -> Value {
    let mut v = check(s);
    v["revision"] = s["revision"].clone();
    v["action"] = json!(action);
    v["note"] = json!("Private staff detail");
    v["confirm"] = json!(true);
    v["request_id"] = json!(format!(
        "summary-event-{}-{action}-{}",
        s["id"], s["revision"]
    ));
    v
}
pub(super) async fn encounter(a: &Router, t: &str) -> Value {
    seat(a, t).await;
    step(a, t, "complete").await;
    let l = super::aftercare::signed(a, t).await;
    let mut p = plan();
    p["query"]["appointment_id"] = json!(2);
    p["query"]["sections"]
        .as_array_mut()
        .unwrap()
        .push(json!("instructions"));
    p["query"]["instruction_ids"] = json!([l["id"]]);
    p
}
pub(super) async fn allergy(a: &Router, t: &str) -> Value {
    call(a,t,"/api/care/medical-items",json!({"patient_id":1,"category":"allergy","title":"Example compound","body":"Private source comment","reaction":"Example reaction","severity":"Unknown","status":"active","flag":true,"source":"Patient","attest":true}),201).await
}
#[tokio::test]
async fn summaries_only_show_clinician_selected_visit_evidence_and_never_staff_fields_or_money() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let mut p = plan();
    p["query"]["appointment_id"] = json!(2);
    call(&a, &doc, PRE, p.clone(), 409).await;
    p["query"]["appointment_id"] = json!(5);
    call(&a, &doc, PRE, p, 422).await;
    call(&a, &doc, SUBMIT, example(), 200).await;
    let p = encounter(&a, &doc).await;
    let req = prepare(&a, &doc, p.clone()).await;
    let mut modified = req.clone();
    modified["plan"]["query"]["message"] = json!("Changed before signing");
    call(&a, &doc, SIGN, modified, 409).await;
    call(&a, &t, SIGN, req.clone(), 409).await;
    let s = call(&a, &doc, SIGN, req.clone(), 200).await;
    assert_eq!(s, call(&a, &doc, SIGN, req, 200).await);
    let view = call(&a, &doc, CHECK, check(&s), 200).await;
    let d = &view["document"];
    assert_eq!(d["patient"]["name"], "Alex Rivera");
    assert_eq!(d["encounter"]["provider"], "Dr. Morgan");
    assert_eq!(d["completed"][0]["code"], "DEMO-EXAM");
    assert_eq!(d["instructions"][0]["title"], "About your visit");
    assert_eq!(d["vitals"], json!([]));
    for term in [
        "events",
        "revision",
        "fingerprint",
        "request_id",
        "service_location",
        "fee_cents",
        "Jamie",
        "patient_id",
        "procedure_id",
        "appointment_id",
        "medical_alerts",
        "notes",
        "instructions_id",
        "source_digest",
    ] {
        assert!(!view.to_string().contains(term), "{term}")
    }
    let mut leak = p.clone();
    leak["query"]["patient_id"] = json!(4);
    leak["query"]["appointment_id"] = Value::Null;
    call(&a, &t, PRE, leak, 422).await;
    let mut other = check(&s);
    other["patient_id"] = json!(4);
    call(&a, &t, CHECK, other, 422).await;
    let mut range = p.clone();
    range["query"]["from"] = date_at(-10);
    call(&a, &t, PRE, range, 422).await;
    let log = event(&s, "paper");
    let result = call(&a, &doc, LOG, log.clone(), 200).await;
    assert_eq!(result, call(&a, &doc, LOG, log, 200).await);
    assert_eq!(view, call(&a, &t, CHECK, check(&s), 200).await);
    let st = state(&a, &t).await;
    assert_eq!(st["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(st["summary_actions"].as_array().unwrap().len(), 1);
    let h = call(
        &a,
        &doc,
        "/api/patients/1/clinical-history/print?kind=clinical_summaries",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 1);
    assert!(!h.to_string().contains("Private staff detail"));
    assert!(!h.to_string().contains("source_digest"));
}
#[tokio::test]
async fn summaries_require_explicit_recent_list_attestations_and_recheck_signed_sources() {
    let (a, t, _) = demo_with_admin().await;
    let item = allergy(&a, &t).await;
    let mut p = plan();
    p["query"]["sections"] = json!(["allergy", "condition", "medication"]);
    call(&a, &t, PRE, p.clone(), 409).await;
    call(&a,&t,"/api/care/list-reviews",json!({"patient_id":1,"medical_snapshot":{"entry_ids":[item["id"]],"review_id":null},"notes":"Private staff notes","attest":true,"findings":{"medication":"unknown","condition":"none reported","allergy":"reviewed"}}),201).await;
    let s = sign(&a, &t, p.clone()).await;
    let view = call(&a, &t, CHECK, check(&s), 200).await;
    assert_eq!(
        view["document"]["allergy"]["items"][0]["reaction"],
        "Example reaction"
    );
    assert_eq!(view["document"]["condition"]["result"], "none reported");
    assert_eq!(view["document"]["medication"]["result"], "unknown");
    assert!(view["document"].get("vitals").is_none());
    assert!(!view.to_string().contains("Private"));
    call(&a,&t,"/api/care/medical-items",json!({"patient_id":1,"category":"condition","title":"Fictional history","flag":false,"body":"Private","source":"Patient","attest":true,"status":"active"}),201).await;
    call(&a, &t, CHECK, check(&s), 409).await;
    call(&a, &t, PRE, p, 409).await;
    call(&a, &t, LOG, event(&s, "paper"), 409).await;
    call(&a, &t, LOG, event(&s, "withdraw"), 200).await;
    assert_eq!(
        state(&a, &t).await["clinical_summaries"][0]["status"],
        "withdrawn"
    );
}
#[tokio::test]
async fn summaries_a_changed_measurement_blocks_signing_and_printing_and_replacement_keeps_the_first_copy()
 {
    let (a, t, _) = demo_with_admin().await;
    let mut p = plan();
    p["query"]["from"] = date_at(-3);
    p["query"]["through"] = date_at(-1);
    let stale = prepare(&a, &t, p.clone()).await;
    let vital = call(&a, &t, SUBMIT, example(), 200).await;
    call(&a, &t, SIGN, stale, 409).await;
    let s = sign(&a, &t, p.clone()).await;
    let d = call(&a, &t, CHECK, check(&s), 200).await;
    assert!(d.to_string().contains("98.6"));
    assert!(!d.to_string().contains("Example readings only"));
    call(&a,&t,SUBMIT,json!({"patient_id":1,"supersedes_id":vital["id"],"confirm":true,"request_id":"remove-summary-reading","void":true,"reason":"Entered by mistake"}),200).await;
    call(&a, &t, CHECK, check(&s), 409).await;
    let mut q = p.clone();
    q["previous_id"] = s["id"].clone();
    q["reason"] = json!("Removed invalid reading");
    let update = prepare(&a, &t, q.clone()).await;
    let mut second = update.clone();
    second["request_id"] = json!("another-attempt-to-replace");
    let next = call(&a, &t, SIGN, update, 200).await;
    call(&a, &t, SIGN, second, 409).await;
    assert_eq!(next["document"]["vitals"], json!([]));
    let st = state(&a, &t).await;
    assert_eq!(st["clinical_summaries"][0]["document"], s["document"]);
    assert_eq!(st["clinical_summaries"][0]["status"], "superseded");
    let v = event(&next, "withdraw");
    call(&a, &t, LOG, v.clone(), 200).await;
    call(&a, &t, CHECK, check(&next), 409).await;
    call(&a, &t, LOG, event(&next, "paper"), 409).await;
}
#[tokio::test]
async fn summaries_check_role_rights_patient_dates_and_duplicate_or_unknown_sections() {
    let (a, t, _) = demo_with_admin().await;
    for sections in [
        json!(["vitals", "vitals"]),
        json!(["notes"]),
        json!(["instructions"]),
        json!([]),
    ] {
        let mut p = plan();
        p["query"]["sections"] = sections;
        call(&a, &t, PRE, p, 422).await;
    }
    let mut q = plan();
    q["query"]["through"] = date_at(1);
    call(&a, &t, PRE, q, 422).await;
    let blocked = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &blocked, SIGN, prepare(&a, &blocked, plan()).await, 403).await;
    let s = sign(&a, &t, plan()).await;
    for role in ["billing", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        let read = role == "read_only";
        call(&a, &u, PRE, plan(), 403).await;
        call(&a, &u, CHECK, check(&s), if read { 200 } else { 403 }).await;
        call(&a, &u, LOG, event(&s, "paper"), 403).await;
        let state = state(&a, &u).await;
        assert_eq!(
            state["clinical_summaries"].as_array().unwrap().len(),
            usize::from(read)
        );
    }
}
#[tokio::test]
async fn summaries_do_not_guess_same_day_links_or_disclose_unselected_care() {
    let (a, t, _) = demo_with_admin().await;
    let plan = encounter(&a, &t).await;
    let v = sign(&a, &t, plan.clone()).await;
    let extra=call(&a,&t,"/api/procedures",json!({"patient_id":1,"code":"EXTRA","fee_cents":0,"tooth":"4","description":"Other treatment on the same day"}),201).await;
    call(
        &a,
        &t,
        &format!("/api/procedures/{}/complete", extra["id"]),
        json!({}),
        200,
    )
    .await;
    let check_visit = call(&a, &t, CHECK, check(&v), 200).await;
    assert!(!check_visit.to_string().contains("Other treatment"));
    let handout=call(&a,&t,"/api/aftercare/sign",json!({"patient_id":1,"patient_name":"Alex Rivera","procedure_ids":[extra["id"]],"prompt_ids":[],"service_date":date_at(0),"title":"Other instructions","language":"English","body":"Specific to other care","request_id":"summary-extra-handout","confirm":true}),200).await;
    let mut q = plan.clone();
    q["query"]["instruction_ids"] = json!([handout["id"]]);
    call(&a, &t, PRE, q.clone(), 409).await;
    q["query"]["appointment_id"] = Value::Null;
    q["query"]["from"] = date_at(0);
    let all = call(&a, &t, PRE, q, 200).await;
    assert_eq!(all["document"]["completed"].as_array().unwrap().len(), 2);
    assert_eq!(all["document"]["instructions"].as_array().unwrap().len(), 1);
    assert_eq!(
        all["document"]["instructions"][0]["title"],
        "Other instructions"
    );
    assert!(!all.to_string().contains("A fictional handout"));
    let first = &plan["query"]["instruction_ids"][0];
    call(&a,&t,"/api/aftercare/sign",json!({"patient_id":1,"patient_name":"Alex Rivera","procedure_ids":[3],"prompt_ids":[],"previous_id":first,"previous_revision":1,"reason":"Replacement","service_date":date_at(0),"title":"Changed","language":"English","body":"New text","request_id":"summary-handout-correct","confirm":true}),200).await;
    call(&a, &t, CHECK, check(&v), 409).await;
    call(&a, &t, LOG, event(&v, "paper"), 409).await;
}
