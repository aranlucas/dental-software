use super::migration::{api, import_family, state};
use super::*;
const VIEW: &str = "care/preview";
const SAVE: &str = "care/apply";
fn day() -> String {
    (Local::now().date_naive() + chrono::Duration::days(23)).to_string()
}
fn care() -> Value {
    json!({"source":"demo system","rows":[
     {"external_id":"kid01","record_id":"A3","type":"appointment","provider":"Dr. Morgan","operatory":"Room 1","description":"Follow-up","start":format!("{}T09:00",day()),"end":format!("{}T09:45",day()),"recall_id":"R1","confirmation":"confirmed"},
     {"external_id":"kid01","record_id":"R1","type":"recall","description":"Preventive visit","due_date":day(),"interval_months":6,"service_ids":["t2"]},
     {"external_id":"kid01","record_id":"T2","type":"accepted","code":"DEMO-SERVICE","description":"Reviewed care","tooth":"a","surfaces":"mo","fee_cents":4000,"provider":"Dr. Morgan"},
     {"external_id":"P01","record_id":"T2","type":"planned","description":"Planned care","code":"DEMO-FOLLOW","fee_cents":5025}
    ]})
}
fn one(index: usize) -> Value {
    let v = care();
    json!({"source":v["source"],"rows":[v["rows"][index]]})
}
async fn request_batch(a: &Router, t: &str, v: Value, id: &str) -> Value {
    let q = api(a, t, VIEW, v.clone(), 200).await;
    json!({"plan":v,"digest":q["digest"],"confirm":true,"request_id":format!("care-import-test-{id}")})
}
async fn batch(a: &Router, t: &str, v: Value, id: &str) -> Value {
    let body = request_batch(a, t, v, id).await;
    api(a, t, SAVE, body, 200).await
}
#[tokio::test]
async fn care_import_resolves_chart_scoped_source_keys_in_any_order_with_no_charge() {
    let (a, t, _) = demo_with_admin().await;
    import_family(&a, &t).await;
    let before = state(&a, &t).await;
    let body = request_batch(&a, &t, care(), "visit").await;
    let interim = state(&a, &t).await;
    for k in [
        "appointments",
        "audit",
        "procedures",
        "recalls",
        "care_imports",
        "ledger",
    ] {
        assert_eq!(interim[k], before[k]);
    }
    let receipt = api(&a, &t, SAVE, body.clone(), 200).await;
    assert_eq!(receipt, api(&a, &t, SAVE, body, 200).await);
    assert_eq!(receipt["patients"], 2);
    assert_eq!(receipt["fee_cents"], 9025);
    assert_eq!(receipt["counts"]["appointment"], 1);
    let after = state(&a, &t).await;
    let appt = after["appointments"].as_array().unwrap().last().unwrap();
    let recall = &after["recalls"][0];
    let service = after["procedures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["code"] == "DEMO-SERVICE")
        .unwrap();
    assert_eq!(service["status"], "accepted");
    assert_eq!(service["tooth"], "A");
    assert_eq!(service["surfaces"], "MO");
    assert_eq!(appt["procedure_ids"], json!([service["id"]]));
    assert_eq!(appt["recall_id"], recall["id"]);
    assert_eq!(appt["confirmation"], "confirmed");
    assert_eq!(appt["time_locked"], true);
    assert_eq!(recall["appointment_id"], appt["id"]);
    assert_eq!(recall["status"], "scheduled");
    assert_eq!(after["ledger"], before["ledger"]);
    api(&a, &t, VIEW, care(), 409).await;
}
#[tokio::test]
async fn care_import_prior_sources_require_same_chart_and_current_records() {
    let (a, t, _) = demo_with_admin().await;
    import_family(&a, &t).await;
    let treatment = batch(&a, &t, one(2), "care").await;
    let mut wrong = one(1);
    wrong["rows"][0]["external_id"] = json!("P01");
    api(&a, &t, VIEW, wrong, 422).await;
    let recall = batch(&a, &t, one(1), "recall").await;
    assert_eq!(
        recall["items"][0]["references"][0]["id"],
        treatment["items"][0]["target_id"]
    );
    let body = request_batch(&a, &t, one(0), "visit").await;
    let rid = &recall["items"][0]["target_id"];
    let (s, msg) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/recalls/{rid}"),
        json!({"interval_months":3,"revision":1}),
    )
    .await;
    assert_eq!(s, 200, "{msg}");
    api(&a, &t, SAVE, body, 409).await;
    let run = batch(&a, &t, one(0), "corrected").await;
    assert_eq!(run["items"][0]["references"][0]["id"], *rid);
    assert_eq!(state(&a, &t).await["recalls"][0]["interval_months"], 3);
}
#[tokio::test]
async fn care_import_double_booking_rolls_back_services_and_accepted_recalls() {
    let (a, t, _) = demo_with_admin().await;
    import_family(&a, &t).await;
    let initial = state(&a, &t).await;
    let body = request_batch(&a, &t, care(), "race").await;
    let (s,v)=authenticated_request(&a,&t,"POST","/api/appointments",json!({"patient_id":1,"provider":"Dr. Morgan","operatory":"Room 2","reason":"Existing time","start":format!("{}T09:30",day()),"end":format!("{}T10:00",day())})).await;
    assert_eq!(s, 201, "{v}");
    api(&a, &t, SAVE, body, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after["appointments"].as_array().unwrap().len(), 5);
    for k in ["procedures", "recalls", "ledger", "care_imports"] {
        assert_eq!(initial[k], after[k]);
    }
    let mut invalid = one(2);
    invalid["rows"][0]["type"] = json!("completed");
    api(&a, &t, VIEW, invalid, 422).await;
    let mut invalid = one(2);
    invalid["rows"][0]["surfaces"] = json!("MM");
    api(&a, &t, VIEW, invalid, 422).await;
    let mut invalid = one(0);
    invalid["rows"][0]["start"] = json!("2020-01-01T09:30");
    api(&a, &t, VIEW, invalid, 422).await;
}
#[tokio::test]
async fn care_import_review_compares_unordered_surfaces_and_prevents_unapproved_matches() {
    let (a, t, _) = demo_with_admin().await;
    import_family(&a, &t).await;
    let mut extra = one(2);
    let mut added = extra["rows"][0].clone();
    added["surfaces"] = json!("OM");
    added["record_id"] = json!("T3");
    extra["rows"].as_array_mut().unwrap().push(added);
    let mut body = request_batch(&a, &t, extra, "twice").await;
    api(&a, &t, SAVE, body.clone(), 422).await;
    assert_eq!(
        state(&a, &t).await["procedures"].as_array().unwrap().len(),
        4
    );
    body["match_review"] = json!("Separate planned care confirmed by chart review.");
    let run = api(&a, &t, SAVE, body, 200).await;
    assert_eq!(run["duplicates"].as_array().unwrap().len(), 1);
    let clinician = demo_staff(&a, &t, "clinician").await;
    api(&a, &clinician, VIEW, one(0), 403).await;
    assert_eq!(state(&a, &clinician).await["care_imports"], json!([]));
}
