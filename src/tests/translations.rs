use super::{implants::state, intake_prefill as intake, ortho::call, *};
pub(super) const PUBLISH: &str = "/api/translations/publish";
pub(super) fn wording(t: &Value) -> Value {
    json!({"version_id":t["current_version_id"],"language":"es","name":"Español","alias":"Spanish","last_id":null,"confirm":true,"request_id":"translate-intake-first-001",
        "content":{"title":"Bienvenido de nuevo","body":"Revise la información actual.","fields":[
         {"key":"contact","label":"Forma de contacto","options":["Teléfono","En persona"]},
         {"key":"timing","label":"Mejor hora","options":[]},
         {"key":"evening","label":"Se puede llamar tarde","options":[]},
         {"key":"details","label":"Otras preguntas","options":[]},
         {"key":"consent","label":"Confirmo","options":[]},
         {"key":"reason","label":"Sobre esta declaración","options":[]}]}})
}
pub(super) async fn translated(a: &Router, t: &str) -> (Value, Value) {
    let template = call(a, t, "/api/form-templates/create", intake::schema(), 201).await;
    let published = call(a, t, PUBLISH, wording(&template), 200).await;
    let (s, _) = authenticated_request(
        a,
        t,
        "PUT",
        "/api/patients/1",
        json!({"language":"Spanish"}),
    )
    .await;
    assert_eq!(s, 200);
    (template, published)
}
pub(super) fn updated(t: &Value, old: &Value) -> Value {
    let mut v = wording(t);
    v["last_id"] = old["id"].clone();
    v["request_id"] = json!("translate-replace-test-99");
    v["content"]["title"] = json!("Formulario para pacientes");
    v
}
pub(super) fn retirement(id: &Value) -> String {
    format!("/api/translations/{id}/retire")
}
pub(super) fn switch(f: &Value) -> String {
    format!("/api/translations/{}/use", f["id"])
}
pub(super) fn select(f: &Value, id: Value) -> Value {
    json!({"patient_id":f["patient_id"],"revision":f["revision"],"translation_id":id,"confirm":true,"clear_answers":false})
}
#[tokio::test]
async fn translations_require_review_of_every_matching_field_and_option_under_admin_control() {
    let (a, t, _) = demo_with_admin().await;
    let template = call(&a, &t, "/api/form-templates/create", intake::schema(), 201).await;
    let doc = wording(&template);
    let billing = demo_staff(&a, &t, "billing").await;
    call(&a, &billing, PUBLISH, doc.clone(), 403).await;
    for role in ["clinician", "read_only", "receptionist"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, PUBLISH, doc.clone(), 403).await;
    }
    for (path, replacement) in [
        ("/language", json!("Spanish")),
        ("/language", json!("es*")),
        ("/name", json!("")),
        ("/content/title", json!("   ")),
        ("/content/body", json!("")),
        ("/content/fields", json!([])),
        ("/content/fields/1/key", json!("contact")),
        ("/content/fields/2/options", json!(["Different"])),
        ("/content/fields/0/options", json!(["Teléfono"])),
        ("/content/fields/0/options", json!(["Teléfono", "TELÉFONO"])),
        ("/content/fields/0/label", json!("")),
        ("/confirm", json!(false)),
    ] {
        let mut invalid = doc.clone();
        *invalid.pointer_mut(path).unwrap() = replacement;
        call(&a, &t, PUBLISH, invalid, 422).await;
    }
    let mut invalid = doc.clone();
    invalid["content"]["fields"][2]["required"] = json!(true);
    call(&a, &t, PUBLISH, invalid, 422).await;
    let first = call(&a, &t, PUBLISH, doc.clone(), 200).await;
    assert_eq!(call(&a, &t, PUBLISH, doc.clone(), 200).await, first);
    let mut second = doc.clone();
    second["request_id"] = json!("again-translation-1234");
    call(&a, &t, PUBLISH, second.clone(), 409).await;
    second["language"] = json!("es-ES");
    call(&a, &t, PUBLISH, second, 409).await;
    let third = updated(&template, &first);
    let new = call(&a, &t, PUBLISH, third, 200).await;
    assert_eq!(new["edition"], 2);
    call(
        &a,
        &t,
        &retirement(&first["id"]),
        json!({"reason":"Unused","confirm":true}),
        409,
    )
    .await;
    assert_eq!(state(&a, &billing).await["form_translations"], json!([]));
}
#[tokio::test]
async fn translations_sign_original_choices_and_freeze_the_wording_across_retirement_and_correction()
 {
    let (a, t, _) = demo_with_admin().await;
    let (template, first) = translated(&a, &t).await;
    let f = intake::blank(&a, &t, &template, 1).await;
    assert_eq!(f["translation"]["id"], first["id"]);
    assert_eq!(f["translation"]["content"], first["content"]);
    assert!(f["translation"].get("recorded_by").is_none());
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/patient-forms/{}", f["id"]),
        json!({"revision":1,"answers":{"contact":"Teléfono"}}),
    )
    .await;
    assert_eq!(s, 422);
    let f = intake::put(
        &a,
        &t,
        &f,
        json!({"contact":"Phone","timing":"Mañana","consent":true}),
    )
    .await;
    let signed = intake::sign(&a, &t, &f, 200).await;
    assert!(forms::verify(&signed).is_ok());
    let mut tampered = signed.clone();
    tampered["translation"]["content"]["fields"][0]["options"][0] = json!("Correo");
    assert!(forms::verify(&tampered).is_err());
    call(
        &a,
        &t,
        &retirement(&first["id"]),
        json!({"reason":"Use another edition","confirm":true}),
        200,
    )
    .await;
    assert!(
        intake::blank(&a, &t, &template, 1)
            .await
            .get("translation")
            .is_none()
    );
    let correction = call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/correct", signed["id"]),
        json!({"revision":signed["revision"],"reason":"Correct one response."}),
        201,
    )
    .await;
    assert_eq!(correction["translation"], signed["translation"]);
    call(
        &a,
        &t,
        &switch(&correction),
        select(&correction, Value::Null),
        409,
    )
    .await;
    let corrected = intake::put(
        &a,
        &t,
        &correction,
        json!({"contact":"In person","consent":true}),
    )
    .await;
    let fixed = intake::sign(&a, &t, &corrected, 200).await;
    assert_eq!(fixed["translation"], signed["translation"]);
    assert_eq!(state(&a, &t).await["patient_forms"][0], signed);
}
#[tokio::test]
async fn translations_reject_replaced_drafts_and_require_consent_to_clear_saved_answers() {
    let (a, t, _) = demo_with_admin().await;
    let (templ, first) = translated(&a, &t).await;
    let staff = demo_staff(&a, &t, "clinician").await;
    let f = intake::blank(&a, &staff, &templ, 1).await;
    let original = intake::put(&a, &staff, &f, json!({"contact":"Phone","consent":true})).await;
    let new = call(&a, &t, PUBLISH, updated(&templ, &first), 200).await;
    intake::sign(&a, &staff, &original, 409).await;
    let (s, _) = authenticated_request(
        &a,
        &staff,
        "PUT",
        &format!("/api/patient-forms/{}", original["id"]),
        json!({"revision":original["revision"],"answers":{}}),
    )
    .await;
    assert_eq!(s, 409);
    let u = switch(&f);
    let mut change = select(&original, new["id"].clone());
    call(&a, &staff, &u, change.clone(), 422).await;
    change["clear_answers"] = json!(true);
    let mut wrong = change.clone();
    wrong["patient_id"] = json!(4);
    call(&a, &staff, &u, wrong, 422).await;
    let other = call(&a, &t, "/api/form-templates/create", intake::schema(), 201).await;
    let mut x = wording(&other);
    x["request_id"] = json!("translation-unrelated-011");
    let unrelated = call(&a, &t, PUBLISH, x, 200).await;
    let mut wrong = change.clone();
    wrong["translation_id"] = unrelated["id"].clone();
    call(&a, &staff, &u, wrong, 409).await;
    assert_eq!(state(&a, &t).await["patient_forms"][0], original);
    let changed = call(&a, &staff, &u, change.clone(), 200).await;
    assert_eq!(changed["revision"], 3);
    assert_eq!(changed["answers"], json!({}));
    assert_eq!(changed["translation"]["edition"], 2);
    call(&a, &staff, &u, change, 409).await;
    call(&a, &staff, &u, select(&changed, first["id"].clone()), 409).await;
    let original = call(&a, &staff, &u, select(&changed, Value::Null), 200).await;
    assert!(original.get("translation").is_none());
    let saved = intake::put(
        &a,
        &staff,
        &original,
        json!({"contact":"In person","consent":true}),
    )
    .await;
    let signed = intake::sign(&a, &staff, &saved, 200).await;
    call(&a, &staff, &u, select(&signed, new["id"].clone()), 409).await;
}
#[tokio::test]
async fn translations_match_patient_language_but_never_carry_over_to_a_changed_template_version() {
    let (a, t, _) = demo_with_admin().await;
    let (templ, first) = translated(&a, &t).await;
    for (language, yes) in [
        ("Español", true),
        ("es", true),
        ("ESPAÑOL", true),
        ("spanish", true),
        ("PortugUês", false),
        ("Spanish or English", false),
    ] {
        let (s, _) = authenticated_request(
            &a,
            &t,
            "PUT",
            "/api/patients/4",
            json!({"language":language}),
        )
        .await;
        assert_eq!(s, 200);
        let f = intake::blank(&a, &t, &templ, 4).await;
        assert_eq!(f["translation"]["id"] == first["id"], yes);
    }
    let mut schema = intake::schema();
    schema["revision"] = templ["revision"].clone();
    schema["fields"][0]["label"] = json!("New question");
    call(
        &a,
        &t,
        &format!("/api/form-templates/{}/versions", templ["id"]),
        schema,
        200,
    )
    .await;
    call(&a, &t, PUBLISH, updated(&templ, &first), 409).await;
    let form = intake::blank(&a, &t, &templ, 1).await;
    assert!(form.get("translation").is_none());
    call(
        &a,
        &t,
        &switch(&form),
        select(&form, first["id"].clone()),
        409,
    )
    .await;
}
