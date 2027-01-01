use super::cycles::{edit, line};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const REPORT: &str = "/api/income/report";
pub(super) fn period(basis: &str) -> Value {
    json!({"basis":basis,"from":date_at(0),"through":date_at(0)})
}
pub(super) async fn report(a: &Router, t: &str, basis: &str) -> Value {
    call(a, t, REPORT, period(basis), 200).await
}
pub(super) async fn post(
    a: &Router,
    t: &str,
    pid: i64,
    amount: i64,
    provider: &str,
    days: i64,
) -> Value {
    let mut v = json!({"patient_id":pid,"kind":if amount<0{"payment"}else{"charge"},"amount_cents":amount,"provider":provider,"description":"Staff memo should stay private","service_date":date_at(days)});
    if amount < 0 {
        v["payment_method"] = json!("cash");
    }
    call(a, t, "/api/ledger", v, 201).await
}
pub(super) async fn allocate(
    a: &Router,
    t: &str,
    credit: &Value,
    charge: &Value,
    amount: i64,
) -> Value {
    call(a,t,"/api/allocations/create",json!({"patient_id":charge["patient_id"],"charge_id":charge["id"],"credit_id":credit["id"],"amount_cents":amount}),201).await
}
pub(super) async fn reverse(a: &Router, t: &str, allocation: &Value) {
    call(
        a,
        t,
        &format!("/api/allocations/{}/reverse", allocation["id"]),
        json!({"reason":"New split"}),
        200,
    )
    .await;
}
pub(super) async fn transfer(
    a: &Router,
    t: &str,
    from: i64,
    to: i64,
    credit_id: &Value,
    amount: i64,
) -> Value {
    call(a,t,"/api/cashier/transfer",json!({"guarantor_id":1,"from_id":from,"to_id":to,"credit_id":credit_id,"amount_cents":amount,"reason":"Household decision","request_id":format!("income-family-transfer-{credit_id}"),"confirm":true}),201).await
}
#[tokio::test]
async fn income_uses_the_charge_provider_and_splits_across_services_without_counting_refunds_twice()
{
    let (a, t, _) = demo_with_admin().await;
    let credit = post(&a, &t, 1, -10500, "Front Desk", -2).await;
    let first = post(&a, &t, 1, 5000, "Dr Park", -1).await;
    let second = post(&a, &t, 1, 6500, "Dr Chen", 0).await;
    allocate(&a, &t, &credit, &first, 4200).await;
    allocate(&a, &t, &credit, &second, 5000).await;
    call(&a,&t,"/api/refunds/create",json!({"patient_id":1,"payment_id":credit["id"],"amount_cents":1000,"reason":"Return","request_id":"income-test-refund-01"}),201).await;
    let before = state(&a, &t).await;
    let r = report(&a, &t, "allocation").await;
    let cash = &r["cash"];
    assert_eq!(cash["opening_cents"], 10500);
    assert_eq!(cash["patient_cents"], 0);
    assert_eq!(cash["refund_cents"], 1000);
    assert_eq!(cash["applied_cents"], 9200);
    assert_eq!(cash["closing_cents"], 300);
    assert_eq!(cash["difference_cents"], 0);
    assert_eq!(r["items"][0]["provider"], "Dr Park");
    assert_eq!(r["items"][0]["receipt_provider"], "Front Desk");
    assert_eq!(r["items"][1]["provider"], "Dr Chen");
    assert_eq!(r["items"][0]["advance"], true);
    assert_eq!(r["outstanding"][0]["open_cents"], 800);
    assert_eq!(r["outstanding"][1]["open_cents"], 1500);
    assert_eq!(r["pool"][0]["remaining_cents"], 300);
    assert!(!r.to_string().contains("Staff memo"));
    assert_eq!(report(&a, &t, "receipt").await["net_cents"], 0);
    assert_eq!(report(&a, &t, "service").await["net_cents"], 5000);
    let at = call(
        &a,
        &t,
        REPORT,
        json!({"basis":"receipt","from":date_at(-2),"through":date_at(-2),"as_of":date_at(0)}),
        200,
    )
    .await;
    assert_eq!(at["net_cents"], 9200);
    let then = call(
        &a,
        &t,
        REPORT,
        json!({"basis":"receipt","from":date_at(-2),"through":date_at(-2)}),
        200,
    )
    .await;
    assert_eq!(then["net_cents"], 0);
    assert_eq!(then["cash"]["closing_cents"], 10500);
    assert_eq!(then["outstanding"], json!([]));
    assert_eq!(before, state(&a, &t).await);
}
#[tokio::test]
async fn income_tracks_two_household_moves_back_to_the_original_bank_deposit_once() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    edit(&a, &t, 7, json!({"guarantor_id":1})).await;
    let payment = post(&a, &t, 1, -10000, "", -6).await;
    let one = transfer(&a, &t, 1, 4, &payment["id"], 8000).await;
    let two = transfer(&a, &t, 4, 7, &one["credit_id"], 6000).await;
    let charge = post(&a, &t, 7, 5000, "Dr Lane", 0).await;
    allocate(&a, &t, &json!({"id":two["credit_id"]}), &charge, 5000).await;
    let v = report(&a, &t, "allocation").await;
    assert_eq!(v["cash"]["difference_cents"], 0);
    assert_eq!(v["cash"]["opening_cents"], 10000);
    assert_eq!(v["cash"]["closing_cents"], 5000);
    assert_eq!(v["pool"].as_array().unwrap().len(), 3);
    let row = &v["items"][0];
    assert_eq!(row["transferred"], true);
    assert_eq!(row["receipt_id"], payment["id"]);
    assert_eq!(row["source_id"], 1);
    assert_eq!(row["patient_id"], 7);
    assert_eq!(row["credit_id"], two["credit_id"]);
    assert_eq!(report(&a, &t, "deposit").await["net_cents"], 0);
    let slip=call(&a,&t,"/api/books/deposits",json!({"request_id":"income-deposit-0001","reference":"Bag 1","bank":"1000","day":date_at(0),"ledger_ids":[payment["id"]],"expected_cents":10000,"confirm":true}),201).await;
    assert_eq!(report(&a, &t, "deposit").await["net_cents"], 5000);
    call(
        &a,
        &t,
        &format!("/api/books/deposits/{}/void", slip["id"]),
        json!({"revision":1,"reason":"Correction"}),
        200,
    )
    .await;
    assert_eq!(report(&a, &t, "deposit").await["net_cents"], 0);
}
#[tokio::test]
async fn income_treats_releases_as_negative_movements_and_excludes_noncash_offsets() {
    let (a, t, _) = demo_with_admin().await;
    let credit = line(&a, &t, 1, -5000).await;
    let debit = line(&a, &t, 1, 7000).await;
    let applied = allocate(&a, &t, &credit, &debit, 4000).await;
    reverse(&a, &t, &applied).await;
    let adj = call(
        &a,
        &t,
        "/api/ledger",
        json!({"patient_id":1,"description":"Allowance","kind":"adjustment","amount_cents":-3000}),
        201,
    )
    .await;
    allocate(&a, &t, &adj, &debit, 3000).await;
    let r = report(&a, &t, "allocation").await;
    assert_eq!(r["applied_cents"], 4000);
    assert_eq!(r["reversed_cents"], 4000);
    assert_eq!(r["items"][1]["amount_cents"], -4000);
    assert_eq!(r["items"][0]["active_at_cutoff"], false);
    assert_eq!(r["net_cents"], 0);
    assert_eq!(r["pool"][0]["remaining_cents"], 5000);
    assert_eq!(r["cash"]["difference_cents"], 0);
    assert_eq!(r["outstanding"][0]["open_cents"], 4000);
    assert_eq!(report(&a, &t, "service").await["items"], json!([]));
}
#[tokio::test]
async fn income_links_insurance_to_the_correct_completed_procedure_and_honors_roles() {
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
    let ledger = s["ledger"].as_array().unwrap();
    allocate(&a, &t, &ledger[1], &ledger[0], 3000).await;
    for role in ["billing", "read_only"] {
        let user = demo_staff(&a, &t, role).await;
        let r = report(&a, &user, "allocation").await;
        assert_eq!(r["cash"]["insurance_cents"], 3000);
        assert_eq!(r["cash"]["difference_cents"], 0);
        assert_eq!(r["items"][0]["category"], "procedure");
        assert_eq!(r["items"][0]["code"], "DEMO-EXAM");
        assert_eq!(r["items"][0]["claim_id"], cl["id"]);
    }
    for role in ["clinician", "receptionist"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, REPORT, period("allocation"), 403).await;
    }
    let mut bad = period("allocation");
    bad["as_of"] = date_at(-1);
    call(&a, &t, REPORT, bad, 422).await;
    call(&a, &t, REPORT, period("other"), 422).await;
}
