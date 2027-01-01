use super::implants::state;
use super::memberships::{PUBLISH, publish, setup, terms};
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::*;

pub(super) const PREVIEW: &str = "/api/memberships/preview";
pub(super) const OFFER: &str = "/api/memberships/offer";
pub(super) const COPY: &str = "/api/memberships/agreement";
pub(super) const SIGN: &str = "/api/memberships/decision";
const END: &str = "/api/memberships/withdraw";
pub(super) fn selection(p: &Value) -> Value {
    json!({"plan_id":p["id"],"patient_id":1,"member_ids":[1],"start":date_at(0),"valid_through":date_at(0),"billing":"monthly"})
}
pub(super) async fn proposal(a: &Router, t: &str, q: &Value) -> Value {
    let report = call(a, t, PREVIEW, q.clone(), 200).await;
    json!({"selection":q,"request_id":"new-membership-offer-0001","digest":report["digest"],"confirm":true})
}
pub(super) async fn offer(a: &Router, t: &str, q: &Value) -> Value {
    let v = proposal(a, t, q).await;
    let result = call(a, t, OFFER, v.clone(), 200).await;
    assert_eq!(result, call(a, t, OFFER, v, 200).await);
    result
}
fn pass(x: &Value) -> Value {
    json!({"patient_id":1,"membership_id":x["id"],"form_ids":[],"show_balance":false})
}
pub(super) fn paper(x: &Value) -> Value {
    json!({"patient_id":1,"id":x["id"],"revision":1,"choice":"signed","signer_name":"Alex Rivera","reference":"Private document LOC-A","confirm":true,"request_id":"member-paper-decision-0001"})
}
fn answer(x: &Value) -> Value {
    json!({"action":"membership","id":x["id"],"revision":1,"signer_name":"Alex Rivera","choice":"signed","confirm":true})
}
pub(super) async fn family(a: &Router, t: &str) -> Value {
    let p = setup(a, t).await;
    assert_eq!(
        authenticated_request(a, t, "PUT", "/api/patients/4", json!({"guarantor_id":1}))
            .await
            .0,
        200
    );
    let mut q = selection(&p);
    q["member_ids"] = json!([1, 4]);
    q
}
#[test]
fn member_offers_dates_include_nonexistent_anniversary_and_month_ends() {
    use crate::memberships::agreements::through;
    for (from, months, end) in [
        ("2027-01-31", 1, "2027-02-28"),
        ("2028-02-29", 12, "2029-02-28"),
        ("2027-01-01", 12, "2027-12-31"),
        ("2027-01-30", 3, "2027-04-29"),
    ] {
        assert_eq!(
            through(from.parse().unwrap(), months)
                .ok()
                .unwrap()
                .to_string(),
            end
        );
    }
}
#[tokio::test]
async fn member_offers_a_single_authorized_person_can_sign_or_decline_only_the_shared_version() {
    let (a, t, _) = demo_with_admin().await;
    let q = selection(&setup(&a, &t).await);
    let x = offer(&a, &t, &q).await;
    let (u, v) = open(&a, &t, pass(&Value::Null)).await;
    assert!(v["membership"].is_null());
    act(&a, &u, answer(&x), 409).await;
    let (u, v) = open(&a, &t, pass(&x)).await;
    let s = &v["membership"];
    assert_eq!(s["status"], "offered");
    assert_eq!(s["total_cents"], 15000);
    assert_eq!(s["terms"]["code"], "CARE");
    assert_eq!(s["schedule"].as_array().unwrap().len(), 12);
    for key in [
        "Private",
        "Jamie",
        "patient_id",
        "guarantor_id",
        "fingerprint",
        "reference",
        "request_id",
        "recorded_by",
        "identity",
        "digest",
        "Practice Admin",
    ] {
        assert!(!s.to_string().contains(key), "{key}")
    }
    for (k, value, status) in [
        ("confirm", json!(false), 422),
        ("signer_name", json!("Jamie Chen"), 422),
        ("choice", json!("unknown"), 422),
        ("reference", json!("x"), 422),
        ("revision", json!(99), 409),
        ("id", json!(99), 409),
    ] {
        let mut wrong = answer(&x);
        wrong[k] = value;
        act(&a, &u, wrong, status).await;
    }
    let signed = act(&a, &u, answer(&x), 200).await;
    assert_eq!(signed["membership"]["decision"]["channel"], "portal");
    act(&a, &u, answer(&x), 409).await;
    let now = state(&a, &t).await;
    assert_eq!(now["membership_decisions"].as_array().unwrap().len(), 1);
    assert_eq!(now["payment_plans"], json!([]));
    assert_eq!(now["ledger"], json!([]));
    call(
        &a,
        &t,
        END,
        json!({"patient_id":1,"id":x["id"],"revision":2,"reason":"Reconsidered","confirm":true}),
        200,
    )
    .await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["membership"].is_null());
    let mut next = proposal(&a, &t, &q).await;
    next["request_id"] = json!("next-offer-request-01");
    let second = call(&a, &t, OFFER, next, 200).await;
    let (u, _) = open(&a, &t, pass(&second)).await;
    let mut decline = answer(&second);
    decline["choice"] = json!("declined");
    assert_eq!(
        act(&a, &u, decline, 200).await["membership"]["status"],
        "declined"
    );
}
#[tokio::test]
async fn member_offers_family_and_additional_rates_require_paper_and_one_responsible_person() {
    let (a, t, _) = demo_with_admin().await;
    let q = family(&a, &t).await;
    let staff = demo_staff(&a, &t, "billing").await;
    let mut bad = q.clone();
    for members in [json!([1, 1]), json!([1, 7]), json!([4, 1]), json!([])] {
        bad["member_ids"] = members;
        call(&a, &staff, PREVIEW, bad.clone(), 422).await;
    }
    let x = offer(&a, &staff, &q).await;
    let s = &x["snapshot"];
    assert_eq!(s["household"]["price_cents"], 25500);
    assert_eq!(s["schedule"][0]["amount_cents"], 2125);
    call(&a, &t, ISSUE, pass(&x), 409).await;
    call(&a, &staff, PREVIEW, q.clone(), 409).await;
    let mut dependent = q.clone();
    dependent["patient_id"] = json!(4);
    dependent["member_ids"] = json!([4]);
    call(&a, &staff, PREVIEW, dependent, 409).await;
    let mut wrong = paper(&x);
    wrong["signer_name"] = json!("Jamie Chen");
    call(&a, &staff, SIGN, wrong, 422).await;
    let y = call(&a, &staff, SIGN, paper(&x), 200).await;
    assert_eq!(y, call(&a, &staff, SIGN, paper(&x), 200).await);
    let request = json!({"patient_id":1,"id":x["id"],"revision":2});
    let copy = call(&a, &staff, COPY, request.clone(), 200).await;
    assert_eq!(copy["members"][1]["price_cents"], 10500);
    assert!(!copy.to_string().contains("Private document"));
    assert_eq!(
        authenticated_request(
            &a,
            &t,
            "PUT",
            "/api/patients/4",
            json!({"guarantor_id":null})
        )
        .await
        .0,
        200
    );
    call(&a, &staff, COPY, request, 422).await;
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn member_offers_recheck_policy_on_publication_coverage_and_before_choice() {
    let (a, t, _) = demo_with_admin().await;
    let p = setup(&a, &t).await;
    let mut q = selection(&p);
    q["start"] = date_at(6);
    q["valid_through"] = date_at(7);
    call(&a, &t, PREVIEW, q.clone(), 409).await;
    q["valid_through"] = date_at(4);
    let stale = proposal(&a, &t, &q).await;
    let mut d = terms();
    d["family_cents"] = json!(9000);
    let current = call(&a, &t, PUBLISH, publish(d, &p, "next"), 200).await;
    call(&a, &t, OFFER, stale, 409).await;
    q["plan_id"] = current["id"].clone();
    let x = offer(&a, &t, &q).await;
    let (u, _) = open(&a, &t, pass(&x)).await;
    let plan = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Dental","plan_name":"Example PPO"}),
        201,
    )
    .await;
    call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"EX-1","effective_date":date_at(20)}),201).await;
    act(&a, &u, answer(&x), 409).await;
    call(&a, &t, SIGN, paper(&x), 409).await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["membership"].is_null());
}
#[tokio::test]
async fn member_offers_permissions_and_household_contact_holds_protect_signing_and_documents() {
    let (a, t, _) = demo_with_admin().await;
    let q = selection(&setup(&a, &t).await);
    let r = offer(&a, &t, &q).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, PREVIEW, q.clone(), 403).await;
        call(&a, &staff, SIGN, paper(&r), 403).await;
        call(&a, &staff, ISSUE, pass(&r), 403).await;
    }
    let limited = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    call(&a, &limited, SIGN, paper(&r), 403).await;
    let (u, _) = open(&a, &t, pass(&r)).await;
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"hold","note":"Staff note","expected_balance_cents":0,"request_id":"protect-membership-01"}),201).await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["membership"].is_null());
    call(&a, &t, SIGN, paper(&r), 409).await;
}
