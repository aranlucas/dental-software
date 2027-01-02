use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
use crate::notes as clinical_notes;
const REPORT: &str = "/api/care/documentation/report";
const POLICY: &str = "/api/care/documentation/policy";
const ASSIGN: &str = "/api/care/documentation/assign";
const REF: &str = "/api/care/drafts";
fn period() -> Value {
    json!({"from":date_at(-1),"through":date_at(0)})
}
async fn report(a: &Router, t: &str) -> Value {
    call(a, t, REPORT, period(), 200).await
}
async fn complete(a: &Router, t: &str) {
    let appointment = &state(a, t).await["appointments"][0];
    call(
        a,
        t,
        "/api/appointments/2/edit",
        json!({"status":"completed","procedure_ids":[3],"expected_appointment":appointment}),
        200,
    )
    .await;
}
fn assign(q: &Value, id: i64) -> Value {
    let items = q["care"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["status"] == "missing")
        .map(|r| json!({"id":r["id"],"kind":r["kind"],"digest":r["digest"]}))
        .collect::<Vec<_>>();
    json!({"period":period(),"items":items,"group":true,"assignee_id":id,"request_id":"documentation-assignment-01","confirm":true})
}
fn draft() -> Value {
    json!({"patient_id":1,"request_id":"documentation-note-trial","content":{"title":"After visit","body":"Private clinical information",
        "provider":"Dr. Morgan","procedure_ids":[3],"appointment_id":2,"service_date":date_at(0),"answers":[]}})
}
fn policy() -> Value {
    json!({"codes":["demo-exam"],"reason":"Review this code separately","request_id":"documentation-rule-00001","confirm":true})
}
fn sign_path(r: &Value) -> String {
    format!("{REF}/{}/sign", r["id"])
}
#[tokio::test]
async fn one_encounter_can_be_assigned_as_one_blank_unsigned_draft_with_a_reviewed_template() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let office = call(
        &a,
        &t,
        "/api/office/sites",
        json!({"name":"Office West","active":true,"code":"WEST","address":"123 Demo Way"}),
        201,
    )
    .await;
    call(
        &a,
        &t,
        "/api/office/rooms",
        json!({"room":"Room 1","site_id":office["id"],"effective":date_at(0),"reason":"Opening"}),
        201,
    )
    .await;
    let template=call(&a,&t,"/api/care/note-templates",json!({"name":"Care","active":true,"prompts":[{"label":"Observations","style":"short","required":true,"options":[]}]}),201).await;
    complete(&a, &t).await;
    let before = state(&a, &t).await;
    let q = report(&a, &clinician).await;
    assert_eq!(q["care"].as_array().unwrap().len(), 2);
    for r in q["care"].as_array().unwrap() {
        assert_eq!(r["visit_id"], 2);
        assert_eq!(r["site"]["code"], "WEST");
        assert_eq!(r["status"], "missing");
    }
    let mut v = assign(&q, 2);
    v["template_id"] = template["id"].clone();
    let entry = call(&a, &t, ASSIGN, v.clone(), 201).await;
    assert_eq!(call(&a, &t, ASSIGN, v.clone(), 200).await, entry);
    call(&a, &clinician, ASSIGN, v, 409).await;
    assert_eq!(entry["drafts"].as_array().unwrap().len(), 1);
    let after = state(&a, &t).await;
    let d = &after["note_drafts"][0];
    assert_eq!(d["content"]["appointment_id"], 2);
    assert_eq!(d["content"]["procedure_ids"], json!([3]));
    assert_eq!(d["content"]["rendered"], "");
    assert_eq!(d["content"]["missing"], json!(["Observations"]));
    assert_eq!(d["assignee"]["id"], 2);
    let review = report(&a, &t).await;
    assert_eq!(review["notes"][0]["linked"], 2);
    assert_eq!(review["notes"][0]["empty"], true);
    assert_eq!(review["care"][1]["status"], "incomplete");
    let attest = json!({"patient_id":1,"revision":1,"attest":true});
    call(&a, &t, &sign_path(d), attest.clone(), 403).await;
    call(&a, &clinician, &sign_path(d), attest, 422).await;
    for k in ["appointments", "ledger", "procedures", "signed_notes"] {
        assert_eq!(before[k], after[k])
    }
}
#[tokio::test]
async fn a_signed_plan_does_not_cover_a_subsequent_completion_but_the_visit_still_has_its_note() {
    let (a, t, _) = demo_with_admin().await;
    let d = call(&a, &t, REF, draft(), 201).await;
    let signed = call(
        &a,
        &t,
        &sign_path(&d),
        json!({"patient_id":1,"revision":1,"attest":true}),
        201,
    )
    .await;
    complete(&a, &t).await;
    let q = report(&a, &t).await;
    assert_eq!(q["care"][0]["status"], "signed");
    let service = &q["care"][1];
    assert_eq!(service["status"], "missing");
    assert_eq!(service["prior"], json!([signed["id"]]));
    assert!(!q.to_string().contains("Private clinical"));
    assert!(!q.to_string().contains("fee_cents"));
    assert!(!q.to_string().contains("1990-04-12"));
    let r = call(&a, &t, ASSIGN, assign(&q, 1), 201).await;
    assert!(r["drafts"][0]["appointment_id"].is_null());
    assert_eq!(r["drafts"][0]["procedure_ids"], json!([3]));
    assert_eq!(report(&a, &t).await["care"][0]["status"], "signed");
}
#[tokio::test]
async fn unsigned_notes_second_signatures_and_unlinked_notes_remain_distinguishable() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    complete(&a, &t).await;
    let d = call(&a, &t, REF, draft(), 201).await;
    let q = report(&a, &t).await;
    assert_eq!(q["care"][0]["status"], "unsigned");
    assert_eq!(q["care"][1]["status"], "unsigned");
    let s = call(
        &a,
        &t,
        &sign_path(&d),
        json!({"attest":true,"revision":1,"patient_id":1,"reviewer_id":2}),
        201,
    )
    .await;
    let q = report(&a, &t).await;
    assert_eq!(q["notes"][0]["owner"]["id"], 2);
    assert_eq!(q["care"][1]["status"], "review");
    let endpoint = format!("/api/care/signed-notes/{}/endorse", s["id"]);
    let a1 = call(
        &a,
        &t,
        &endpoint,
        json!({"action":"addendum","body":"Private clinical update","patient_id":1,"attest":true}),
        201,
    )
    .await;
    assert_eq!(report(&a, &doc).await["care"][1]["status"], "review");
    call(
        &a,
        &doc,
        &endpoint,
        json!({"action":"cosign","last_id":a1["id"],"patient_id":1,"attest":true}),
        201,
    )
    .await;
    let mut standalone = draft();
    standalone["request_id"] = json!("a-second-nearby-draft");
    standalone["content"]["appointment_id"] = Value::Null;
    standalone["content"]["procedure_ids"] = json!([]);
    call(&a, &t, REF, standalone, 201).await;
    let final_review = report(&a, &t).await;
    assert_eq!(final_review["care"][1]["status"], "signed");
    assert_eq!(final_review["notes"][0]["linked"], 0);
    assert_eq!(final_review["notes"][0]["status"], "unsigned");
    assert_eq!(final_review["notes"][1]["status"], "signed");
    assert!(final_review["notes"][1]["owner"].is_null());
}
#[tokio::test]
async fn report_access_exclusions_and_batch_creation_follow_clinical_permissions() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let read = demo_staff(&a, &t, "read_only").await;
    complete(&a, &t).await;
    let q = report(&a, &read).await;
    for role in ["billing", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        for (path, body) in [
            (REPORT, period()),
            (POLICY, policy()),
            (ASSIGN, assign(&q, 1)),
        ] {
            call(&a, &u, path, body, 403).await;
        }
    }
    call(&a, &read, ASSIGN, assign(&q, 1), 403).await;
    call(&a, &clinician, POLICY, policy(), 403).await;
    call(&a, &clinician, ASSIGN, assign(&q, 3), 422).await;
    let rules = call(&a, &t, POLICY, policy(), 201).await;
    assert_eq!(call(&a, &t, POLICY, policy(), 200).await, rules);
    assert_eq!(rules["codes"], json!(["DEMO-EXAM"]));
    let q2 = report(&a, &t).await;
    assert_eq!(q2["care"][1]["status"], "excluded");
    assert_eq!(q2["care"][0]["status"], "missing");
    call(&a, &clinician, ASSIGN, assign(&q, 1), 409).await;
    assert!(
        state(&a, &t).await["note_drafts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let mut v = policy();
    v["codes"] = json!([]);
    v["request_id"] = json!("documentation-rule-00002");
    call(&a, &t, POLICY, v.clone(), 409).await;
    v["previous_id"] = rules["id"].clone();
    call(&a, &t, POLICY, v, 201).await;
    assert_eq!(report(&a, &t).await["care"][1]["status"], "missing");
    call(&a, &clinician, ASSIGN, assign(&q2, 1), 409).await;
    let v = assign(&report(&a, &t).await, 1);
    call(&a, &clinician, ASSIGN, v, 201).await;
    for role in ["billing", "receptionist"] {
        let (_, login) = request(
            &a,
            "POST",
            "/api/auth/login",
            json!({"username":role,"password":"Example-only-passphrase-111!"}),
        )
        .await;
        let snapshot = state(&a, login["token"].as_str().unwrap()).await;
        for k in [
            clinical_notes::ASSIGNMENTS,
            clinical_notes::RULES,
            "note_drafts",
        ] {
            assert!(snapshot[k].as_array().is_none_or(Vec::is_empty));
        }
    }
}
#[tokio::test]
async fn stale_selection_rejects_the_whole_batch_and_no_two_unrelated_charts_share_a_draft() {
    let (a, t, _) = demo_with_admin().await;
    complete(&a, &t).await;
    call(&a, &t, "/api/procedures/6/complete", json!({}), 200).await;
    let q = report(&a, &t).await;
    let v = assign(&q, 1);
    assert_eq!(v["items"].as_array().unwrap().len(), 3);
    let mut stale = v.clone();
    stale["items"][2]["digest"] = json!("older-evidence");
    call(&a, &t, ASSIGN, stale, 409).await;
    let mut duplicate = v.clone();
    duplicate["items"][2] = v["items"][1].clone();
    call(&a, &t, ASSIGN, duplicate, 422).await;
    assert_eq!(state(&a, &t).await["note_drafts"], json!([]));
    let result = call(&a, &t, ASSIGN, v, 201).await;
    assert_eq!(result["drafts"].as_array().unwrap().len(), 2);
    assert_eq!(result["drafts"][0]["patient_id"], 1);
    assert_eq!(result["drafts"][1]["patient_id"], 4);
    assert_eq!(result["drafts"][1]["procedure_ids"], json!([6]));
    assert_eq!(result["drafts"][1]["appointment_id"], Value::Null);
    for body in [
        json!({"from":date_at(1),"through":date_at(-1)}),
        json!({"from":date_at(-366),"through":date_at(0)}),
        json!({"from":date_at(0),"through":date_at(0),"patient_id":1}),
    ] {
        call(&a, &t, REPORT, body, 422).await;
    }
}
#[tokio::test]
async fn a_clinician_can_select_separate_drafts_and_a_change_to_the_service_flags_its_draft() {
    let (a, t, _) = demo_with_admin().await;
    let p = call(&a, &t, REF, draft(), 201).await;
    complete(&a, &t).await;
    let q = report(&a, &t).await;
    assert_eq!(q["notes"][0]["changes"], true);
    assert_eq!(q["care"][1]["status"], "incomplete");
    call(
        &a,
        &t,
        &format!("{REF}/{}/discard", p["id"]),
        json!({"patient_id":1,"revision":1,"reason":"Draft misfiled"}),
        200,
    )
    .await;
    let mut v = assign(&report(&a, &t).await, 1);
    v["group"] = json!(false);
    let result = call(&a, &t, ASSIGN, v, 201).await;
    assert_eq!(result["drafts"].as_array().unwrap().len(), 2);
    assert!(
        !result["drafts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["appointment_id"] == 2 && d["procedure_ids"] == json!([3]))
    );
}
