use super::implants::state;
use super::member_offers::{SIGN, family, offer, paper, selection};
use super::memberships::{PUBLISH, publish, setup, terms};
use super::ortho::{call, date_at};
use super::*;
pub(super) const ACT: &str = "/api/memberships/activate";
pub(super) const REVERSE: &str = "/api/memberships/reverse";
pub(super) async fn ready(a: &Router, t: &str, q: &Value) -> Value {
    let r = offer(a, t, q).await;
    let d = call(a, t, SIGN, paper(&r), 200).await;
    json!({"patient_id":1,"id":r["id"],"decision_id":d["id"],"revision":2,"confirm":true,"request_id":"approved-activate-once-0001","price_cents":r["snapshot"]["household"]["price_cents"],"first_due_date":q["start"]})
}
pub(super) async fn activate(a: &Router, t: &str, q: &Value) -> Value {
    call(a, t, ACT, ready(a, t, q).await, 200).await
}
pub(super) async fn join(a: &Router, t: &str) -> Value {
    activate(a, t, &selection(&setup(a, t).await)).await
}
pub(super) async fn service(a: &Router, t: &str, pid: i64, code: &str, fee: i64) -> Value {
    let p=call(a,t,"/api/procedures",json!({"patient_id":pid,"provider":"Dr. Morgan","tooth":"3","code":code,"description":"Fictional service","fee_cents":fee}),201).await;
    call(
        a,
        t,
        &format!("/api/procedures/{}/complete", p["id"]),
        json!({}),
        200,
    )
    .await
}
pub(super) fn undo(u: &Value) -> Value {
    json!({"patient_id":u["patient_id"],"use_id":u["id"],"discount_cents":u["discount_cents"],"reason":"Eligibility corrected","confirm":true,"request_id":format!("return-membership-{}",u["id"])})
}
#[tokio::test]
async fn member_benefits_activate_exact_signed_household_once_and_start_individual_allowances() {
    let (a, t, _) = demo_with_admin().await;
    let q = family(&a, &t).await;
    let v = ready(&a, &t, &q).await;
    for (k, x) in [
        ("price_cents", json!(1)),
        ("revision", json!(1)),
        ("first_due_date", date_at(1)),
        ("decision_id", json!(999)),
    ] {
        let mut bad = v.clone();
        bad[k] = x;
        call(&a, &t, ACT, bad, 409).await;
    }
    let billing = demo_staff(&a, &t, "billing").await;
    let receipt = call(&a, &billing, ACT, v.clone(), 200).await;
    assert_eq!(receipt, call(&a, &billing, ACT, v.clone(), 200).await);
    let mut duplicate = v.clone();
    duplicate["request_id"] = json!("different-request-member2");
    call(&a, &billing, ACT, duplicate, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["membership_signups"].as_array().unwrap().len(), 1);
    assert_eq!(s["membership_terms"].as_array().unwrap().len(), 2);
    assert_eq!(s["membership_terms"][1]["price_cents"], 10500);
    assert_eq!(s["membership_offers"][0]["status"], "active");
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(s["ledger"][0]["amount_cents"], 25500);
    assert_eq!(s["ledger"][0]["patient_id"], 1);
    assert_eq!(
        s["payment_plans"][0]["schedule"],
        s["membership_offers"][0]["snapshot"]["schedule"]
    );
    let clinician = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    for pid in [1, 4] {
        service(&a, &clinician, pid, "REVIEW", 8500).await;
        service(&a, &clinician, pid, "DEMO-EXAM", 8500).await;
        service(&a, &clinician, pid, "REVIEW", 8500).await;
    }
    let s = state(&a, &t).await;
    let uses = s["membership_uses"].as_array().unwrap();
    assert_eq!(
        uses.iter()
            .map(|r| r["discount_cents"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [8500, 8500, 0, 8500, 8500, 0]
    );
    assert_eq!(uses[5]["line"]["source"], "frequency");
    assert_eq!(s["allocations"].as_array().unwrap().len(), 4);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 11);
    assert!(
        state(&a, &clinician).await["membership_signups"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
}
#[tokio::test]
async fn member_benefits_completion_uses_original_version_and_corrects_by_offset_without_repricing()
{
    let (a, t, _) = demo_with_admin().await;
    let prior = setup(&a, &t).await;
    activate(&a, &t, &selection(&prior)).await;
    let mut updated = terms();
    updated["default_bps"] = json!(500);
    call(&a, &t, PUBLISH, publish(updated, &prior, "new"), 200).await;
    let first = call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    assert_eq!(
        call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await,
        first
    );
    for (code, n) in [
        ("EXCLUDED", 500),
        ("HALF", 111),
        ("DEFAULT", 110),
        ("HALF", 50000),
        ("REVIEW", 10),
    ] {
        service(&a, &t, 1, code, n).await;
    }
    let before = state(&a, &t).await;
    let uses = before["membership_uses"].as_array().unwrap();
    assert_eq!(
        uses.iter()
            .map(|r| r["discount_cents"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [8500, 0, 56, 17, 16427, 0]
    );
    assert_eq!(uses[4]["line"]["capped"], true);
    let u = &uses[0];
    let v = undo(u);
    let url = format!("/api/allocations/{}/reverse", u["allocation_id"]);
    call(&a, &t, &url, json!({"reason":"Try another path"}), 409).await;
    let r = call(&a, &t, REVERSE, v.clone(), 200).await;
    assert_eq!(r, call(&a, &t, REVERSE, v.clone(), 200).await);
    let mut again = v.clone();
    again["request_id"] = json!("again-undo-membership-1");
    call(&a, &t, REVERSE, again, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(before["procedures"], after["procedures"]);
    let old = before["ledger"].as_array().unwrap();
    assert_eq!(&after["ledger"].as_array().unwrap()[..old.len()], old);
    assert_eq!(after["ledger"][old.len()]["amount_cents"], 8500);
    assert_eq!(after["allocations"][0]["status"], "reversed");
    let allocation = after["allocations"].as_array().unwrap().last().unwrap();
    assert_eq!(allocation["charge_id"], r["adjustment_id"]);
    assert_eq!(allocation["credit_id"], u["discount_id"]);
    call(
        &a,
        &t,
        &format!("/api/allocations/{}/reverse", allocation["id"]),
        json!({"reason":"Reject generic reversal"}),
        409,
    )
    .await;
    service(&a, &t, 1, "REVIEW", 8500).await;
    assert_eq!(
        state(&a, &t).await["membership_uses"][6]["discount_cents"],
        8500
    );
}
#[tokio::test]
async fn member_benefits_refuse_to_double_bill_discounted_services_and_later_coverage_suspends_savings()
 {
    let (a, t, _) = demo_with_admin().await;
    join(&a, &t).await;
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    let plan = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Dental","plan_name":"Example accepted"}),
        201,
    )
    .await;
    let e=call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"EX-B","effective_date":date_at(0)}),201).await;
    let q = json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":[3]});
    call(&a, &t, "/api/claims/create", q.clone(), 409).await;
    service(&a, &t, 1, "REVIEW", 10000).await;
    let now = state(&a, &t).await;
    let uses = &now["membership_uses"];
    assert_eq!(uses[1]["line"]["source"], "insurance");
    assert_eq!(uses[1]["discount_cents"], 0);
    call(&a, &t, REVERSE, undo(&uses[1]), 409).await;
    call(&a, &t, REVERSE, undo(&uses[0]), 200).await;
    call(&a, &t, "/api/claims/create", q, 201).await;
}
#[tokio::test]
async fn member_benefits_charges_are_atomic_reserved_and_permission_checked() {
    let (a, t, _) = demo_with_admin().await;
    let v = ready(&a, &t, &selection(&setup(&a, &t).await)).await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    call(&a, &limited, ACT, v.clone(), 403).await;
    let before = state(&a, &t).await;
    assert_eq!(before["ledger"], json!([]));
    assert_eq!(before["membership_terms"], json!([]));
    let r = call(&a, &t, ACT, v.clone(), 200).await;
    for field in [
        "membership_term_id",
        "membership_offer_id",
        "membership_charge_id",
        "membership_reversal_id",
    ] {
        let mut row = json!({"kind":"adjustment","patient_id":1,"description":"Protect automatic adjustments","amount_cents":-500});
        row[field] = r["id"].clone();
        call(&a, &t, "/api/ledger", row, 422).await;
    }
    let p = service(&a, &t, 1, "HALF", 3000).await;
    let s = state(&a, &t).await;
    let u = &s["membership_uses"][0];
    assert_eq!(u["procedure_id"], p["id"]);
    let plan=call(&a,&t,"/api/payment-plans/create",json!({"patient_id":1,"charge_ids":[u["charge_id"]],"title":"Reserve remaining service","frequency":"monthly","first_due_date":date_at(1),"installment_count":1}),201).await;
    assert_eq!(plan["principal_cents"], 1500);
    call(&a, &t, REVERSE, undo(u), 409).await;
    call(
        &a,
        &t,
        &format!("/api/payment-plans/{}/close", plan["id"]),
        json!({"revision":1,"reason":"End this plan"}),
        200,
    )
    .await;
    call(&a, &limited, REVERSE, undo(u), 403).await;
    let now = state(&a, &t).await;
    assert_eq!(now["ledger"], s["ledger"]);
    assert_eq!(now["allocations"], s["allocations"]);
    assert_eq!(now["membership_returns"], json!([]));
    call(&a, &t, REVERSE, undo(u), 200).await;
}
#[tokio::test]
async fn member_benefits_future_personal_terms_do_not_discount_previous_service_or_move_original_fees()
 {
    let (a, t, _) = demo_with_admin().await;
    let mut q = selection(&setup(&a, &t).await);
    q["start"] = date_at(1);
    q["billing"] = json!("once");
    let receipt = activate(&a, &t, &q).await;
    let s = state(&a, &t).await;
    assert_eq!(receipt["payment_plan_id"], s["payment_plans"][0]["id"]);
    let lines = s["payment_plans"][0]["schedule"].as_array().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["due_date"], date_at(1));
    assert_eq!(lines[0]["amount_cents"], 15000);
    service(&a, &t, 1, "REVIEW", 3000).await;
    let after = state(&a, &t).await;
    assert_eq!(after["membership_uses"], json!([]));
    assert_eq!(after["ledger"][1]["amount_cents"], 3000);
}
#[tokio::test]
async fn member_benefits_a_staff_restriction_on_adjustments_rolls_back_dependent_reallocations() {
    let (a, t, _) = demo_with_admin().await;
    join(&a, &t).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    service(&a, &clinician, 1, "REVIEW", 8000).await;
    let before = state(&a, &t).await;
    let use_item = &before["membership_uses"][0];
    assert_eq!(use_item["discount_cents"], 8000);
    let staff = demo_staff(&a, &t, "receptionist").await;
    call(&a, &staff, REVERSE, undo(use_item), 403).await;
    let mut wrong = undo(use_item);
    wrong["patient_id"] = json!(4);
    call(&a, &t, REVERSE, wrong, 422).await;
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["adjust"])).await;
    call(&a, &blocked, REVERSE, undo(use_item), 403).await;
    let after = state(&a, &t).await;
    assert_eq!(after["membership_returns"], json!([]));
    assert_eq!(after["ledger"], before["ledger"]);
    assert_eq!(after["allocations"], before["allocations"]);
}
