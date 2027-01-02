use super::{
    implants::state,
    intake_prefill::{blank, proposal, put, sign},
    ortho::call,
    packets::{packet, read, request_forms},
    translations::{PUBLISH, retirement, select, switch, translated, updated},
    *,
};

const CREATE: &str = "/api/packets/create";
const PREPARE: &str = "/api/packets/prepare";
const PREVIEW: &str = "/api/packets/batch-preview";
const COMMIT: &str = "/api/packets/batch";
fn today() -> NaiveDate {
    Local::now().date_naive()
}

#[tokio::test]
async fn packet_languages_recheck_preferences_and_the_language_edition_before_preparing() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, first) = translated(&a, &t).await;
    call(&a, &t, CREATE, packet(&tpl), 201).await;
    let q = &read(&a, &t, today(), 200).await[0];
    let language = &q["lines"][0]["translation"];
    assert_eq!(language["id"], first["id"]);
    assert_eq!(language["title"], first["content"]["title"]);
    assert!(language.get("content").is_none());
    assert!(language.get("recorded_by").is_none());
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"language":"English"}),
    )
    .await;
    assert_eq!(s, 200);
    call(&a, &t, PREPARE, request_forms(q), 409).await;
    let fresh = &read(&a, &t, today(), 200).await[0];
    assert!(fresh["lines"][0].get("translation").is_none());
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"language":"Español"}),
    )
    .await;
    assert_eq!(s, 200);
    let current = call(&a, &t, PUBLISH, updated(&tpl, &first), 200).await;
    call(&a, &t, PREPARE, request_forms(q), 409).await;
    let q = &read(&a, &t, today(), 200).await[0];
    assert_eq!(q["lines"][0]["translation"]["id"], current["id"]);
    call(&a, &t, PREPARE, request_forms(q), 200).await;
    let prepared = &state(&a, &t).await["patient_forms"][0];
    assert_eq!(prepared["translation"]["id"], current["id"]);
    let q = &read(&a, &t, today(), 200).await[0];
    assert_eq!(q["lines"][0]["status"], "ready");
    call(
        &a,
        &t,
        &retirement(&current["id"]),
        json!({"confirm":true,"reason":"Earlier wording"}),
        200,
    )
    .await;
    let q = &read(&a, &t, today(), 200).await[0];
    assert_eq!(q["lines"][0]["status"], "language_review");
    assert_eq!(q["lines"][0]["translation"]["id"], current["id"]);
    call(
        &a,
        &t,
        &switch(prepared),
        select(prepared, Value::Null),
        200,
    )
    .await;
    let q = &read(&a, &t, today(), 200).await[0];
    assert_eq!(q["lines"][0]["status"], "ready");
    assert!(q["lines"][0].get("translation").is_none());
}

#[tokio::test]
async fn packet_languages_batch_locks_each_draft_and_rolls_back_if_any_one_changes() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, first) = translated(&a, &t).await;
    call(&a, &t, CREATE, packet(&tpl), 201).await;
    let schedule = |rows: &Value| json!({"previews":rows,"day":today()});
    let date = format!("/api/packets/due?day={}", today());
    let mut selection = schedule(&call(&a, &t, &date, Value::Null, 200).await["rows"]);
    let review = call(&a, &t, PREVIEW, selection.clone(), 200).await;
    let visits = review["preview"]["visits"].as_array().unwrap();
    assert_eq!(visits.len(), 4);
    for visit in visits {
        let doc = &visit["forms"][0];
        if visit["patient_id"] == 1 {
            assert_eq!(doc["translation"]["id"], first["id"]);
        } else {
            assert!(doc.get("translation").is_none());
        }
    }
    selection["digest"] = review["digest"].clone();
    selection["request_id"] = json!("packet-languages-test-group");
    selection["confirm"] = json!(true);
    let second = call(&a, &t, PUBLISH, updated(&tpl, &first), 200).await;
    call(&a, &t, COMMIT, selection.clone(), 409).await;
    assert_eq!(state(&a, &t).await["patient_forms"], json!([]));
    let fresh = schedule(&call(&a, &t, &date, Value::Null, 200).await["rows"]);
    let checked = call(&a, &t, PREVIEW, fresh.clone(), 200).await;
    selection["digest"] = checked["digest"].clone();
    selection["previews"] = fresh["previews"].clone();
    call(&a, &t, COMMIT, selection, 200).await;
    let saved = state(&a, &t).await;
    let all = saved["patient_forms"].as_array().unwrap();
    assert_eq!(all.len(), 4);
    for form in all {
        if form["patient_id"] == 1 {
            assert_eq!(form["translation"]["id"], second["id"]);
        } else {
            assert!(form.get("translation").is_none());
        }
    }
}

#[tokio::test]
async fn packet_languages_do_not_infer_a_change_in_contact_preference_from_a_translation_change() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, first) = translated(&a, &t).await;
    let previous = blank(&a, &t, &tpl, 1).await;
    let same = json!({"contact":"Phone","timing":"Mañana","consent":true});
    let saved = put(&a, &t, &previous, same.clone()).await;
    sign(&a, &t, &saved, 200).await;
    let mut input = updated(&tpl, &first);
    input["content"]["fields"][0]["options"][0] = json!("Por teléfono");
    let second = call(&a, &t, PUBLISH, input, 200).await;
    let f = blank(&a, &t, &tpl, 1).await;
    let doc = proposal(&a, &t, &f).await;
    assert_eq!(doc["source_translation"]["id"], first["id"]);
    assert_eq!(doc["source_wording"]["contact"]["choice"], "Teléfono");
    assert!(doc["source_wording"].get("consent").is_none());
    assert_eq!(doc["items"][0]["answer"], "Phone");
    let saved = put(&a, &t, &f, same).await;
    sign(&a, &t, &saved, 200).await;
    let check = call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/comparison?patient_id=1", f["id"]),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(check["current"]["translation"]["id"], second["id"]);
    assert_eq!(check["previous"]["translation"]["id"], first["id"]);
    assert_eq!(
        check["rows"][0]["previous"]["wording"]["choice"],
        "Teléfono"
    );
    assert_eq!(
        check["rows"][0]["current"]["wording"]["choice"],
        "Por teléfono"
    );
    assert_eq!(check["rows"][0]["change"], "same");
    assert_eq!(check["rows"][0]["current"]["value"], "Phone");
}
