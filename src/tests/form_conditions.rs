use super::{
    ortho::call,
    portal::{act, enter},
    *,
};
const CREATE: &str = "/api/form-templates/create";
fn spec() -> Value {
    json!({"title":"Conditional questionnaire","kind":"intake","body":"Example intake","fields":[
    {"key":"preference","type":"select","label":"Preference","options":["Call","Text","No follow-up"],"required":true,"private_metadata":"Example private draft comment"},
    {"key":"evening","type":"checkbox","label":"After five","required":false,"show_if":{"field":"preference","values":["Call","Text"]}},
    {"key":"morning","type":"text","label":"Morning details","required":true,"show_if":{"field":"evening","values":[false]}},
    {"key":"date","type":"date","label":"Evening date","required":true,"show_if":{"field":"evening","values":[true]}}
    ]})
}
async fn draft(a: &Router, t: &str, template: &Value) -> Value {
    call(
        a,
        t,
        "/api/patient-forms/create",
        json!({"patient_id":1,"template_id":template["id"]}),
        201,
    )
    .await
}
async fn update(a: &Router, t: &str, f: &Value, answers: Value, status: u16) -> Value {
    let (s, v) = authenticated_request(
        a,
        t,
        "PUT",
        &format!("/api/patient-forms/{}", f["id"]),
        json!({"answers":answers,"revision":f["revision"]}),
    )
    .await;
    assert_eq!(s, status, "{v}");
    v
}
async fn finalize(a: &Router, t: &str, f: &Value, status: u16) -> Value {
    call(a,t,&format!("/api/patient-forms/{}/finalize",f["id"]),json!({"revision":f["revision"],"signer_role":"patient","signer_name":"Example Patient","signature_method":"typed","strokes":[],"acknowledged":true}),status).await
}
#[tokio::test]
async fn templates_accept_only_reachable_answers_on_earlier_questions() {
    let (a, t, _) = demo_with_admin().await;
    for rule in [
        json!(false),
        json!({}),
        json!({"field":"preference","values":[]}),
        json!({"field":"preference","values":["Call","Call"]}),
        json!({"field":"preference","values":["Fax"]}),
        json!({"field":"evening","values":[true]}),
        json!({"field":"date","values":["Today"]}),
        json!({"field":"preference","values":["Call"],"extra":"no"}),
    ] {
        let mut bad = spec();
        bad["fields"][1]["show_if"] = rule;
        call(&a, &t, CREATE, bad, 422).await;
    }
    for rule in [
        json!({"field":"evening","values":["false"]}),
        json!({"field":"evening","values":[false,true]}),
        json!({"field":"morning","values":["Today"]}),
    ] {
        let mut bad = spec();
        bad["fields"][3]["show_if"] = rule;
        call(&a, &t, CREATE, bad, 422).await;
    }
    let mut unreachable = spec();
    unreachable["fields"][1]["required"] = json!(true);
    call(&a, &t, CREATE, unreachable, 422).await;
    let tpl = call(&a, &t, CREATE, spec(), 201).await;
    let f = draft(&a, &t, &tpl).await;
    assert_eq!(f["template_snapshot"]["conditions_version"], 1);
}
#[tokio::test]
async fn staff_drafts_and_corrections_use_the_original_answer_rules_and_reject_hidden_data() {
    let (a, t, _) = demo_with_admin().await;
    let tpl = call(&a, &t, CREATE, spec(), 201).await;
    let f = draft(&a, &t, &tpl).await;
    let mut changed = spec();
    changed["revision"] = json!(1);
    changed["fields"][1]["show_if"]["values"] = json!(["No follow-up"]);
    call(
        &a,
        &t,
        &format!("/api/form-templates/{}/versions", tpl["id"]),
        changed,
        200,
    )
    .await;
    for answers in [
        json!({"morning":"Wrong branch"}),
        json!({"preference":"No follow-up","evening":false}),
        json!({"preference":"Call","evening":false,"date":"2026-10-10"}),
    ] {
        update(&a, &t, &f, answers, 422).await;
    }
    let incomplete = update(
        &a,
        &t,
        &f,
        json!({"preference":"Text","evening":false}),
        200,
    )
    .await;
    finalize(&a, &t, &incomplete, 422).await;
    let done = update(
        &a,
        &t,
        &incomplete,
        json!({"preference":"Text","evening":false,"morning":"8am"}),
        200,
    )
    .await;
    let signed = finalize(&a, &t, &done, 200).await;
    let corrected = call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/correct", signed["id"]),
        json!({"revision":signed["revision"],"reason":"Changed response"}),
        201,
    )
    .await;
    let revised = update(
        &a,
        &t,
        &corrected,
        json!({"preference":"No follow-up"}),
        200,
    )
    .await;
    let second = finalize(&a, &t, &revised, 200).await;
    assert_eq!(second["correction"]["source_sha256"], signed["sha256"]);
    assert!(forms::verify(&signed).is_ok() && forms::verify(&second).is_ok());
}

#[tokio::test]
async fn kiosk_cannot_inject_hidden_answers_and_signed_copy_contains_only_shown_questions() {
    let (a, t, _) = demo_with_admin().await;
    let tpl = call(&a, &t, CREATE, spec(), 201).await;
    let f = draft(&a, &t, &tpl).await;
    let issued = call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[f["id"]],"show_balance":false}),
        200,
    )
    .await;
    let (token, view) = enter(&a, json!({"pass":issued["pass"]})).await;
    assert!(!view.to_string().contains("private_metadata"));
    assert_eq!(
        view["forms"][0]["fields"][2]["show_if"],
        spec()["fields"][2]["show_if"]
    );
    let mut sign = json!({"action":"sign","id":f["id"],"signer_role":"patient","signer_name":"Example Patient","signature_method":"typed","acknowledged":true,"strokes":[]});
    for answers in [
        json!({"preference":"Call"}),
        json!({"preference":"Call","evening":true}),
        json!({"preference":"No follow-up","morning":"hidden"}),
    ] {
        sign["answers"] = answers;
        act(&a, &token, sign.clone(), 422).await;
    }
    sign["answers"] = json!({"preference":"Call","evening":true,"date":"2027-10-10"});
    act(&a, &token, sign, 200).await;
    let copy = act(&a, &token, json!({"action":"open_form","id":f["id"]}), 200).await;
    assert_eq!(copy["answers"].as_array().unwrap().len(), 3);
    assert_eq!(copy["answers"][2]["label"], "Evening date");
    assert!(!copy.to_string().contains("Morning details"));
}

#[test]
fn older_form_metadata_never_reinterprets_a_signed_snapshot() {
    let snapshot = spec();
    let empty = forms::conditions::visible(&snapshot, &json!({}))
        .ok()
        .unwrap();
    assert_eq!(empty.len(), 4);
    let public = forms::conditions::public_fields(&snapshot).ok().unwrap();
    assert!(public[1].get("show_if").is_none());
}
