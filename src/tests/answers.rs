use super::*;

const SAVE: &str = "/api/answer-maps";
const SEND: &str = "/api/care/answers";
async fn post(app: &Router, t: &str, url: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", url, v).await;
    assert_eq!(s, status, "{url} {out}");
    out
}
async fn state(app: &Router, t: &str) -> Value {
    authenticated_request(app, t, "GET", "/api/state", Value::Null)
        .await
        .1
}
fn mapping(id: &Value) -> Value {
    json!({"version_id":id,"links":{"phone":"cell","email":"email","allergies":"reactions","conditions":"problems","medications":"meds"},"confirm":true})
}
fn submission(form: &Value, map: &Value) -> Value {
    json!({"patient_id":1,"form_id":form["id"],"mapping_id":map["id"],"revision":form["revision"],"contact":true,"health":true,"confirm":true})
}
async fn setup(app: &Router, t: &str, meds: &str) -> (Value, Value) {
    let fields = ["cell", "reactions", "problems", "meds", "email"]
        .map(|k| json!({"key":k,"type":"text","required":false,"label":k}));
    let root = post(
        app,
        t,
        "/api/form-templates/create",
        json!({"title":"Patient questionnaire","body":"Review","kind":"intake","fields":fields}),
        201,
    )
    .await;
    let draft = post(
        app,
        t,
        "/api/patient-forms/create",
        json!({"template_id":root["id"],"patient_id":1}),
        201,
    )
    .await;
    let id = &draft["id"];
    let (s,saved)=authenticated_request(app,t,"PUT",&format!("/api/patient-forms/{id}"),json!({"revision":1,"answers":{"cell":"555-0160","email":"","meds":meds,"reactions":"Example allergy","problems":"Example condition"}})).await;
    assert_eq!(s, 200);
    let signed=post(app,t,&format!("/api/patient-forms/{id}/finalize"),json!({"revision":saved["revision"],"signature_method":"typed","signer_name":"Taylor Representative","signer_role":"guardian","guardian_relationship":"Parent","acknowledged":true,"strokes":[]}),200).await;
    (root, signed)
}

#[tokio::test]
async fn intake_mapping_checks_staff_rights_destinations_and_source_version() {
    let (app, t, _) = demo_with_admin().await;
    let (root, form) = setup(&app, &t, "Example med").await;
    let doctor = demo_staff(&app, &t, "clinician").await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let setup = mapping(&root["current_version_id"]);
    post(&app, &doctor, SAVE, setup.clone(), 403).await;
    for links in [
        json!({"consent_text":"cell"}),
        json!({"phone":"cell","city":"cell"}),
        json!({"allergies":"reactions"}),
        json!({"address":"unmapped"}),
    ] {
        post(
            &app,
            &t,
            SAVE,
            json!({"version_id":root["current_version_id"],"links":links,"confirm":true}),
            422,
        )
        .await;
    }
    let linked = post(&app, &t, SAVE, setup.clone(), 201).await;
    post(&app, &t, SAVE, setup, 409).await;
    let mut send = submission(&form, &linked);
    post(&app, &desk, SEND, send.clone(), 403).await;
    send["patient_id"] = json!(4);
    post(&app, &doctor, SEND, send.clone(), 422).await;
    send["patient_id"] = json!(1);
    let mut tampered = send.clone();
    tampered["values"] = json!({"cell":"999"});
    post(&app, &doctor, SEND, tampered, 422).await;
    post(&app, &doctor, SEND, send.clone(), 200).await;
    post(&app, &doctor, SEND, send, 409).await;
    let view = state(&app, &desk).await;
    assert_eq!(view["intake_mappings"], json!([]));
    assert_eq!(view["health_intakes"], json!([]));
    assert!(!view.to_string().contains("Example allergy"));
    let item = &view["contact_intakes"][0];
    assert_eq!(item["changes"], json!({"phone":"555-0160"}));
    assert_ne!(view["patients"][0]["phone"], "555-0160");
    assert_eq!(item["source"]["form_id"], form["id"]);
    let clinic = state(&app, &doctor).await;
    assert_eq!(
        clinic["health_intakes"][0]["signer"]["relationship"],
        "Parent"
    );
    assert_eq!(
        clinic["health_intakes"][0]["report"]["medications"],
        "Example med"
    );
    assert_eq!(clinic["patient_forms"][0], form);
    assert_eq!(clinic["health_reviews"], json!([]));
}

#[tokio::test]
async fn incomplete_health_responses_rollback_both_sections_and_retired_maps_cannot_send() {
    let (app, t, _) = demo_with_admin().await;
    let (root, form) = setup(&app, &t, "").await;
    let map = post(&app, &t, SAVE, mapping(&root["current_version_id"]), 201).await;
    let mut v = submission(&form, &map);
    post(&app, &t, SEND, v.clone(), 422).await;
    let data = state(&app, &t).await;
    assert_eq!(data["contact_intakes"], json!([]));
    v["health"] = json!(false);
    post(
        &app,
        &t,
        &format!("/api/answer-maps/{}/retire", map["id"]),
        json!({"revision":1,"reason":"Incorrect links"}),
        200,
    )
    .await;
    post(&app, &t, SEND, v, 409).await;
}

#[tokio::test]
async fn starting_a_form_correction_invalidates_pending_updates_but_allows_decline() {
    let (app, t, _) = demo_with_admin().await;
    let (root, form) = setup(&app, &t, "Example med").await;
    let map = post(&app, &t, SAVE, mapping(&root["current_version_id"]), 201).await;
    let input = submission(&form, &map);
    post(&app, &t, SEND, input.clone(), 200).await;
    post(
        &app,
        &t,
        &format!("/api/patient-forms/{}/correct", form["id"]),
        json!({"revision":form["revision"],"reason":"Update form"}),
        201,
    )
    .await;
    post(&app, &t, SEND, input, 409).await;
    let view = state(&app, &t).await;
    let contact = &view["contact_intakes"][0];
    let url = format!("/api/intake/contacts/{}/review", contact["id"]);
    let mut update = json!({"patient_id":1,"revision":1,"attest":true,"expected":contact["before"],"fields":["phone"],"reason":"Corrected"});
    post(&app, &t, &url, update.clone(), 409).await;
    update["fields"] = json!([]);
    assert_eq!(
        post(&app, &t, &url, update, 200).await["status"],
        "declined"
    );
    let url = format!(
        "/api/care/intake/{}/review",
        view["health_intakes"][0]["id"]
    );
    let mut update = json!({"patient_id":1,"revision":1,"attest":true,"status":"reviewed","reason":"Correction started"});
    post(&app, &t, &url, update.clone(), 409).await;
    update["status"] = json!("declined");
    assert_eq!(
        post(&app, &t, &url, update, 200).await["status"],
        "declined"
    );
}
