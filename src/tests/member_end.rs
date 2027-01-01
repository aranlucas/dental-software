use super::implants::state;
use super::member_benefits::{activate, join, service};
use super::member_offers::{PREVIEW, family, selection};
use super::ortho::{call, date_at};
use super::*;
pub(super) const END: &str = "/api/memberships/end";
pub(super) const CHECK: &str = "/api/memberships/end-review";
pub(super) fn scope(t: &Value, mode: &str) -> Value {
    json!({"patient_id":t["patient_id"],"term_id":t["id"],"scope":mode})
}
pub(super) async fn request_end(a: &Router, t: &str, term: &Value, mode: &str) -> Value {
    let q = scope(term, mode);
    let reviewed = call(a, t, CHECK, q.clone(), 200).await;
    json!({"selection":q,"digest":reviewed["digest"],"reason":"Staff verified termination","request_id":format!("terminate-agreement-{mode}-{}",term["id"]),"confirm":true})
}
#[tokio::test]
async fn member_end_removing_one_member_preserves_fees_and_the_others_original_term() {
    let (a, t, _) = demo_with_admin().await;
    let q = family(&a, &t).await;
    activate(&a, &t, &q).await;
    let s = state(&a, &t).await;
    let t1 = &s["membership_terms"][0];
    let t2 = &s["membership_terms"][1];
    let args = request_end(&a, &t, t2, "member").await;
    let result = call(&a, &t, END, args.clone(), 200).await;
    assert_eq!(result, call(&a, &t, END, args, 200).await);
    assert_eq!(result["review"]["remaining"], 1);
    let a1 = state(&a, &t).await;
    assert_eq!(a1["membership_terms"][1]["status"], "ended");
    assert_eq!(a1["membership_terms"][0], *t1);
    assert_eq!(a1["ledger"], s["ledger"]);
    assert_eq!(a1["payment_plans"], s["payment_plans"]);
    assert_eq!(a1["membership_offers"][0]["status"], "active");
    call(&a, &t, CHECK, scope(t1, "void"), 409).await;
    let mut next = selection(&a1["membership_plans"][0]);
    next["patient_id"] = json!(4);
    next["member_ids"] = json!([4]);
    call(&a, &t, PREVIEW, next.clone(), 409).await;
    next["start"] = date_at(1);
    call(&a, &t, PREVIEW, next, 200).await;
    service(&a, &t, 4, "REVIEW", 5000).await;
    service(&a, &t, 1, "REVIEW", 5000).await;
    let after = state(&a, &t).await;
    assert_eq!(after["membership_uses"].as_array().unwrap().len(), 1);
    assert_eq!(after["membership_uses"][0]["patient_id"], 1);
    let last = request_end(&a, &t, t1, "household").await;
    call(&a, &t, END, last, 200).await;
    let final_state = state(&a, &t).await;
    assert_eq!(final_state["membership_offers"][0]["status"], "ended");
    assert_eq!(after["ledger"], final_state["ledger"]);
}
#[tokio::test]
async fn member_end_void_posts_a_protected_offset_closes_the_plan_and_releases_eligibility() {
    let (a, t, _) = demo_with_admin().await;
    let q = family(&a, &t).await;
    activate(&a, &t, &q).await;
    let s = state(&a, &t).await;
    let term = &s["membership_terms"][0];
    let limited = super::permissions::setup(&a, &t, "billing", json!(["adjust"])).await;
    let args = request_end(&a, &t, term, "void").await;
    call(&a, &limited, END, args.clone(), 403).await;
    let failed = state(&a, &t).await;
    for k in [
        "payment_plans",
        "membership_terms",
        "membership_offers",
        "ledger",
        "allocations",
    ] {
        assert_eq!(failed[k], s[k])
    }
    let done = call(&a, &t, END, args.clone(), 200).await;
    assert_eq!(done, call(&a, &t, END, args, 200).await);
    let after = state(&a, &t).await;
    assert_eq!(after["membership_offers"][0]["status"], "void");
    assert_eq!(after["ledger"].as_array().unwrap().len(), 2);
    assert_eq!(after["ledger"][0], s["ledger"][0]);
    assert_eq!(after["ledger"][1]["amount_cents"], -25500);
    assert_eq!(
        after["ledger"][1]["membership_reversal_id"],
        s["ledger"][0]["id"]
    );
    assert_eq!(after["payment_plans"][0]["status"], "closed");
    assert_eq!(after["membership_terms"][1]["status"], "void");
    assert_eq!(after["membership_decisions"], s["membership_decisions"]);
    call(
        &a,
        &t,
        &format!("/api/allocations/{}/reverse", done["allocation_id"]),
        json!({"reason":"Not manually reversible"}),
        409,
    )
    .await;
    call(&a, &t, PREVIEW, q, 200).await;
}
#[tokio::test]
async fn member_end_service_or_authorization_protects_an_unused_fee_from_stale_offsets() {
    let (a, t, _) = demo_with_admin().await;
    join(&a, &t).await;
    let s = state(&a, &t).await;
    let term = &s["membership_terms"][0];
    let old = request_end(&a, &t, term, "void").await;
    let plan = &s["payment_plans"][0];
    let r = super::installments::enroll(&a, &t, plan).await;
    call(&a, &t, END, old.clone(), 409).await;
    call(
        &a,
        &t,
        super::installments::SET,
        super::installments::change(&r, "revoke"),
        200,
    )
    .await;
    let prior = request_end(&a, &t, term, "member").await;
    service(&a, &t, 1, "EXCLUDED", 5000).await;
    call(&a, &t, END, old, 409).await;
    call(&a, &t, END, prior, 409).await;
    let v = request_end(&a, &t, term, "member").await;
    let result = call(&a, &t, END, v, 200).await;
    assert_eq!(result["review"]["members"][0]["services"], 1);
    assert_eq!(result["review"]["members"][0]["saved_cents"], 0);
    let after = state(&a, &t).await;
    assert_eq!(after["payment_plans"], s["payment_plans"]);
    assert_eq!(after["ledger"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn member_end_any_payment_history_blocks_void_even_after_reversal() {
    let (a, t, _) = demo_with_admin().await;
    let m = join(&a, &t).await;
    let s = state(&a, &t).await;
    let term = &s["membership_terms"][0];
    let old = request_end(&a, &t, term, "void").await;
    let credit = call(
        &a,
        &t,
        "/api/ledger",
        json!({"kind":"payment","patient_id":1,"description":"Cash","amount_cents":1000}),
        201,
    )
    .await;
    let allocation=call(&a,&t,"/api/allocations/create",json!({"patient_id":1,"charge_id":m["charge_id"],"credit_id":credit["id"],"amount_cents":1000}),201).await;
    call(&a, &t, END, old, 409).await;
    call(
        &a,
        &t,
        &format!("/api/allocations/{}/reverse", allocation["id"]),
        json!({"reason":"Wrong payment"}),
        200,
    )
    .await;
    call(&a, &t, CHECK, scope(term, "void"), 409).await;
    let now = state(&a, &t).await;
    assert_eq!(now["membership_endings"], json!([]));
    assert_eq!(now["membership_terms"], s["membership_terms"]);
}
