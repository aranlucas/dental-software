use super::{
    implants::state,
    intake_prefill::blank,
    ortho::{call, date_at},
    portal::{act, enter},
    translations::{PUBLISH, retirement, select, switch, translated, updated, wording},
    *,
};
const ISSUE: &str = "/api/portal/issue";
fn offer(f: &Value) -> Value {
    json!({"patient_id":1,"show_balance":false,"allow_form_print":true,"form_ids":[f["id"]]})
}
async fn open(a: &Router, t: &str, f: &Value) -> (String, Value) {
    let issued = call(a, t, ISSUE, offer(f), 200).await;
    enter(a, json!({"pass":issued["pass"]})).await
}
fn language(f: &Value, id: &Value) -> Value {
    json!({"action":"form_wording","id":f["id"],"translation_id":id})
}
fn signed(f: &Value, id: &Value) -> Value {
    json!({"action":"sign","id":f["id"],"translation_id":id,"acknowledged":true,"signer_name":"Alex","signer_role":"patient","signature_method":"typed","strokes":[],"answers":{"contact":"In person","consent":true}})
}
#[tokio::test]
async fn portal_languages_are_scoped_to_the_pass_and_frozen_after_signing() {
    let (a, t, db) = demo_with_admin().await;
    let (tpl, first) = translated(&a, &t).await;
    let first_id = &first["id"];
    let f = blank(&a, &t, &tpl, 1).await;
    let other = blank(&a, &t, &tpl, 1).await;
    let wrong = blank(&a, &t, &tpl, 4).await;
    let mut stale = offer(&f);
    stale["form_languages"] = json!({});
    call(&a, &t, ISSUE, stale.clone(), 409).await;
    stale["form_languages"][f["id"].to_string()] = json!([first_id]);
    call(&a, &t, ISSUE, stale, 200).await;
    let (key, view) = open(&a, &t, &f).await;
    let card = &view["forms"][0];
    assert_eq!(card["title"], first["content"]["title"]);
    assert_eq!(card["translation_id"], *first_id);
    assert_eq!(card["translations"].as_array().unwrap().len(), 1);
    for target in [&other, &wrong] {
        act(&a, &key, language(target, first_id), 422).await;
        act(&a, &key, signed(target, first_id), 422).await;
    }
    let scope: String = db
        .lock()
        .unwrap()
        .query_row("SELECT scope FROM temp.patient_access", [], |r| r.get(0))
        .unwrap();
    assert!(!scope.contains("Bienvenido"));
    let doc = act(&a, &key, language(&f, first_id), 200).await;
    assert_eq!(
        doc["fields"][0]["option_labels"],
        first["content"]["fields"][0]["options"]
    );
    assert_eq!(doc["fields"][0]["options"], json!(["Phone", "In person"]));
    assert_eq!(doc["fields"][1]["show_if"]["values"][0], "Phone");
    let en = act(&a, &key, language(&f, &Value::Null), 200).await;
    assert_eq!(en["title"], card["original_title"]);
    assert!(en.get("language").is_none());
    for rejected in [
        json!(true),
        json!(1000000),
        json!({"id":first_id}),
        json!("es"),
    ] {
        act(&a, &key, language(&f, &rejected), 409).await;
        act(&a, &key, signed(&f, &rejected), 409).await;
    }
    let mut sign = signed(&f, first_id);
    sign.as_object_mut().unwrap().remove("translation_id");
    act(&a, &key, sign, 422).await;
    let mut wrong_choice = signed(&f, first_id);
    wrong_choice["answers"]["contact"] = json!("En persona");
    act(&a, &key, wrong_choice, 422).await;
    let mut forged = signed(&f, first_id);
    forged["translation"] = first.clone();
    act(&a, &key, forged, 422).await;
    let result = act(&a, &key, signed(&f, first_id), 200).await;
    assert_eq!(result["signed_forms"][0]["title"], card["title"]);
    let saved = &state(&a, &t).await["patient_forms"][0];
    assert_eq!(saved["answers"]["contact"], "In person");
    assert_eq!(saved["translation"], f["translation"]);
    assert!(forms::verify(saved).is_ok());
    call(
        &a,
        &t,
        &retirement(first_id),
        json!({"confirm":true,"reason":"Updated template"}),
        200,
    )
    .await;
    act(&a, &key, language(&f, first_id), 409).await;
    for name in ["open_form", "print_form"] {
        let copy = act(&a, &key, json!({"action":name,"id":f["id"]}), 200).await;
        assert_eq!(copy["title"], card["title"]);
        assert_eq!(copy["language"], "es");
        assert_eq!(
            copy["answers"][0],
            json!({"label":"Forma de contacto","value":"En persona"})
        );
        assert!(!copy.to_string().contains("Mejor hora"));
        for obj in [&copy, card, &doc] {
            for hidden in [
                "sha256",
                "alias",
                "Practice Admin",
                "recorded_by",
                "request_id",
                "patient_id",
                "revision",
                "version_id",
                "Spanish",
                "digest",
            ] {
                assert!(!obj.to_string().contains(hidden), "{hidden}");
            }
        }
    }
}

