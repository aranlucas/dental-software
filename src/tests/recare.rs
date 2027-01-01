use super::*;
use chrono::{Days, Months};

const TYPES: &str = "/api/recare/types";
const ENROLL: &str = "/api/recare/enroll";
const PREVIEW: &str = "/api/recare/preview";
const APPLY: &str = "/api/recare/apply";
async fn post(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
async fn state(app: &Router, t: &str) -> Value {
    authenticated_request(app, t, "GET", "/api/state", Value::Null)
        .await
        .1
}
fn plan() -> Value {
    json!({"request_id":"recare-first-type-0001","name":"Preventive","codes":["demo-exam"],"automatic":true,"interval_months":6,"interval_days":1,"duration_minutes":45})
}
fn enrollment(id: &Value) -> Value {
    json!({"patient_id":1,"type_id":id,"last_date":"2024-01-31","interval_months":1,"interval_days":1,"duration_minutes":30,"protect":false,"note":"Reviewed with clinician"})
}
async fn complete(app: &Router, t: &str, id: i64) {
    post(
        app,
        t,
        &format!("/api/procedures/{id}/complete"),
        json!({}),
        200,
    )
    .await;
}
async fn change(app: &Router, t: &str, r: &Value, mut patch: Value, status: u16) -> Value {
    patch["revision"] = r["revision"].clone();
    let (s, v) =
        authenticated_request(app, t, "PUT", &format!("/api/recalls/{}", r["id"]), patch).await;
    assert_eq!(s, status, "{v}");
    v
}
#[tokio::test]
async fn automatic_trigger_is_once_per_day_and_keeps_immutable_treatment_and_charges() {
    let (app, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    let rule = post(&app, &t, TYPES, plan(), 200).await;
    complete(&app, &clinician, 3).await;
    complete(&app, &clinician, 3).await;
    let first = state(&app, &t).await;
    let target = Local::now()
        .date_naive()
        .checked_add_months(Months::new(6))
        .unwrap()
        .checked_add_days(Days::new(1))
        .unwrap();
    assert_eq!(first["recalls"][0]["due_date"], target.to_string());
    assert_eq!(first["recalls"][0]["recare"]["type_id"], rule["id"]);
    let other = post(
        &app,
        &t,
        "/api/procedures",
        json!({"patient_id":1,"code":"DEMO-EXAM","description":"Same day","fee_cents":0}),
        201,
    )
    .await;
    complete(&app, &t, other["id"].as_i64().unwrap()).await;
    let after = state(&app, &t).await;
    assert_eq!(after["recalls"], first["recalls"]);
    assert_eq!(after["recare_events"].as_array().unwrap().len(), 1);
    assert_eq!(after["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(after["ledger"], first["ledger"]);
    assert_eq!(after["procedures"][0], first["procedures"][0]);
}
#[tokio::test]
async fn review_historical_services_is_atomic_replay_safe_and_preserves_custom_intervals() {
    let (app, t, _) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    for id in [3, 6, 9] {
        complete(&app, &t, id).await;
    }
    let first = post(&app, &t, TYPES, plan(), 200).await;
    let preview = json!({"type_id":first["id"]});
    post(&app, &desk, PREVIEW, preview.clone(), 403).await;
    let review = post(&app, &t, PREVIEW, preview.clone(), 200).await;
    assert_eq!(review["suggestions"].as_array().unwrap().len(), 3);
    let mut batch = json!({"type_id":first["id"],"rows":review["suggestions"],"request_id":"recare-historical-0001","confirm":true});
    batch["rows"][2]["due_date"] = json!("2099-01-01");
    post(&app, &t, APPLY, batch.clone(), 409).await;
    assert_eq!(state(&app, &t).await["recalls"], json!([]));
    batch["rows"] = review["suggestions"].clone();
    let saved = post(&app, &t, APPLY, batch.clone(), 200).await;
    assert_eq!(post(&app, &t, APPLY, batch, 200).await, saved);
    assert_eq!(
        post(&app, &t, PREVIEW, preview, 200).await["suggestions"],
        json!([])
    );
    let s = state(&app, &t).await;
    let mut custom = enrollment(&first["id"]);
    custom["last_date"] = json!(Local::now().date_naive());
    custom["recall_id"] = s["recalls"][0]["id"].clone();
    custom["revision"] = json!(1);
    let linked = post(&app, &desk, ENROLL, custom.clone(), 200).await;
    post(&app, &desk, ENROLL, custom, 409).await;
    change(
        &app,
        &desk,
        &s["recalls"][1],
        json!({"status":"disabled"}),
        200,
    )
    .await;
    let mut rev = plan();
    rev["previous_id"] = first["id"].clone();
    rev["revision"] = json!(1);
    rev["request_id"] = json!("recare-changed-months-002");
    rev["interval_months"] = json!(9);
    let second = post(&app, &t, TYPES, rev, 200).await;
    let review = post(&app, &t, PREVIEW, json!({"type_id":second["id"]}), 200).await;
    assert_eq!(review["excluded"][0]["reason"], "Disabled");
    assert_eq!(review["suggestions"].as_array().unwrap().len(), 1);
    assert_eq!(review["suggestions"][0]["patient_id"], 7);
    let batch = json!({"type_id":second["id"],"request_id":"recare-recalculate-0002","rows":review["suggestions"],"confirm":true});
    post(&app, &t, APPLY, batch, 200).await;
    let s = state(&app, &t).await;
    assert_eq!(s["recalls"][0], linked);
    assert_eq!(s["recalls"][2]["interval_months"], 9);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 3);
}
#[tokio::test]
async fn scheduled_completion_with_a_trigger_advances_exactly_once_and_uses_patient_interval() {
    let (app, t, _) = demo_with_admin().await;
    let rule = post(&app, &t, TYPES, plan(), 200).await;
    let r = post(&app, &t, ENROLL, enrollment(&rule["id"]), 200).await;
    assert_eq!(r["due_date"], "2024-03-01");
    change(&app, &t, &r, json!({"kind":"Something else"}), 409).await;
    let linked = change(&app, &t, &r, json!({"procedure_ids":[3]}), 200).await;
    let booking=post(&app,&t,&format!("/api/recalls/{}/schedule",linked["id"]),json!({"revision":linked["revision"],"start":"2025-12-15T08:00","end":"2025-12-15T08:30","provider":"Dr. Morgan","operatory":"Room 1"}),200).await;
    let review = post(&app, &t, PREVIEW, json!({"type_id":rule["id"]}), 200).await;
    assert_eq!(review["excluded"][0]["reason"], "Already booked");
    let visit = &booking["appointment"];
    post(
        &app,
        &t,
        &format!("/api/appointments/{}/edit", visit["id"]),
        json!({"expected_appointment":visit,"status":"completed"}),
        200,
    )
    .await;
    let s = state(&app, &t).await;
    assert_eq!(s["recalls"].as_array().unwrap().len(), 2);
    assert_eq!(s["recalls"][0]["status"], "completed");
    assert_eq!(s["recalls"][0]["next_recall_id"], s["recalls"][1]["id"]);
    assert_eq!(s["recalls"][1]["previous_recall_id"], r["id"]);
    let target = Local::now()
        .date_naive()
        .checked_add_months(Months::new(1))
        .unwrap()
        .checked_add_days(Days::new(1))
        .unwrap();
    assert_eq!(s["recalls"][1]["due_date"], target.to_string());
    assert_eq!(s["recalls"][1]["procedure_ids"], json!([]));
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn keep_protected_or_legacy_recalls_and_reject_forged_metadata_or_role() {
    let (app, t, _) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    let bill = demo_staff(&app, &t, "billing").await;
    for user in [&desk, &clinician, &bill] {
        post(&app, user, TYPES, plan(), 403).await;
    }
    let mut invalid = plan();
    invalid["codes"] = json!(["A", "a"]);
    post(&app, &t, TYPES, invalid, 422).await;
    let first = post(&app, &t, TYPES, plan(), 200).await;
    assert_eq!(post(&app, &t, TYPES, plan(), 200).await, first);
    post(&app, &bill, ENROLL, enrollment(&first["id"]), 403).await;
    let r = post(&app, &t, ENROLL, enrollment(&first["id"]), 200).await;
    let locked = change(&app, &desk, &r, json!({"due_date":"2032-09-01"}), 200).await;
    assert_eq!(locked["recare"]["protect"], true);
    let manual=post(&app,&desk,"/api/recalls",json!({"patient_id":4,"kind":"preventive","due_date":"2031-05-01","recare":{"type_id":first["id"]}}),201).await;
    assert!(manual.get("recare").is_none());
    complete(&app, &t, 3).await;
    complete(&app, &t, 6).await;
    let s = state(&app, &t).await;
    assert_eq!(s["recalls"], json!([locked, manual]));
    assert_eq!(state(&app, &desk).await["recare_events"], json!([]));
    post(
        &app,
        &t,
        &format!("{TYPES}/{}/archive", first["id"]),
        json!({"revision":1,"note":"Retire defaults"}),
        200,
    )
    .await;
    complete(&app, &t, 9).await;
    assert_eq!(state(&app, &t).await["recalls"], s["recalls"]);
}
#[tokio::test]
async fn reviewed_trigger_closes_the_existing_cycle_without_overwriting_its_settings() {
    let (app, t, _) = demo_with_admin().await;
    let mut payload = plan();
    payload["automatic"] = json!(false);
    let rule = post(&app, &t, TYPES, payload, 200).await;
    let old = post(&app, &t, ENROLL, enrollment(&rule["id"]), 200).await;
    complete(&app, &t, 3).await;
    let current = state(&app, &t).await;
    assert_eq!(current["recalls"], json!([old]));
    let preview = post(&app, &t, PREVIEW, json!({"type_id":rule["id"]}), 200).await;
    assert_eq!(preview["suggestions"][0]["action"], "advance");
    let batch = json!({"request_id":"first-reviewed-trigger","type_id":rule["id"],"rows":preview["suggestions"],"confirm":true});
    post(&app, &t, APPLY, batch, 200).await;
    let after = state(&app, &t).await;
    assert_eq!(after["recalls"][0]["recare"], old["recare"]);
    assert_eq!(after["recalls"][0]["status"], "completed");
    assert_eq!(after["recalls"][1]["recare"]["custom"], true);
    assert_eq!(
        after["recalls"][1]["due_date"],
        preview["suggestions"][0]["due_date"]
    );
    assert_eq!(after["ledger"], current["ledger"]);
    assert_eq!(after["procedures"], current["procedures"]);
}
