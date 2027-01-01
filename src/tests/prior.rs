use super::migration::{api, import_family, state};
use super::*;
async fn call(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) =
        authenticated_request(app, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, status, "{path}: {out}");
    out
}
async fn timeline(a: &Router, t: &str, path: &str) -> Value {
    call(
        a,
        t,
        &format!("/api/patients/1/clinical-history{path}"),
        Value::Null,
        200,
    )
    .await
}
fn example() -> Value {
    json!({"patient_id":1,"request_id":"prior-demo-entry-0001","confirm":true,
 "item":{"source":"Fictional Dental North","record_type":"procedure","description":"Earlier restoration","tooth":"14","surfaces":"mo","service_date":"2020-04-24","body":"Copied from a fictional record","provider":"Dr. Example","code":"DEMO-FILL"}})
}
fn review(id: &Value) -> Value {
    json!({"patient_id":1,"request_id":"prior-demo-review-0001","confirm":true,"display_on_chart":true,"prior_id":id,"status":"reviewed","reason":"Matched chart and referral"})
}
#[tokio::test]
async fn prior_care_review_and_correction_leave_source_and_ledger_unchanged() {
    let (app, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    let saved = call(&app, &clinician, "/api/prior/record", example(), 200).await;
    assert_eq!(
        saved,
        call(&app, &clinician, "/api/prior/record", example(), 200).await
    );
    assert_eq!(saved["surfaces"], "MO");
    let pending = timeline(&app, &t, "?kind=prior_care&q=north").await;
    assert_eq!(pending["events"][0]["record"]["status"], "needs_review");
    assert_eq!(pending["events"][0]["date"], "2020-04-24");
    let decision = review(&saved["id"]);
    let result = call(&app, &clinician, "/api/prior/review", decision.clone(), 200).await;
    assert_eq!(
        result,
        call(&app, &clinician, "/api/prior/review", decision.clone(), 200).await
    );
    let mut stale = decision;
    stale["request_id"] = json!("prior-demo-changed-0002");
    call(&app, &t, "/api/prior/review", stale.clone(), 409).await;
    let records = timeline(&app, &t, "/print?kind=prior_care&date_to=2020-04-25").await;
    assert_eq!(records["events"][0]["record"]["display_on_chart"], true);
    assert!(records["events"][0]["record"].get("request").is_none());
    let mut corrected = example();
    corrected["item"]["tooth"] = json!("15");
    corrected["request_id"] = json!("prior-demo-entry-0002");
    corrected["replaces_id"] = saved["id"].clone();
    corrected["last_review_id"] = result["id"].clone();
    corrected["reason"] = json!("Original tooth number corrected");
    let next = call(&app, &t, "/api/prior/record", corrected, 200).await;
    let list = timeline(&app, &t, "?kind=prior_care").await;
    assert_eq!(list["events"][0]["record"]["replaces_id"], saved["id"]);
    assert_eq!(list["events"][1]["record"]["status"], "superseded");
    assert_eq!(list["events"][1]["record"]["display_on_chart"], false);
    assert_eq!(list["events"][0]["record"]["status"], "needs_review");
    let history = state(&app, &t).await;
    assert_eq!(history["prior_care"][0], saved);
    assert_eq!(history["prior_care"][1], next);
    assert_eq!(history["ledger"], json!([]));
    assert_eq!(history["procedures"].as_array().unwrap().len(), 4);
    stale["last_review_id"] = history["prior_reviews"][1]["id"].clone();
    call(&app, &t, "/api/prior/review", stale, 409).await;
}
#[tokio::test]
async fn prior_care_requires_the_right_chart_role_type_and_date() {
    let (a, t, _) = demo_with_admin().await;
    for (key, value) in [
        ("service_date", json!("1980-04-24")),
        ("service_date", json!("2090-04-24")),
        ("tooth", json!("00")),
        ("surfaces", json!("OO")),
        ("record_type", json!("visit")),
        ("fee_cents", json!(0)),
    ] {
        let mut v = example();
        v["item"][key] = value;
        call(&a, &t, "/api/prior/record", v, 422).await;
    }
    let item = call(&a, &t, "/api/prior/record", example(), 200).await;
    let mut wrong = review(&item["id"]);
    wrong["patient_id"] = json!(4);
    call(&a, &t, "/api/prior/review", wrong, 422).await;
    let mut error = review(&item["id"]);
    error["status"] = json!("entered_in_error");
    call(&a, &t, "/api/prior/review", error.clone(), 422).await;
    error["display_on_chart"] = json!(false);
    call(&a, &t, "/api/prior/review", error, 200).await;
    for role in ["billing", "receptionist", "read_only"] {
        let tok = demo_staff(&a, &t, role).await;
        call(&a, &tok, "/api/prior/record", example(), 403).await;
        call(&a, &tok, "/api/prior/review", review(&item["id"]), 403).await;
        if role != "read_only" {
            assert_eq!(state(&a, &tok).await["prior_care"], json!([]));
            call(
                &a,
                &tok,
                "/api/patients/1/clinical-history?kind=prior_care",
                Value::Null,
                403,
            )
            .await;
        }
    }
}
fn records() -> Value {
    json!({"source":"Demo System","rows":[
     {"external_id":"P01","record_id":"NT1","record_type":"note","source":"Fictional practice","description":"Old note","service_date":"2020-10-15","body":"Prior record<br>\nLine two"},
     {"external_id":"kid01","record_id":"NT1","record_type":"visit","source":"Fictional practice","description":"Consult","service_date":"2021-09-10"}
    ]})
}
#[tokio::test]
async fn prior_history_import_tracks_sources_rejects_duplicates_and_excludes_fees() {
    let (app, t, _) = demo_with_admin().await;
    import_family(&app, &t).await;
    let v = records();
    let mut wrong = v.clone();
    wrong["rows"][1]["fee_cents"] = json!(100);
    api(&app, &t, "history/preview", wrong, 422).await;
    let mut wrong = v.clone();
    wrong["rows"][1]["external_id"] = json!("p01");
    api(&app, &t, "history/preview", wrong, 409).await;
    let review = api(&app, &t, "history/preview", v.clone(), 200).await;
    assert_eq!(review["review"]["patients"], 2);
    let mut body = json!({"request_id":"past-history-batch-01","digest":review["digest"],"plan":v,"confirm":true});
    body["plan"]["rows"][1]["description"] = json!("Changed");
    api(&app, &t, "history/apply", body.clone(), 409).await;
    assert_eq!(state(&app, &t).await["prior_care"], json!([]));
    body["plan"] = v.clone();
    let batch = api(&app, &t, "history/apply", body.clone(), 200).await;
    assert_eq!(batch, api(&app, &t, "history/apply", body, 200).await);
    api(&app, &t, "history/preview", v.clone(), 409).await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    api(&app, &clinician, "history/preview", v, 403).await;
    let data = state(&app, &clinician).await;
    assert_eq!(data["prior_care"].as_array().unwrap().len(), 2);
    assert_eq!(data["prior_reviews"], json!([]));
    assert_eq!(data["history_imports"], json!([]));
    assert_eq!(data["prior_care"][0]["body"], "Prior record<br>\nLine two");
}