#[tokio::test]
async fn portal_languages_exclude_superseded_and_future_editions_and_allow_original_wording() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, first) = translated(&a, &t).await;
    let draft = blank(&a, &t, &tpl, 1).await;
    let untouched = call(&a, &t, &switch(&draft), select(&draft, Value::Null), 200).await;
    let (key, _) = open(&a, &t, &untouched).await;
    let id = &first["id"];
    act(&a, &key, language(&untouched, id), 200).await;
    let next = call(&a, &t, PUBLISH, updated(&tpl, &first), 200).await;
    for choice in [id, &next["id"]] {
        act(&a, &key, language(&untouched, choice), 409).await;
        act(&a, &key, signed(&untouched, choice), 409).await;
    }
    let view = act(&a, &key, json!({"action":"refresh"}), 200).await;
    assert!(view["forms"][0].get("translations").is_none());
    act(&a, &key, signed(&untouched, &Value::Null), 200).await;
    let saved = &state(&a, &t).await["patient_forms"][0];
    assert!(saved.get("translation").is_none());
    let draft = blank(&a, &t, &tpl, 1).await;
    let (key, _) = open(&a, &t, &draft).await;
    act(&a, &key, signed(&draft, &Value::Null), 200).await;
    let copy = act(
        &a,
        &key,
        json!({"action":"open_form","id":draft["id"]}),
        200,
    )
    .await;
    assert_eq!(copy["title"], draft["template_snapshot"]["title"]);
    assert_eq!(copy["answers"][0]["value"], "In person");
    assert!(copy.get("language").is_none());
    let draft = blank(&a, &t, &tpl, 1).await;
    let (key, _) = open(&a, &t, &draft).await;
    call(
        &a,
        &t,
        &retirement(&next["id"]),
        json!({"reason":"Replaced wording","confirm":true}),
        200,
    )
    .await;
    call(&a, &t, ISSUE, offer(&draft), 409).await;
    let view = act(&a, &key, json!({"action":"refresh"}), 200).await;
    assert_eq!(view["forms"], json!([]));
    act(&a, &key, language(&draft, &Value::Null), 409).await;
    act(&a, &key, signed(&draft, &next["id"]), 409).await;
}

#[tokio::test]
async fn portal_languages_require_the_right_version_and_keep_procedure_scope() {
    let (a, t, _) = demo_with_admin().await;
    let (_, other) = translated(&a, &t).await;
    let tpl = call(
        &a,
        &t,
        "/api/form-templates/create",
        json!({"kind":"consent","title":"Review services","body":"Fictional","fields":[]}),
        201,
    )
    .await;
    let mut data = wording(&tpl);
    data["request_id"] = json!("consent-translation-111");
    data["content"] = json!({"title":"Consentimiento","body":"Ejemplo ficticio","fields":[]});
    let w = call(&a, &t, PUBLISH, data, 200).await;
    let selection = json!({"patient_id":1,"template_id":tpl["id"],"sign_by":date_at(1),"procedure_ids":[3],"witness_required":true});
    let shown = call(&a, &t, "/api/consents/preview", selection.clone(), 200).await;
    let f=call(&a,&t,"/api/consents/prepare",json!({"selection":selection,"digest":shown["digest"],"confirm":true,"request_id":"consent-portal-language-1"}),200).await;
    let (key, view) = open(&a, &t, &f).await;
    assert_eq!(
        view["forms"][0]["translations"].as_array().unwrap().len(),
        1
    );
    let mut sign = signed(&f, &other["id"]);
    sign["answers"] = json!({});
    act(&a, &key, sign.clone(), 409).await;
    sign["translation_id"] = w["id"].clone();
    act(&a, &key, sign, 200).await;
    let copy = act(&a, &key, json!({"action":"open_form","id":f["id"]}), 200).await;
    assert_eq!(copy["title"], "Consentimiento");
    assert_eq!(copy["consent"], view["forms"][0]["consent"]);
    assert_eq!(copy["consent"]["services"][0]["code"], "DEMO-EXAM");
    assert!(copy["consent"]["services"][0].get("id").is_none());
}
