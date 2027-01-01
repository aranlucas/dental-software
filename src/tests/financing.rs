use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const PREVIEW: &str = "/api/financing/preview";
pub(super) const OFFER: &str = "/api/financing/offer";
const AVAILABLE: &str = "/api/financing/available/1";
pub(super) fn selection(id: &Value) -> Value {
    json!({"title":"Payment options","patient_id":1,"valid_through":date_at(0),"charge_ids":[id],"options":[
        {"label":"Monthly","frequency":"monthly","down_cents":20000,"rate_bps":1200,"grace":0,"first":date_at(0),"count":12},
        {"label":"Shorter","frequency":"biweekly","down_cents":10000,"rate_bps":0,"grace":0,"first":date_at(14),"payment_cents":20000}
    ]})
}
pub(super) async fn charge(a: &Router, t: &str) -> Value {
    let post=call(a,t,"/api/ledger",json!({"patient_id":1,"kind":"charge","description":"Private lab note 712","amount_cents":120000}),201).await;
    post["id"].clone()
}
pub(super) fn request(v: &Value, p: &Value) -> Value {
    json!({"selection":v,"digest":p["digest"],"confirm":true,"request_id":"finance-terms-offer-01"})
}
pub(super) async fn offer(a: &Router, t: &str, id: &Value) -> Value {
    let v = selection(id);
    let p = call(a, t, PREVIEW, v.clone(), 200).await;
    call(a, t, OFFER, request(&v, &p), 200).await
}
fn revision(x: &Value) -> Value {
    json!({"patient_id":1,"revision":x["revision"]})
}
fn path(x: &Value, k: &str) -> String {
    format!("/api/financing/{k}/{}", x["id"])
}
#[tokio::test]
async fn financing_offer_release_replays_the_authorized_terms_without_loan_or_charge() {
    let (a, t, _) = demo_with_admin().await;
    let id = charge(&a, &t).await;
    let bill = demo_staff(&a, &t, "billing").await;
    let available = call(&a, &bill, AVAILABLE, Value::Null, 200).await;
    assert_eq!(available["available_cents"], 120000);
    let before = state(&a, &t).await;
    let v = selection(&id);
    let p = call(&a, &bill, PREVIEW, v.clone(), 200).await;
    let s = &p["snapshot"];
    assert_eq!(s["options"][0]["interest_cents"], 6619);
    assert_eq!(s["options"][1]["count"], 6);
    assert_eq!(s["options"][1]["last_cents"], 10000);
    let req = request(&v, &p);
    let x = call(&a, &bill, OFFER, req.clone(), 200).await;
    assert_eq!(x["snapshot"], *s);
    assert_eq!(call(&a, &bill, OFFER, req, 200).await, x);
    let copy = call(&a, &bill, &path(&x, "copy"), revision(&x), 200).await;
    assert_eq!(copy, *s);
    for private in [
        "Private lab",
        "fingerprint",
        "recorded_by",
        "request_id",
        "demo0@example",
        "created_at",
        "Jamie Chen",
    ] {
        assert!(!copy.to_string().contains(private))
    }
    let after = state(&a, &t).await;
    for k in [
        "ledger",
        "payment_plans",
        "allocations",
        "procedures",
        "claims",
    ] {
        assert_eq!(after[k], before[k]);
    }
    assert_eq!(after["financing_offers"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn financing_prevents_overcommitting_unallocated_credits_and_active_charge_reservations() {
    let (a, t, _) = demo_with_admin().await;
    let id = charge(&a, &t).await;
    let x = offer(&a, &t, &id).await;
    call(&a,&t,"/api/ledger",json!({"patient_id":1,"kind":"payment","amount_cents":-7800,"description":"Patient payment"}),201).await;
    call(&a, &t, &path(&x, "copy"), revision(&x), 409).await;
    let open = call(&a, &t, AVAILABLE, Value::Null, 200).await;
    assert_eq!(open["available_cents"], 112200);
    assert_eq!(open["has_credit"], true);
    call(&a, &t, PREVIEW, selection(&id), 409).await;
    let second = charge(&a, &t).await;
    call(&a, &t, PREVIEW, selection(&second), 200).await;
    call(&a,&t,"/api/payment-plans/create",json!({"patient_id":1,"title":"Other plan","first_due_date":date_at(5),"frequency":"monthly","installment_count":4,"charge_ids":[id]}),201).await;
    let changed = call(&a, &t, AVAILABLE, Value::Null, 200).await;
    assert_eq!(changed["committed_cents"], 120000);
    assert_eq!(changed["available_cents"], 112200);
    assert_eq!(changed["charges"].as_array().unwrap().len(), 1);
    call(&a, &t, PREVIEW, selection(&second), 409).await;
    call(&a, &t, PREVIEW, selection(&id), 409).await;
}
#[tokio::test]
async fn financing_rejects_unreviewed_options_stale_names_and_foreign_charges() {
    let (a, t, _) = demo_with_admin().await;
    let id = charge(&a, &t).await;
    let v = selection(&id);
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let mut req = request(&v, &p);
    req["selection"]["options"][0]["count"] = json!(11);
    call(&a, &t, OFFER, req, 409).await;
    let mut wrong = v.clone();
    wrong["patient_id"] = json!(4);
    call(&a, &t, PREVIEW, wrong, 422).await;
    let mut wrong = v.clone();
    wrong["options"][1]["label"] = json!("MONTHLY");
    call(&a, &t, PREVIEW, wrong, 422).await;
    let mut wrong = v.clone();
    wrong["valid_through"] = date_at(91);
    call(&a, &t, PREVIEW, wrong, 422).await;
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"name":"Alternate name"}),
    )
    .await;
    assert_eq!(s, 200);
    call(&a, &t, OFFER, request(&v, &p), 409).await;
    assert_eq!(state(&a, &t).await["financing_offers"], json!([]));
}
#[tokio::test]
async fn financing_staff_visibility_permission_groups_and_withdrawal_control_reprints() {
    let (a, t, _) = demo_with_admin().await;
    let id = charge(&a, &t).await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    let v = selection(&id);
    let p = call(&a, &limited, PREVIEW, v.clone(), 200).await;
    call(&a, &limited, OFFER, request(&v, &p), 403).await;
    let x = offer(&a, &t, &id).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(
            &a,
            &u,
            AVAILABLE,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &u, &path(&x, "copy"), revision(&x), 403).await;
        call(&a, &u, OFFER, request(&v, &p), 403).await;
        assert_eq!(
            state(&a, &u).await["financing_offers"]
                .as_array()
                .unwrap()
                .len(),
            usize::from(role == "read_only")
        );
    }
    let mut r = revision(&x);
    r["note"] = json!("Changed terms");
    r["confirm"] = json!(true);
    call(&a, &limited, &path(&x, "withdraw"), r.clone(), 403).await;
    let y = call(&a, &t, &path(&x, "withdraw"), r.clone(), 200).await;
    assert_eq!(y["snapshot"], x["snapshot"]);
    assert_eq!(y["status"], "withdrawn");
    call(&a, &t, &path(&x, "copy"), revision(&y), 409).await;
    call(&a, &t, &path(&x, "withdraw"), r, 409).await;
}
#[tokio::test]
async fn financing_copy_is_on_hold_until_released_and_checks_for_changed_guarantors() {
    let (a, t, _) = demo_with_admin().await;
    let id = charge(&a, &t).await;
    let x = offer(&a, &t, &id).await;
    let copy = path(&x, "copy");
    let hold=call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"hold","note":"On hold","request_id":"hold-comparison-payment-A","expected_balance_cents":120000}),201).await;
    call(&a, &t, &copy, revision(&x), 409).await;
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"released","note":"Resolved","request_id":"hold-comparison-payment-B","expected_balance_cents":120000,"last_id":hold["id"]}),201).await;
    call(&a, &t, &copy, revision(&x), 200).await;
    let (s, _) =
        authenticated_request(&a, &t, "PUT", "/api/patients/1", json!({"guarantor_id":4})).await;
    assert_eq!(s, 200);
    call(&a, &t, &copy, revision(&x), 409).await;
}
