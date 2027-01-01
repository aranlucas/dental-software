use super::financing::{charge, offer};
use super::implants::state;
use super::ortho::call;
use super::portal::{act, enter};
use super::*;
pub(super) const PAPER: &str = "/api/financing/paper";
pub(super) fn signed(x: &Value, n: i64) -> Value {
    json!({"patient_id":1,"offer_id":x["id"],"revision":1,"signer_name":"Alex Rivera","choice":n,"reference":"Fictional document 017","confirm":true,"request_id":"record-signed-agreement-01"})
}
pub(super) async fn setup(a: &Router, t: &str) -> Value {
    let id = charge(a, t).await;
    offer(a, t, &id).await
}
async fn share(a: &Router, t: &str, id: Value) -> (String, Value) {
    let pass = call(
        a,
        t,
        "/api/portal/issue",
        json!({"patient_id":1,"financing_id":id,"show_balance":false,"form_ids":[]}),
        200,
    )
    .await;
    enter(a, json!({"pass":pass["pass"]})).await
}
fn answer(x: &Value, n: i64) -> Value {
    json!({"action":"financing","offer_id":x["id"],"revision":1,"signer_name":"Alex Rivera","choice":n,"confirm":true})
}
fn agreement(x: &Value) -> String {
    format!("/api/financing/agreement/{}", x["id"])
}
fn rev(n: i64) -> Value {
    json!({"patient_id":1,"revision":n})
}
#[tokio::test]
async fn financing_agreement_portal_takes_one_exact_choice_with_no_account_release() {
    let (a, t, _) = demo_with_admin().await;
    let x = setup(&a, &t).await;
    let private = [
        "charge_ids",
        "charges",
        "guarantor_id",
        "Desk only",
        "Private lab",
        "digest",
        "reference",
        "Practice Admin",
        "Jamie Chen",
        "fingerprint",
        "request_id",
        "recorded_by",
    ];
    let (u, first) = share(&a, &t, Value::Null).await;
    assert!(first["financing"].is_null());
    act(&a, &u, answer(&x, 1), 409).await;
    let (u, initial) = share(&a, &t, x["id"].clone()).await;
    assert_eq!(initial["financing"]["options"], x["snapshot"]["options"]);
    for key in private {
        assert!(!initial["financing"].to_string().contains(key));
    }
    assert!(initial["account"].is_null());
    for (k, val, code) in [
        ("offer_id", json!(999), 409),
        ("choice", json!(7), 422),
        ("choice", json!(-1), 422),
        ("revision", json!(2), 409),
        ("confirm", json!(false), 422),
        ("reference", json!("bogus"), 422),
        ("signer_name", json!("Jamie Chen"), 422),
    ] {
        let mut wrong = answer(&x, 1);
        wrong[k] = val;
        act(&a, &u, wrong, code).await;
    }
    let view = act(&a, &u, answer(&x, 1), 200).await;
    let r = &view["financing"];
    assert_eq!(r["status"], "signed");
    assert_eq!(r["option"], x["snapshot"]["options"][0]);
    assert!(r["options"].is_null());
    assert_eq!(r["channel"], "portal");
    assert_eq!(r["signer_name"], "Alex Rivera");
    for key in private {
        assert!(!r.to_string().contains(key));
    }
    act(&a, &u, answer(&x, 2), 409).await;
    call(&a, &t, PAPER, signed(&x, 2), 409).await;
    let copy = call(&a, &t, &agreement(&x), rev(2), 200).await;
    assert_eq!(&copy, r);
    let s = state(&a, &t).await;
    assert_eq!(s["financing_offers"][0]["snapshot"], x["snapshot"]);
    assert_eq!(s["financing_decisions"].as_array().unwrap().len(), 1);
    assert_eq!(
        s["financing_decisions"][0]["recorded_by"]["role"],
        "patient_portal"
    );
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(s["payment_plans"], json!([]));
}
#[tokio::test]
async fn financing_agreement_desk_verifies_guarantor_and_separates_paper_references() {
    let (a, t, _) = demo_with_admin().await;
    assert_eq!(
        authenticated_request(&a, &t, "PUT", "/api/patients/1", json!({"guarantor_id":4}))
            .await
            .0,
        200
    );
    let x = setup(&a, &t).await;
    call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"financing_id":x["id"],"show_balance":false,"form_ids":[]}),
        409,
    )
    .await;
    let mut d = signed(&x, 2);
    call(&a, &t, PAPER, d.clone(), 422).await;
    d["signer_name"] = json!("Jamie Chen");
    let mut invalid = d.clone();
    invalid["reference"] = json!(" ");
    call(&a, &t, PAPER, invalid, 422).await;
    let saved = call(&a, &t, PAPER, d.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, PAPER, d.clone(), 200).await);
    d["choice"] = json!(1);
    call(&a, &t, PAPER, d, 409).await;
    let r = call(&a, &t, &agreement(&x), rev(2), 200).await;
    assert_eq!(r["option"], x["snapshot"]["options"][1]);
    assert!(!r.to_string().contains("document 017"));
    assert_eq!(r["signer_name"], "Jamie Chen");
    assert_eq!(
        authenticated_request(
            &a,
            &t,
            "PUT",
            "/api/patients/4",
            json!({"name":"Different guarantor name"})
        )
        .await
        .0,
        200
    );
    call(&a, &t, &agreement(&x), rev(2), 422).await;
}
#[tokio::test]
async fn financing_agreement_rechecks_credit_on_refresh_and_signature() {
    let (a, t, _) = demo_with_admin().await;
    let x = setup(&a, &t).await;
    let (u, _) = share(&a, &t, x["id"].clone()).await;
    call(&a,&t,"/api/ledger",json!({"patient_id":1,"kind":"payment","amount_cents":-4000,"description":"Credit before agreement"}),201).await;
    let view = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert!(view["financing"].is_null());
    act(&a, &u, answer(&x, 1), 409).await;
    call(&a, &t, PAPER, signed(&x, 2), 409).await;
    assert_eq!(state(&a, &t).await["financing_decisions"], json!([]));
}
#[tokio::test]
async fn financing_agreement_admin_controls_release_and_statement_holds_block_signed_copies() {
    let (a, t, _) = demo_with_admin().await;
    let x = setup(&a, &t).await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    call(&a, &limited, PAPER, signed(&x, 1), 403).await;
    for role in ["receptionist", "clinician", "billing", "read_only"] {
        let u = if role == "billing" {
            limited.clone()
        } else {
            demo_staff(&a, &t, role).await
        };
        call(
            &a,
            &u,
            "/api/portal/issue",
            json!({"patient_id":1,"form_ids":[],"financing_id":x["id"],"show_balance":false}),
            403,
        )
        .await;
    }
    call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":4,"form_ids":[],"financing_id":x["id"],"show_balance":false}),
        422,
    )
    .await;
    let (u, _) = share(&a, &t, x["id"].clone()).await;
    let v = act(&a, &u, answer(&x, 0), 200).await;
    assert_eq!(v["financing"]["status"], "declined");
    assert!(v["financing"]["option"].is_null());
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"hold","note":"On hold","request_id":"pause-signed-copy-01","expected_balance_cents":120000}),201).await;
    call(&a, &t, &agreement(&x), rev(2), 409).await;
    let view = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert!(view["financing"].is_null());
}
#[tokio::test]
async fn financing_agreement_preserves_the_choice_after_staff_void_and_blocks_print() {
    let (a, t, _) = demo_with_admin().await;
    let x = setup(&a, &t).await;
    let (u, _) = share(&a, &t, x["id"].clone()).await;
    let d = call(&a, &t, PAPER, signed(&x, 1), 200).await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["financing"].is_null());
    let path = format!("/api/financing/withdraw/{}", x["id"]);
    let void = call(
        &a,
        &t,
        &path,
        json!({"patient_id":1,"revision":2,"note":"Changed my mind","confirm":true}),
        200,
    )
    .await;
    assert_eq!(void["decision_id"], d["id"]);
    assert_eq!(void["status"], "withdrawn");
    assert_eq!(state(&a, &t).await["financing_decisions"][0], d);
    call(&a, &t, &agreement(&x), rev(3), 409).await;
}
