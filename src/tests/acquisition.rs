use super::implants::state;
use super::income::{allocate, post, reverse, transfer};
use super::ortho::{call, date_at};
use super::sources::{DIR, LINK, assigned, doctor};
use super::*;
const URL: &str = "/api/income/referrals";
fn period(basis: &str) -> Value {
    json!({"basis":basis,"from":date_at(-10),"through":date_at(0),"as_of":date_at(0)})
}
async fn link(a: &Router, t: &str) -> Value {
    let source = call(a, t, DIR, doctor(), 200).await;
    call(a, t, LINK, assigned(&source), 200).await
}
async fn report(a: &Router, t: &str, k: &str) -> Value {
    call(a, t, URL, period(k), 200).await["rows"].clone()
}
#[tokio::test]
async fn acquisition_distinguishes_new_people_production_and_referral_cohorts_including_no_service()
{
    let (a, t, _) = demo_with_admin().await;
    let r = link(&a, &t).await;
    let referrals = report(&a, &t, "referrals").await;
    assert_eq!(referrals[0]["source"]["id"], r["source_id"]);
    assert_eq!(referrals[0]["services"], json!([]));
    assert!(referrals[0]["first_day"].is_null());
    assert_eq!(report(&a, &t, "services").await, json!([]));
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    call(&a, &t, "/api/procedures/6/complete", json!({}), 200).await;
    let mut cohort = period("referrals");
    cohort["through"] = date_at(-1);
    let late = call(&a, &t, URL, cohort.clone(), 200).await;
    assert_eq!(late["rows"].as_array().unwrap().len(), 1);
    assert_eq!(late["rows"][0]["services"][0]["gross_cents"], 8500);
    cohort["as_of"] = date_at(-1);
    let before = call(&a, &t, URL, cohort, 200).await;
    assert_eq!(before["rows"][0]["services"], json!([]));
    let first = report(&a, &t, "first").await;
    assert_eq!(first.as_array().unwrap().len(), 2);
    assert_eq!(first[0]["first_day"], date_at(0));
    assert!(first[1]["source"].is_null());
    let s = report(&a, &t, "services").await;
    assert_eq!(first, s);
    assert!(!s.to_string().contains("Private chart"));
    let remove = json!({"patient_id":1,"patient_name":"Alex Rivera","last_id":r["id"],"confirm":true,"note":"Mistaken attribution","request_id":"correct-referral-0001"});
    call(&a, &t, LINK, remove, 200).await;
    assert_eq!(report(&a, &t, "referrals").await, json!([]));
    assert!(report(&a, &t, "first").await[0]["source"].is_null());
}
#[tokio::test]
async fn acquisition_keeps_earlier_care_unattributed_and_counts_first_zero_fee_service_once() {
    let (a, t, db) = demo_with_admin().await;
    link(&a, &t).await;
    {
        let c = db.lock().unwrap();
        let p = json!({"patient_id":1,"description":"Clinical detail","status":"completed","fee_cents":0,"completed_at":date_at(-4),"code":"ZERO","provider":"Practice"});
        assert!(persist_new(&c, "procedures", p).is_ok());
    }
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    let by_service = report(&a, &t, "services").await;
    assert_eq!(by_service.as_array().unwrap().len(), 2);
    assert!(by_service[1]["source"].is_null());
    assert_eq!(by_service[1]["services"][0]["gross_cents"], 0);
    let by_first = report(&a, &t, "first").await;
    assert_eq!(by_first[0]["services"].as_array().unwrap().len(), 2);
    assert_eq!(by_first[0]["first_day"], date_at(-4));
    assert!(by_first[0]["source"].is_null());
    let refs = report(&a, &t, "referrals").await;
    assert_eq!(refs[0]["services"].as_array().unwrap().len(), 1);
    assert_eq!(refs[0]["services"][0]["procedure_id"], 3);
    let mut today = period("first");
    today["from"] = date_at(0);
    assert_eq!(call(&a, &t, URL, today, 200).await["rows"], json!([]));
}
#[tokio::test]
async fn acquisition_attributes_only_applied_receipts_to_completed_care_across_households() {
    let (a, t, _) = demo_with_admin().await;
    link(&a, &t).await;
    super::cycles::edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    let charge = state(&a, &t).await["ledger"][0].clone();
    let receipt = post(&a, &t, 4, -12000, "Office", 0).await;
    let moved = transfer(&a, &t, 4, 1, &receipt["id"], 6000).await;
    let s = state(&a, &t).await;
    let credit = s["ledger"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == moved["credit_id"])
        .unwrap();
    let cash = allocate(&a, &t, credit, &charge, 4000).await;
    let adjustment=call(&a,&t,"/api/ledger",json!({"patient_id":1,"kind":"adjustment","description":"Private explanation","amount_cents":-2200}),201).await;
    allocate(&a, &t, &adjustment, &charge, 2200).await;
    post(&a, &t, 1, 3000, "Office", 0).await;
    let rows = report(&a, &t, "services").await;
    let detail = &rows[0]["services"][0];
    assert_eq!(detail["patient_cents"], 4000);
    assert_eq!(detail["other_cents"], 2200);
    assert_eq!(detail["open_cents"], 2300);
    assert_eq!(detail["gross_cents"], 8500);
    assert!(!rows.to_string().contains("Private"));
    reverse(&a, &t, &cash).await;
    let after = report(&a, &t, "services").await;
    assert_eq!(after[0]["services"][0]["patient_cents"], 0);
    assert_eq!(after[0]["services"][0]["open_cents"], 6300);
}
#[tokio::test]
async fn acquisition_limits_reports_to_financial_roles_and_past_ordered_dates() {
    let (a, t, _) = demo_with_admin().await;
    for role in ["read_only", "billing", "receptionist", "clinician"] {
        let user = demo_staff(&a, &t, role).await;
        call(
            &a,
            &user,
            URL,
            period("services"),
            if matches!(role, "billing" | "read_only") {
                200
            } else {
                403
            },
        )
        .await;
    }
    for (k, day) in [("from", 1), ("through", -11), ("as_of", -1), ("as_of", 1)] {
        let mut v = period("referrals");
        v[k] = date_at(day);
        call(&a, &t, URL, v, 422).await;
    }
    call(&a, &t, URL, period("unknown"), 422).await;
}
