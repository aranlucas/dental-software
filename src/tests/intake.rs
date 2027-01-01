use super::*;

async fn call(app: &Router, t: &str, path: &str, input: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, input).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
async fn state(app: &Router, t: &str) -> Value {
    let (s, out) = authenticated_request(app, t, "GET", "/api/state", Value::Null).await;
    assert_eq!(s, 200);
    out
}
async fn release(app: &Router, t: &str, contact: bool, health: bool, status: u16) -> Value {
    call(app,t,"/api/portal/issue",json!({"patient_id":1,"form_ids":[],"show_balance":false,"contact_review":contact,"collect_health":health}),status).await
}
async fn enter(app: &Router, credentials: Value) -> (String, Value) {
    let (s, out) = request(
        app,
        "POST",
        "/api/portal/enter",
        json!({"pass":credentials["pass"]}),
    )
    .await;
    assert_eq!(s, 200);
    (out["token"].as_str().unwrap().into(), out["view"].clone())
}
fn proposal(action: &str, values: Value) -> Value {
    json!({"action":action,"values":values,"signer":"Alex Rivera","signer_role":"patient","attest":true})
}
const ACTION: &str = "/api/portal/action";
#[tokio::test]
async fn restricted_disclosure_one_submission_and_immediate_text_withdrawal() {
    let (app, t, _) = demo_with_admin().await;
    let front = demo_staff(&app, &t, "receptionist").await;
    release(&app, &front, false, true, 403).await;
    let (code, view) = enter(&app, release(&app, &front, false, false, 200).await).await;
    assert!(view["intake"]["contact"].is_null());
    let proposed = proposal(
        "contact_review",
        json!({"phone":"555-0188","email":"update@example.test","consent_text":"no"}),
    );
    call(&app, &code, ACTION, proposed.clone(), 409).await;
    let (code, view) = enter(&app, release(&app, &front, true, false, 200).await).await;
    let old = &view["intake"]["contact"];
    assert!(old["email"].is_string());
    for key in [
        "dob",
        "status",
        "guarantor_id",
        "medical_alerts",
        "notes",
        "primary_provider",
    ] {
        assert!(old.get(key).is_none());
        let mut bad = proposed.clone();
        bad["values"][key] = json!("forged");
        call(&app, &code, ACTION, bad, 422).await;
    }
    let out = call(&app, &code, ACTION, proposed.clone(), 200).await;
    assert!(out["intake"]["contact"].is_null());
    assert_eq!(out["intake"]["contact_sent"], true);
    assert!(!out.to_string().contains("update@example.test"));
    call(&app, &code, ACTION, proposed, 409).await;
    release(&app, &front, true, false, 409).await;
    let s = state(&app, &front).await;
    let p = &s["patients"][0];
    assert_eq!(p["phone"], old["phone"]);
    assert_eq!(p["consent_text"], "no");
    let item = &s["contact_intakes"][0];
    let url = format!("/api/intake/contacts/{}/review", item["id"]);
    let mut review = json!({"patient_id":1,"revision":1,"attest":true,"fields":["phone"],"reason":"Email unverified","expected":old});
    call(&app, &front, &url, review.clone(), 409).await;
    review["expected"]["consent_text"] = json!("no");
    let mut wrong = review.clone();
    wrong["fields"] = json!(["consent_text"]);
    call(&app, &front, &url, wrong, 422).await;
    let finished = call(&app, &front, &url, review.clone(), 200).await;
    assert_eq!(finished["status"], "partial");
    call(&app, &front, &url, review, 409).await;
    let p = &state(&app, &t).await["patients"][0];
    assert_eq!(p["phone"], "555-0188");
    assert_eq!(p["email"], old["email"]);
}
#[tokio::test]
async fn conflicting_changes_must_be_seen_and_accepted_by_staff() {
    let (app, t, _) = demo_with_admin().await;
    let (pass, view) = enter(&app, release(&app, &t, true, false, 200).await).await;
    let p = proposal(
        "contact_review",
        json!({"city":"Demo Town","phone":"555-0100"}),
    );
    call(&app, &pass, ACTION, p, 200).await;
    let s = state(&app, &t).await;
    let id = s["contact_intakes"][0]["id"].clone();
    let path = format!("/api/intake/contacts/{id}/review");
    let mut input = json!({"patient_id":1,"revision":1,"expected":view["intake"]["contact"],"fields":["city","phone"],"attest":true});
    assert_eq!(
        authenticated_request(
            &app,
            &t,
            "PUT",
            "/api/patients/1",
            json!({"city":"Office edit"})
        )
        .await
        .0,
        200
    );
    call(&app, &t, &path, input.clone(), 409).await;
    input["expected"]["city"] = json!("Office edit");
    call(&app, &t, &path, input.clone(), 409).await;
    for role in ["billing", "read_only"] {
        let u = demo_staff(&app, &t, role).await;
        call(&app, &u, &path, input.clone(), 403).await;
    }
    input["resolve_conflicts"] = json!(true);
    call(&app, &t, &path, input, 200).await;
    let p = &state(&app, &t).await["patients"][0];
    assert_eq!(p["city"], "Demo Town");
    assert_eq!(p["phone"], "555-0100");
    let (pass, _) = enter(&app, release(&app, &t, true, false, 200).await).await;
    authenticated_request(
        &app,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"city":"New office edit"}),
    )
    .await;
    let refreshed = call(&app, &pass, ACTION, json!({"action":"refresh"}), 200).await;
    assert!(refreshed["intake"]["contact"].is_null());
    assert_eq!(refreshed["intake"]["outdated"], true);
}
#[tokio::test]
async fn patient_health_declarations_need_independent_current_clinical_review() {
    let (app, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    let (pass, view) = enter(&app, release(&app, &clinician, false, true, 200).await).await;
    assert_eq!(view["intake"]["health"], true);
    assert!(view["intake"]["contact"].is_null());
    let mut proposed = proposal(
        "health_intake",
        json!({"allergies":"Report only","conditions":"Fictional patient history","medications":"Example medication","concerns":"At this visit"}),
    );
    proposed["signer_role"] = json!("representative");
    call(&app, &pass, ACTION, proposed.clone(), 422).await;
    proposed["relationship"] = json!("Guardian");
    let out = call(&app, &pass, ACTION, proposed.clone(), 200).await;
    assert!(!out.to_string().contains("Example medication"));
    call(&app, &pass, ACTION, proposed, 409).await;
    let current = state(&app, &t).await;
    assert_eq!(current["health_reviews"], json!([]));
    let id = &current["health_intakes"][0]["id"];
    let url = format!("/api/care/intake/{id}/review");
    let mut review = json!({"patient_id":1,"revision":1,"status":"reviewed","attest":true,"reason":"Reviewed examples","health_review_id":null,"allergies":"Reviewed report","conditions":"Reviewed conditions","medications":"Reviewed list"});
    for role in ["receptionist", "billing", "read_only"] {
        let staff = demo_staff(&app, &t, role).await;
        call(&app, &staff, &url, review.clone(), 403).await;
        assert_eq!(
            state(&app, &staff)
                .await
                .to_string()
                .contains("Fictional patient history"),
            role == "read_only"
        );
    }
    let earlier=call(&app,&t,"/api/care/health",json!({"patient_id":1,"health_review_id":null,"reviewed_on":Local::now().date_naive(),"allergies":"Prior","conditions":"Prior","medications":"Prior"}),201).await;
    call(&app, &t, &url, review.clone(), 409).await;
    review["health_review_id"] = earlier["id"].clone();
    let item = call(&app, &clinician, &url, review, 200).await;
    let latest = &state(&app, &t).await["health_reviews"][1];
    assert_eq!(item["health_review_id"], latest["id"]);
    assert_eq!(&latest["intake_id"], id);
    assert_eq!(latest["allergies"], "Reviewed report");
    assert_eq!(latest["recorded_by"]["role"], "clinician");
}
