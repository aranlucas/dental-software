use super::implants::state;
use super::income::{allocate, post, reverse, transfer};
use super::ortho::{call, date_at};
use super::*;
const AR: &str = "/api/income/receivables";
fn period(from: i64, to: i64) -> Value {
    json!({"from":date_at(from),"through":date_at(to)})
}
fn item<'a>(r: &'a Value, line: &Value) -> &'a Value {
    r["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == line["id"])
        .unwrap()
}
fn cents(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap()
}
fn reconciled(s: &Value) {
    assert_eq!(s["opening_difference_cents"], 0);
    assert_eq!(s["closing_difference_cents"], 0);
    assert_eq!(
        s["aging"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .sum::<i64>()
            - cents(s, "credit_cents"),
        cents(s, "closing_cents")
    );
    let (mut open, mut close) = (0, 0);
    for r in s["rows"].as_array().unwrap() {
        let before = cents(r, "opening_cents");
        let after = cents(r, "closing_cents");
        let delta = r["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| cents(v, "change_cents"))
            .sum::<i64>();
        open += before;
        close += after;
        assert_eq!(before + delta, after);
        assert_eq!(
            before
                + cents(r, "gross_cents")
                + cents(r, "adjustment_cents")
                + cents(r, "other_cents")
                - cents(r, "patient_cents")
                - cents(r, "insurance_cents"),
            after
        );
    }
    assert_eq!(open, cents(s, "opening_cents"));
    assert_eq!(close, cents(s, "closing_cents"));
}
#[tokio::test]
async fn provider_ar_tracks_old_debits_and_credits_with_allocation_release_and_patient_refund() {
    let (a, t, _) = demo_with_admin().await;
    let old = post(&a, &t, 1, 10000, "Dr A", -92).await;
    let second = post(&a, &t, 1, 2300, "Dr B", -36).await;
    let paid = post(&a, &t, 1, -8000, "Desk", -5).await;
    let adj=call(&a,&t,"/api/ledger",json!({"patient_id":1,"kind":"adjustment","amount_cents":-1000,"description":"Confidential note"}),201).await;
    let use_one = allocate(&a, &t, &paid, &old, 6000).await;
    allocate(&a, &t, &adj, &old, 1000).await;
    let earlier = call(&a, &t, AR, period(-40, -1), 200).await;
    reconciled(&earlier);
    assert_eq!(earlier["opening_cents"], 10000);
    assert_eq!(earlier["closing_cents"], 4300);
    assert_eq!(earlier["aging"], json!([0, 2300, 0, 10000]));
    assert_eq!(item(&earlier, &paid)["provider"], "");
    assert_eq!(item(&earlier, &second)["gross_cents"], 2300);
    let now = call(&a, &t, AR, period(0, 0), 200).await;
    reconciled(&now);
    assert_eq!(item(&now, &old)["patient_cents"], 6000);
    assert_eq!(item(&now, &old)["adjustment_cents"], -1000);
    assert_eq!(item(&now, &old)["closing_cents"], 3000);
    assert_eq!(item(&now, &paid)["closing_cents"], -2000);
    assert_eq!(now["opening_cents"], earlier["closing_cents"]);
    assert_eq!(now["closing_cents"], 3300);
    assert!(!now.to_string().contains("Confidential note"));
    reverse(&a, &t, &use_one).await;
    allocate(&a, &t, &paid, &second, 2000).await;
    call(&a,&t,"/api/refunds/create",json!({"patient_id":1,"payment_id":paid["id"],"amount_cents":5000,"reason":"Return cash","request_id":"provider-refund-return-001"}),201).await;
    let final_day = call(&a, &t, AR, period(0, 0), 200).await;
    reconciled(&final_day);
    assert_eq!(
        item(&final_day, &old)["events"].as_array().unwrap().len(),
        3
    );
    assert_eq!(item(&final_day, &old)["patient_cents"], 0);
    assert_eq!(item(&final_day, &second)["patient_cents"], 2000);
    assert_eq!(item(&final_day, &paid)["closing_cents"], -1000);
    assert_eq!(final_day["closing_cents"], 8300);
    assert_eq!(call(&a, &t, AR, period(-40, -1), 200).await, earlier);
}
#[tokio::test]
async fn provider_ar_tracks_family_credit_to_its_service_and_does_not_count_a_transfer_as_production()
 {
    let (a, t, _) = demo_with_admin().await;
    super::cycles::edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    let origin = post(&a, &t, 1, -5000, "Dr A", -50).await;
    let moved = transfer(&a, &t, 1, 4, &origin["id"], 3500).await;
    let charge = post(&a, &t, 4, 8000, "Dr B", 0).await;
    let receipt = json!({"id":moved["credit_id"]});
    allocate(&a, &t, &receipt, &charge, 1000).await;
    let today = call(&a, &t, AR, period(0, 0), 200).await;
    reconciled(&today);
    assert_eq!(today["opening_cents"], -5000);
    assert_eq!(today["closing_cents"], 3000);
    assert_eq!(today["credit_cents"], 4000);
    assert_eq!(today["rows"].as_array().unwrap().len(), 3);
    assert_eq!(item(&today, &charge)["patient_cents"], 1000);
    assert_eq!(item(&today, &charge)["provider"], "Dr B");
    assert_eq!(item(&today, &receipt)["receipt_id"], origin["id"]);
    assert_eq!(item(&today, &receipt)["category"], "patient");
    assert_eq!(
        item(&today, &charge)["events"][1]["receipt_id"],
        origin["id"]
    );
}

#[tokio::test]
async fn provider_ar_separates_payer_activity_and_roles_and_rejects_invalid_ranges() {
    let (a, t, _) = demo_with_admin().await;
    let p = super::exchange::plan(&a, &t).await;
    let cl = super::exchange::create(&a, &t, &p, 1, "self").await;
    super::evidence::submit(&a, &t, &cl, 200).await;
    call(
        &a,
        &t,
        &format!("/api/claims/{}/receive", cl["id"]),
        json!({"amount_cents":3000}),
        200,
    )
    .await;
    let s = state(&a, &t).await;
    let source = &s["ledger"][0];
    allocate(&a, &t, &s["ledger"][1], source, 2500).await;
    for role in ["billing", "clinician", "read_only", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        let permitted = matches!(role, "billing" | "read_only");
        let report = call(&a, &u, AR, period(0, 0), if permitted { 200 } else { 403 }).await;
        if !permitted {
            continue;
        }
        reconciled(&report);
        assert_eq!(report["credit_cents"], 500);
        assert_eq!(item(&report, source)["code"], "DEMO-EXAM");
        assert_eq!(item(&report, source)["insurance_cents"], 2500);
        assert_eq!(item(&report, source)["closing_cents"], 6000);
    }
    call(&a, &t, AR, period(0, -1), 422).await;
    call(&a, &t, AR, period(0, 1), 422).await;
}
