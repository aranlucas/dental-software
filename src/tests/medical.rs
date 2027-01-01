use super::*;

const ENTRY: &str = "/api/care/medical-items";
const REVIEW: &str = "/api/care/list-reviews";
const TERMS: &str = "/api/medical/terms";
async fn post(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
async fn get(app: &Router, t: &str, path: &str, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "GET", path, Value::Null).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
fn entry() -> Value {
    json!({"patient_id":1,"category":"allergy","title":"Example compound","body":"Reported by patient","reaction":"Example reaction","severity":"Unknown","status":"active","flag":true,"source":"Patient","attest":true})
}
fn review(ids: Value) -> Value {
    json!({"patient_id":1,"medical_snapshot":{"entry_ids":ids,"review_id":null},"notes":"Compared with paper report","attest":true,"findings":{"medication":"unknown","condition":"none reported","allergy":"reviewed"}})
}

#[tokio::test]
async fn chart_terms_do_not_deactivate_patient_entries_or_disclose_to_front_desk() {
    let (app, t, _) = demo_with_admin().await;
    let doctor = demo_staff(&app, &t, "clinician").await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let term = json!({"title":"Example compound","category":"allergy","code":"Example-12"});
    post(&app, &doctor, TERMS, term.clone(), 403).await;
    let a = post(&app, &t, TERMS, term.clone(), 201).await;
    post(&app, &t, TERMS, term, 409).await;
    let mut input = entry();
    input["term_id"] = a["id"].clone();
    post(&app, &desk, ENTRY, input.clone(), 403).await;
    let e = post(&app, &doctor, ENTRY, input.clone(), 201).await;
    post(&app, &doctor, ENTRY, input.clone(), 409).await;
    assert_eq!(e["code"], "Example-12");
    let url = format!("{TERMS}/{}", a["id"]);
    let disable = json!({"revision":1,"status":"inactive","reason":"Use another term"});
    post(&app, &t, &url, disable.clone(), 200).await;
    post(&app, &t, &url, disable, 409).await;
    input["patient_id"] = json!(4);
    post(&app, &doctor, ENTRY, input.clone(), 409).await;
    let view = get(&app, &desk, "/api/state", 200).await;
    assert_eq!(view["medical_entries"], json!([]));
    assert_eq!(view["medical_terms"], json!([]));
    let clinic = get(&app, &doctor, "/api/state", 200).await;
    assert_eq!(clinic["medical_entries"][0], e);
    post(
        &app,
        &t,
        &url,
        json!({"revision":2,"status":"active","reason":"Reinstated"}),
        200,
    )
    .await;
    post(&app, &doctor, ENTRY, input, 201).await;
}

#[tokio::test]
async fn list_reviews_and_signed_exams_keep_exact_entry_versions_with_concurrent_changes() {
    let (app, t, _) = demo_with_admin().await;
    let first = post(&app, &t, ENTRY, entry(), 201).await;
    let mut model = review(json!([first["id"]]));
    let mut exam = json!({"patient_id":1,"exam_type":"Periodic","exam_date":Local::now().date_naive(),"attest":true,"subjective":"Visit","objective":"Fictional","assessment":"Examples","plan":"Review","medical_snapshot":model["medical_snapshot"]});
    let signed = post(&app, &t, REVIEW, model.clone(), 201).await;
    post(&app, &t, REVIEW, model.clone(), 409).await;
    post(&app, &t, "/api/care/exams", exam.clone(), 409).await;
    exam["medical_snapshot"]["review_id"] = signed["id"].clone();
    let saved = post(&app, &t, "/api/care/exams", exam.clone(), 201).await;
    let mut v = entry();
    v["previous_id"] = first["id"].clone();
    v["status"] = json!("inactive");
    v["reason"] = json!("Patient reported change");
    v["patient_id"] = json!(4);
    post(&app, &t, ENTRY, v.clone(), 422).await;
    v["patient_id"] = json!(1);
    let update = post(&app, &t, ENTRY, v.clone(), 201).await;
    assert_eq!(update["flag"], false);
    post(&app, &t, ENTRY, v.clone(), 409).await;
    post(&app, &t, "/api/care/exams", exam, 409).await;
    model["medical_snapshot"]["review_id"] = signed["id"].clone();
    post(&app, &t, REVIEW, model.clone(), 409).await;
    model["medical_snapshot"]["entry_ids"] = json!([update["id"]]);
    post(&app, &t, REVIEW, model.clone(), 422).await;
    model["findings"]["allergy"] = json!("none reported");
    let next = post(&app, &t, REVIEW, model, 201).await;
    assert_eq!(next["previous_id"], signed["id"]);
    let state = get(&app, &t, "/api/state", 200).await;
    assert_eq!(state["examinations"][0], saved);
    assert_eq!(state["medical_entries"][0], first);
    assert_eq!(state["list_reviews"][0], signed);
    let results = get(
        &app,
        &t,
        "/api/patients/1/clinical-history/print?kind=medical_entries&q=compound",
        200,
    )
    .await;
    assert_eq!(results["total"], 2);
    assert_eq!(
        results["events"][1]["record"]["reaction"],
        "Example reaction"
    );
    let unrelated = get(
        &app,
        &t,
        "/api/patients/4/clinical-history?kind=medical_entries",
        200,
    )
    .await;
    assert_eq!(unrelated["total"], 0);
}

#[tokio::test]
async fn health_review_link_is_patient_specific_and_review_results_are_explicit() {
    let (app, t, _) = demo_with_admin().await;
    let h=post(&app,&t,"/api/care/health",json!({"patient_id":1,"allergies":"Example reaction","conditions":"Patient unsure","medications":"No information","reviewed_on":Local::now().date_naive()}),201).await;
    let mut v = entry();
    v["source"] = json!("Health review");
    v["health_review_id"] = h["id"].clone();
    v["patient_id"] = json!(4);
    post(&app, &t, ENTRY, v.clone(), 422).await;
    v["patient_id"] = json!(1);
    let e = post(&app, &t, ENTRY, v.clone(), 201).await;
    let mut r = review(json!([e["id"]]));
    post(&app, &t, REVIEW, r.clone(), 409).await;
    r["health_review_id"] = h["id"].clone();
    r["findings"]["allergy"] = json!("none reported");
    post(&app, &t, REVIEW, r.clone(), 422).await;
    r["findings"]["allergy"] = json!("needs follow-up");
    r["appointment_id"] = json!(5);
    post(&app, &t, REVIEW, r.clone(), 422).await;
    r["appointment_id"] = json!(2);
    post(&app, &t, REVIEW, r, 201).await;
    v["previous_id"] = e["id"].clone();
    v["reason"] = json!("Incorrect entry");
    v["status"] = json!("entered in error");
    let correction = post(&app, &t, ENTRY, v.clone(), 201).await;
    v["previous_id"] = correction["id"].clone();
    v["status"] = json!("active");
    post(&app, &t, ENTRY, v, 409).await;
}
#[tokio::test]
async fn changed_list_requires_fresh_quick_chart_preview() {
    let (app, t, _) = demo_with_admin().await;
    let draft = json!({"patient_id":1,"observed_date":Local::now().date_naive(),"provider":"Dr. Morgan","lines":[
        {"kind":"finding","tooth":"3","surfaces":"MO","finding":"fracture","note":"Demo observation"}]});
    let prior = post(
        &app,
        &t,
        "/api/care/quick-chart/preview",
        draft.clone(),
        200,
    )
    .await;
    post(&app, &t, ENTRY, entry(), 201).await;
    post(&app,&t,"/api/care/quick-chart",json!({"request_id":"test-context-version-1","confirm":true,"expected":prior,"draft":draft}),409).await;
    let view = get(&app, &t, "/api/state", 200).await;
    assert_eq!(view["chart_sessions"], json!([]));
}
