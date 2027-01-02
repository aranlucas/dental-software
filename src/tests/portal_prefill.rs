use super::{
    implants::state,
    intake_prefill::{blank, correct, fixture, prior, proposal},
    ortho::call,
    portal::{act, enter},
    *,
};
const ISSUE: &str = "/api/portal/issue";
fn grant(f: &Value, proof: &Value) -> Value {
    json!({"form_id":f["id"],"digest":proof["digest"],"fields":["contact","timing","evening"],"confirm":true})
}
fn offer(f: &Value, doc: &Value) -> Value {
    json!({"patient_id":1,"show_balance":false,"form_ids":[f["id"]],"intake_prefills":[grant(f,doc)]})
}
async fn activate(a: &Router, t: &str, v: Value) -> (String, Value) {
    let pass = call(a, t, ISSUE, v, 200).await;
    assert_eq!(pass["prefill_count"], 1);
    assert!(!pass.to_string().contains("Phone"));
    enter(a, json!({"pass":pass["pass"]})).await
}
fn review(f: &Value) -> Value {
    json!({"action":"review_prior","id":f["id"]})
}
fn signed(f: &Value) -> Value {
    json!({"action":"sign","id":f["id"],"prior_fields":["contact","timing"],
       "answers":{"contact":"In person","details":"A new answer","consent":true},
       "signer_name":"New signer","acknowledged":true,"signer_role":"patient","signature_method":"typed","strokes":[]})
}
#[tokio::test]
async fn portal_prefill_is_personal_optional_and_scoped_to_the_confirmed_fields() {
    let (a, t, db) = demo_with_admin().await;
    let (tpl, source, f) = fixture(&a, &t).await;
    let other = blank(&a, &t, &tpl, 1).await;
    let doc = proposal(&a, &t, &f).await;
    let mut v = offer(&f, &doc);
    v["form_ids"] = json!([f["id"], other["id"]]);
    let (token, view) = activate(&a, &t, v).await;
    assert_eq!(
        view["forms"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["prior_available"] == true)
            .count(),
        1
    );
    for secret in [
        "Before noon",
        "Patient specific",
        "source_id",
        "prefill",
        "digest",
        "Example Signer",
    ] {
        assert!(!view.to_string().contains(secret), "{secret}");
    }
    act(&a, &token, review(&source), 422).await;
    act(&a, &token, review(&other), 422).await;
    act(&a, &token, signed(&f), 422).await;
    let preview = act(&a, &token, review(&f), 200).await;
    assert_eq!(preview["items"].as_array().unwrap().len(), 3);
    assert_eq!(preview["items"][1]["answer"], "Before noon");
    assert_eq!(preview["items"][2]["answer"], false);
    for secret in [
        "Patient specific",
        "Do not reuse",
        "Admin",
        "source_id",
        "signature",
        "strokes",
        "patient_id",
        "revision",
        "sha256",
        "digest",
        "Example Signer",
    ] {
        assert!(!preview.to_string().contains(secret), "{secret}");
    }
    let scope: String = db
        .lock()
        .unwrap()
        .query_row("SELECT scope FROM temp.patient_access", [], |r| r.get(0))
        .unwrap();
    for secret in [
        "Patient specific",
        "Before noon",
        "Do not reuse",
        "Example Signer",
    ] {
        assert!(!scope.contains(secret));
    }
    assert_eq!(state(&a, &t).await["patient_forms"][1], f);
    for reject in [
        json!(["details"]),
        json!(["timing"]),
        json!(["contact", "contact"]),
        json!([]),
        json!(["consent"]),
    ] {
        let mut v = signed(&f);
        v["prior_fields"] = reject;
        act(&a, &token, v, 422).await;
    }
    let mut forged = signed(&f);
    forged["prefill"] = json!({"via":"staff"});
    act(&a, &token, forged, 422).await;
    let result = act(&a, &token, signed(&f), 200).await;
    assert_eq!(result["signed_forms"][0]["id"], f["id"]);
    act(&a, &token, review(&f), 409).await;
    let saved = &state(&a, &t).await["patient_forms"][1];
    assert_eq!(saved["answers"], signed(&f)["answers"]);
    assert_eq!(saved["prefill"]["fields"], json!(["contact", "timing"]));
    assert_eq!(saved["prefill"]["source_id"], source["id"]);
    assert_eq!(saved["prefill"]["via"], "portal");
    assert_eq!(saved["prefill"]["applied_by"]["role"], "patient_portal");
    assert!(forms::verify(saved).is_ok());
    let copy = act(&a, &token, json!({"action":"open_form","id":f["id"]}), 200).await;
    assert!(!copy.to_string().contains("Before noon"));
    assert!(!copy.to_string().contains("source_id"));
    assert!(copy.to_string().contains("A new answer"));
}
#[tokio::test]
async fn portal_prefill_expires_after_a_correction_with_blank_signing_still_available() {
    let (a, t, _) = demo_with_admin().await;
    let (_, source, f) = fixture(&a, &t).await;
    let doc = proposal(&a, &t, &f).await;
    let (token, _) = activate(&a, &t, offer(&f, &doc)).await;
    act(&a, &token, review(&f), 200).await;
    correct(&a, &t, &source).await;
    let view = act(&a, &token, json!({"action":"refresh"}), 200).await;
    assert_eq!(view["forms"][0]["prior_available"], false);
    act(&a, &token, review(&f), 409).await;
    act(&a, &token, signed(&f), 409).await;
    assert_eq!(state(&a, &t).await["patient_forms"][1], f);
    call(&a, &t, ISSUE, offer(&f, &doc), 409).await;
    let mut value = signed(&f);
    value.as_object_mut().unwrap().remove("prior_fields");
    act(&a, &token, value, 200).await;
    let saved = &state(&a, &t).await["patient_forms"][1];
    assert_eq!(saved["status"], "final");
    assert!(saved.get("prefill").is_none());
}
#[tokio::test]
async fn portal_prefill_requires_a_matching_draft_fresh_selection_and_staff_authority() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, _, f) = fixture(&a, &t).await;
    let doc = proposal(&a, &t, &f).await;
    let input = offer(&f, &doc);
    let clinic = super::permissions::setup(&a, &t, "clinician", json!(["forms"])).await;
    call(&a, &clinic, ISSUE, input.clone(), 403).await;
    let reception = demo_staff(&a, &t, "receptionist").await;
    call(&a, &reception, ISSUE, input.clone(), 403).await;
    let mut wrong = input.clone();
    wrong["form_ids"] = json!([]);
    call(&a, &t, ISSUE, wrong, 422).await;
    for key in ["confirm", "fields", "digest"] {
        let mut missing = input.clone();
        missing["intake_prefills"][0]
            .as_object_mut()
            .unwrap()
            .remove(key);
        call(&a, &t, ISSUE, missing, 422).await;
    }
    let mut duplicate = input.clone();
    duplicate["intake_prefills"] = json!([grant(&f, &doc), grant(&f, &doc)]);
    call(&a, &t, ISSUE, duplicate, 422).await;
    let mut hidden = input.clone();
    hidden["intake_prefills"][0]["fields"] = json!(["timing"]);
    call(&a, &t, ISSUE, hidden, 422).await;
    let across = blank(&a, &t, &tpl, 4).await;
    let mut unrelated = input.clone();
    unrelated["form_ids"] = json!([across["id"]]);
    unrelated["intake_prefills"][0]["form_id"] = across["id"].clone();
    call(&a, &t, ISSUE, unrelated, 422).await;
    let (token, _) = activate(&a, &t, input.clone()).await;
    act(&a, &token, review(&f), 200).await;
    prior(&a, &t, &tpl, 1, "Later intake").await;
    act(&a, &token, review(&f), 409).await;
    call(&a, &t, ISSUE, input, 409).await;
    let pass = call(
        &a,
        &t,
        ISSUE,
        json!({"patient_id":1,"form_ids":[f["id"]],"show_balance":false}),
        200,
    )
    .await;
    let (new_token, view) = enter(&a, json!({"pass":pass["pass"]})).await;
    assert_eq!(view["forms"][0]["prior_available"], false);
    act(&a, &new_token, review(&f), 422).await;
    act(&a, &new_token, signed(&f), 422).await;
    act(&a, &token, review(&f), 401).await;
}
