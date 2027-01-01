use super::implants::state;
use super::income::{allocate, post, reverse};
use super::ortho::{call, date_at};
use super::prospects::{NEW, REGISTER, go, inquiry, review};
use super::sources::{DIR, doctor};
use super::*;
pub(super) const RECORD: &str = "/api/marketing/record";
pub(super) const RESULTS: &str = "/api/marketing/results";
pub(super) async fn campaign(a: &Router, t: &str) -> Value {
    let mut d = doctor();
    d["details"] = json!({"kind":"campaign","name":"First week","organization":"Local office"});
    call(a, t, DIR, d, 200).await
}
pub(super) fn spend(s: &Value) -> Value {
    json!({"source_version_id":s["id"],"day":date_at(-2),"action":"create","reference":"AD 020","channel":"search","amount_cents":8500,
 "note":"Fictional campaign","request_id":"campaign-cost-create","confirm":true})
}
pub(super) fn report() -> Value {
    json!({"from":date_at(-30),"through":date_at(0),"days":90})
}
async fn link(a: &Router, t: &str, s: &Value, day: i64) -> Value {
    let mut i = inquiry();
    i["request_id"] = json!(format!("saw-ad-with-date-{day}"));
    i["received_on"] = date_at(day);
    i["details"]["source_version_id"] = s["id"].clone();
    i["details"]["contact"]["name"] = json!("Alex Rivera");
    i["details"]["contact"]["dob"] = json!("1990-04-12");
    let request = call(a, t, NEW, i, 200).await;
    let mut r = go(&review(a, t, &request).await);
    r["patient_id"] = json!(1);
    r["new_status"] = Value::Null;
    call(a, t, REGISTER, r, 200).await
}
#[tokio::test]
async fn marketing_reviewed_costs_correct_void_and_never_mutate_the_books() {
    let (a, t, _) = demo_with_admin().await;
    let source = campaign(&a, &t).await;
    let body = spend(&source);
    let saved = call(&a, &t, RECORD, body.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, RECORD, body.clone(), 200).await);
    let mut q = body;
    q["request_id"] = json!("another-campaign-cost");
    q["reference"] = json!("ad   020");
    call(&a, &t, RECORD, q.clone(), 409).await;
    q["action"] = json!("correct");
    q["last_id"] = saved["id"].clone();
    q["amount_cents"] = json!(1555);
    let updated = call(&a, &t, RECORD, q, 200).await;
    let mut v = json!({"action":"void","last_id":saved["id"],"note":"Duplicate expense","confirm":true,"request_id":"campaign-cost-void"});
    call(&a, &t, RECORD, v.clone(), 409).await;
    let data = call(&a, &t, RESULTS, report(), 200).await;
    assert_eq!(data["spend"][0]["amount_cents"], 1555);
    v["last_id"] = updated["id"].clone();
    call(&a, &t, RECORD, v, 200).await;
    assert_eq!(
        call(&a, &t, RESULTS, report(), 200).await["spend"],
        json!([])
    );
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"], json!([]));
    assert_eq!(s["acquisition_costs"].as_array().unwrap().len(), 3);
    for role in ["billing", "clinician", "receptionist", "read_only"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, RECORD, spend(&source), 403).await;
        call(&a, &user, RESULTS, report(), 403).await;
        assert_eq!(state(&a, &user).await["acquisition_costs"], json!([]));
    }
}
#[tokio::test]
async fn marketing_costs_require_public_source_and_monthly_budget_uses_current_version() {
    let (a, t, _) = demo_with_admin().await;
    let mut d = doctor();
    d["request_id"] = json!("physician-private-contact");
    let dr = call(&a, &t, DIR, d, 200).await;
    call(&a, &t, RECORD, spend(&dr), 422).await;
    let s = campaign(&a, &t).await;
    let month = Local::now().format("%Y-%m-01").to_string();
    let mut b = json!({"action":"budget","month":month,"source_version_id":s["id"],"amount_cents":80000,"note":"Budget","confirm":true,"request_id":"amend-spend-budget1"});
    let r = call(&a, &t, RECORD, b.clone(), 200).await;
    b["request_id"] = json!("amend-spend-budget2");
    call(&a, &t, RECORD, b.clone(), 409).await;
    b["last_id"] = r["id"].clone();
    b["amount_cents"] = json!(0);
    let current = call(&a, &t, RECORD, b, 200).await;
    assert_eq!(
        call(&a, &t, RESULTS, report(), 200).await["budgets"],
        json!([current])
    );
    for (k, wrong) in [
        ("amount_cents", json!(-100)),
        ("day", date_at(1)),
        ("channel", json!("invalid")),
        ("reference", json!("")),
        ("patient_id", json!(10)),
    ] {
        let mut v = spend(&s);
        v[k] = wrong;
        call(&a, &t, RECORD, v, 422).await;
    }
}
#[tokio::test]
async fn marketing_only_credits_one_attended_chart_even_when_the_earliest_contact_is_outside_the_range()
 {
    let (a, t, db) = demo_with_admin().await;
    let source = campaign(&a, &t).await;
    let later = link(&a, &t, &source, -1).await;
    let first = link(&a, &t, &source, -4).await;
    {
        let c = db.lock().unwrap();
        // The demo visit predates these test records. Model an existing verified
        // visit link while exercising real completion and credit allocations.
        assert!(persist_new(&c,crate::prospects::tracking::EVENT,json!({"patient_id":1,"registration_id":later["id"],"appointment_id":2,"revision":1})).is_ok());
    }
    let data = call(&a, &t, RESULTS, report(), 200).await;
    assert_eq!(data["leads"][0]["status"], "booked");
    assert_eq!(data["leads"][0]["id"], first["inquiry_id"]);
    assert_eq!(data["leads"][1]["status"], "duplicate");
    assert!(!data.to_string().contains("Morgan Example"));
    super::departures::seat(&a, &t).await;
    super::departures::step(&a, &t, "complete").await;
    let charge = state(&a, &t).await["ledger"][0].clone();
    let credit = post(&a, &t, 1, -5000, "Cashier", 0).await;
    let allocation = allocate(&a, &t, &credit, &charge, 4200).await;
    let mut selected = report();
    selected["through"] = date_at(-2);
    let rows = call(&a, &t, RESULTS, selected, 200).await;
    let first = &rows["leads"][0];
    assert_eq!(first["status"], "seen");
    assert_eq!(first["services"][0]["gross_cents"], 8500);
    assert_eq!(first["services"][0]["patient_cents"], 4200);
    let mut next = report();
    next["from"] = date_at(-1);
    let rows = call(&a, &t, RESULTS, next, 200).await;
    assert_eq!(rows["leads"][0]["status"], "duplicate");
    assert_eq!(rows["leads"][0]["services"], json!([]));
    reverse(&a, &t, &allocation).await;
    let data = call(&a, &t, RESULTS, report(), 200).await;
    assert_eq!(data["leads"][0]["services"][0]["patient_cents"], 0);
    assert_eq!(data["leads"][1]["services"], json!([]));
}
#[tokio::test]
async fn marketing_excludes_established_patients_and_caps_the_observation_period() {
    let (a, t, db) = demo_with_admin().await;
    let source = campaign(&a, &t).await;
    link(&a, &t, &source, -3).await;
    {
        let c = db.lock().unwrap();
        assert!(persist_new(&c,"procedures",json!({"patient_id":1,"description":"Private notes","status":"completed","fee_cents":0,
    "completed_at":date_at(-9),"code":"ZERO","provider":"Practice"})).is_ok());
    }
    let rows = call(&a, &t, RESULTS, report(), 200).await;
    assert_eq!(rows["leads"][0]["status"], "prior");
    for (k, v) in [
        ("from", date_at(-1000)),
        ("through", date_at(1)),
        ("days", json!(28)),
    ] {
        let mut bad = report();
        bad[k] = v;
        call(&a, &t, RESULTS, bad, 422).await;
    }
}
#[tokio::test]
async fn marketing_cancellation_removes_the_booking_and_preserves_original_lead() {
    let (a, t, _) = demo_with_admin().await;
    let s = campaign(&a, &t).await;
    let mut input = inquiry();
    input["details"]["source_version_id"] = s["id"].clone();
    let request = call(&a, &t, NEW, input, 200).await;
    let mut v = go(&review(&a, &t, &request).await);
    v["appointment"] = json!({"start":format!("{}T11:00",date_at(50).as_str().unwrap()),"minutes":30,"provider":"Dr. Morgan","operatory":"Room 1","reason":"New patient"});
    let result = call(&a, &t, REGISTER, v, 200).await;
    let id = result["appointment_id"].as_i64().unwrap();
    let mut short = report();
    short["days"] = json!(30);
    assert_eq!(
        call(&a, &t, RESULTS, short, 200).await["leads"][0]["status"],
        "outside"
    );
    assert_eq!(
        call(&a, &t, RESULTS, report(), 200).await["leads"][0]["status"],
        "booked"
    );
    let appointment = &state(&a, &t).await["appointments"][4];
    call(
        &a,
        &t,
        &format!("/api/appointments/{id}/edit"),
        json!({"expected_appointment":appointment,"status":"cancelled"}),
        200,
    )
    .await;
    let l = call(&a, &t, RESULTS, report(), 200).await["leads"][0].clone();
    assert_eq!(l["status"], "waiting");
    assert_eq!(l["source_id"], s["id"]);
}
