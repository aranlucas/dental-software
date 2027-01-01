use super::*;

const TEMPLATES: &str = "/api/care/note-templates";
const DRAFTS: &str = "/api/care/drafts";
async fn post(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (actual, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(actual, status, "{path} {out}");
    out
}
async fn get(app: &Router, t: &str, path: &str) -> Value {
    let (s, out) = authenticated_request(app, t, "GET", path, Value::Null).await;
    assert_eq!(s, 200, "{out}");
    out
}
fn template() -> Value {
    json!({"name":"Visit summary","active":true,"prompts":[{"label":"Concern","style":"short","required":true,"options":[]},
        {"label":"Discussed","style":"yes_no","required":false,"options":[]},{"label":"Follow-up","style":"choice","required":true,"options":["Booked","Pending"]}]})
}
fn draft() -> Value {
    json!({"patient_id":1,"request_id":"progress-note-synthetic-0001","content":{"title":"After visit","body":"Draft wording",
        "provider":"Dr. Morgan","procedure_ids":[3],"appointment_id":2,"service_date":Local::now().date_naive(),"answers":[]}})
}
fn action(d: &Value, key: &str) -> String {
    format!("{DRAFTS}/{}/{key}", d["id"])
}
fn endorser(d: &Value) -> String {
    format!("/api/care/signed-notes/{}/endorse", d["id"])
}
#[tokio::test]
async fn only_assigned_clinicians_can_sign_and_cosign_and_the_original_is_frozen() {
    let (app, t, _) = demo_with_admin().await;
    let staff = demo_staff(&app, &t, "clinician").await;
    let d = post(&app, &t, DRAFTS, draft(), 201).await;
    assert_eq!(post(&app, &t, DRAFTS, draft(), 200).await, d);
    let handoff =
        json!({"patient_id":1,"revision":1,"assignee_id":2,"reason":"For clinical review"});
    let reviewed = post(&app, &t, &action(&d, "assign"), handoff, 200).await;
    assert_eq!(reviewed["assignee"]["id"], 2);
    let mut attest = json!({"patient_id":1,"attest":true,"revision":2,"reviewer_id":2});
    post(&app, &t, &action(&d, "sign"), attest.clone(), 403).await;
    post(&app, &staff, &action(&d, "sign"), attest.clone(), 422).await;
    attest["reviewer_id"] = json!(1);
    let signed = post(&app, &staff, &action(&d, "sign"), attest.clone(), 201).await;
    assert_eq!(signed["prepared_by"]["id"], 1);
    assert_eq!(signed["recorded_by"]["id"], 2);
    post(&app, &staff, &action(&d, "sign"), attest, 409).await;
    let url = endorser(&signed);
    let comment =
        json!({"patient_id":1,"action":"cosign","attest":true,"body":"Reviewed visit note"});
    post(&app, &staff, &url, comment.clone(), 403).await;
    let follow = post(&app, &t, &url, comment.clone(), 201).await;
    let mut entry =
        json!({"patient_id":1,"action":"addendum","attest":true,"body":"Additional observation"});
    post(&app, &staff, &url, entry.clone(), 409).await;
    entry["last_id"] = follow["id"].clone();
    post(&app, &staff, &url, entry, 201).await;
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["signed_notes"], json!([signed]));
    assert_eq!(s["note_endorsements"].as_array().unwrap().len(), 2);
    assert_eq!(s["note_drafts"][0]["status"], "signed");
    assert_eq!(s["ledger"], json!([]));
    let report = get(
        &app,
        &staff,
        "/api/patients/1/clinical-history/print?q=observation",
    )
    .await;
    assert_eq!(report["events"][0]["kind"], "note_endorsements");
    assert_eq!(
        report["events"][0]["record"]["signed_note_id"],
        signed["id"]
    );
    let report = get(
        &app,
        &staff,
        "/api/patients/1/clinical-history/print?kind=signed_notes",
    )
    .await;
    assert_eq!(report["total"], 1);
    assert_eq!(report["events"][0]["record"]["body"], "Draft wording");
    assert!(report["events"][0]["record"].get("request").is_none());
}
#[tokio::test]
async fn an_incomplete_note_keeps_its_original_prompts_after_a_template_revision() {
    let (app, t, _) = demo_with_admin().await;
    let first = post(&app, &t, TEMPLATES, template(), 201).await;
    let mut input = draft();
    input["content"]["template_id"] = first["id"].clone();
    input["content"]["answers"] = json!(["Review", "Yes", ""]);
    let d = post(&app, &t, DRAFTS, input.clone(), 201).await;
    assert_eq!(d["content"]["missing"], json!(["Follow-up"]));
    let mut next = template();
    next["reason"] = json!("Updated field");
    next["previous_id"] = first["id"].clone();
    next["prompts"][2]["label"] = json!("Next appointment");
    post(&app, &t, TEMPLATES, next.clone(), 201).await;
    post(&app, &t, TEMPLATES, next, 409).await;
    input["request_id"] = json!("progress-new-template-2");
    post(&app, &t, DRAFTS, input.clone(), 409).await;
    post(
        &app,
        &t,
        &action(&d, "sign"),
        json!({"patient_id":1,"revision":1,"attest":true}),
        422,
    )
    .await;
    assert_eq!(
        get(&app, &t, "/api/patients/1/clinical-history?q=wording").await["total"],
        0
    );
    let mut patch = json!({"patient_id":1,"revision":1,"content":input["content"]});
    patch["content"]["answers"][2] = json!("Other");
    post(&app, &t, &action(&d, "edit"), patch.clone(), 422).await;
    patch["content"]["answers"][2] = json!("Pending");
    let updated = post(&app, &t, &action(&d, "edit"), patch.clone(), 200).await;
    assert_eq!(
        updated["events"][0]["prior"]["missing"],
        json!(["Follow-up"])
    );
    post(&app, &t, &action(&d, "edit"), patch, 409).await;
    let signed = post(
        &app,
        &t,
        &action(&d, "sign"),
        json!({"patient_id":1,"revision":2,"attest":true}),
        201,
    )
    .await;
    assert_eq!(
        signed["body"],
        "Concern — Review\nDiscussed — Yes\nFollow-up — Pending\nDraft wording"
    );
}
#[tokio::test]
async fn stale_treatment_and_cross_patient_links_require_another_review() {
    let (app, t, _) = demo_with_admin().await;
    let mut other = draft();
    other["content"]["procedure_ids"] = json!([6]);
    post(&app, &t, DRAFTS, other, 422).await;
    let d = post(&app, &t, DRAFTS, draft(), 201).await;
    post(&app, &t, "/api/procedures/3/complete", json!({}), 200).await;
    post(
        &app,
        &t,
        &action(&d, "sign"),
        json!({"patient_id":1,"revision":1,"attest":true}),
        409,
    )
    .await;
    post(
        &app,
        &t,
        &action(&d, "discard"),
        json!({"patient_id":1,"revision":1,"reason":"Outdated draft"}),
        200,
    )
    .await;
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["signed_notes"], json!([]));
    assert_eq!(s["note_drafts"][0]["status"], "discarded");
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn financial_and_front_desk_roles_have_no_access_to_note_content() {
    let (app, t, _) = demo_with_admin().await;
    let d = post(&app, &t, DRAFTS, draft(), 201).await;
    post(
        &app,
        &t,
        &action(&d, "sign"),
        json!({"patient_id":1,"revision":1,"attest":true}),
        201,
    )
    .await;
    for who in ["receptionist", "billing", "read_only"] {
        let staff = demo_staff(&app, &t, who).await;
        post(&app, &staff, TEMPLATES, template(), 403).await;
        post(&app, &staff, DRAFTS, draft(), 403).await;
        let s = get(&app, &staff, "/api/state").await;
        if who == "read_only" {
            assert_eq!(s["signed_notes"].as_array().unwrap().len(), 1);
        } else {
            assert!(!s.to_string().contains("Draft wording"))
        }
    }
}
