use super::implants::state;
use super::manager::plan;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::*;
const PREVIEW: &str = "/api/payment-requests/preview";
const CREATE: &str = "/api/payment-requests/create";
const MATCH: &str = "/api/payment-requests/match";
const POST: &str = "/api/payment-requests/post";
const WITHDRAW: &str = "/api/payment-requests/withdraw";

async fn charge(a: &Router, t: &str, n: i64) -> Value {
    call(
        a,
        t,
        "/api/ledger",
        json!({"kind":"charge","amount_cents":n,"patient_id":1,"description":"Private code"}),
        201,
    )
    .await
}
async fn payment(a: &Router, t: &str, n: i64) -> Value {
    call(
        a,
        t,
        "/api/ledger",
        json!({"kind":"payment","amount_cents":n,"patient_id":1,"description":"Private payment"}),
        201,
    )
    .await
}
fn ask(n: i64) -> Value {
    json!({"patient_id":1,"amount_cents":n,"expires_on":date_at(2),"purpose":"balance"})
}
fn pass(r: &Value) -> Value {
    json!({"patient_id":1,"show_balance":false,"form_ids":[],"payment_request_id":r["id"]})
}
async fn prepare(a: &Router, t: &str, q: Value) -> Value {
    let d = call(a, t, PREVIEW, q.clone(), 200).await;
    json!({"selection":q,"digest":d["digest"],"request_id":format!("request-demo-{}",d["digest"].as_str().unwrap()),"confirm":true})
}
async fn make(a: &Router, t: &str, q: Value) -> Value {
    let b = prepare(a, t, q).await;
    let r = call(a, t, CREATE, b.clone(), 200).await;
    assert_eq!(r, call(a, t, CREATE, b, 200).await);
    r
}
fn response(r: &Value, answer: &str) -> Value {
    let mut v = json!({"action":"payment_response","id":r["id"],"revision":1,"confirm":true,"response":answer});
    if answer == "reported" {
        v["reported_on"] = date_at(0)
    }
    v
}
fn review(r: &Value) -> Value {
    json!({"patient_id":1,"id":r["id"],"revision":2,"mode":"post","method":"eft","reference":"EXTERNAL-DEMO-01"})
}
async fn match_payment(a: &Router, t: &str, q: Value) -> Value {
    let checked = call(a, t, MATCH, q.clone(), 200).await;
    json!({"selection":q,"confirm":true,"digest":checked["digest"],"request_id":"confirmed-reported-payment-01"})
}
async fn report(a: &Router, t: &str, r: &Value) -> String {
    let (u, view) = open(a, t, pass(r)).await;
    assert_eq!(view["payment_request"]["status"], "offered");
    let after = act(a, &u, response(r, "reported"), 200).await;
    assert_eq!(after["payment_request"]["status"], "reported");
    u
}
#[tokio::test]
async fn payment_requests_payer_report_needs_scoped_release_and_confirmed_outside_receipt() {
    let (a, t, _) = demo_with_admin().await;
    let main = charge(&a, &t, 5000).await;
    let second = charge(&a, &t, 9000).await;
    let r = make(&a, &t, ask(7000)).await;
    call(&a, &t, PREVIEW, ask(4000), 409).await;
    let (u, unshared) = open(&a, &t, pass(&Value::Null)).await;
    assert!(unshared["payment_request"].is_null());
    act(&a, &u, response(&r, "reported"), 409).await;
    let (u, v) = open(&a, &t, pass(&r)).await;
    assert!(v["billing"].is_null() && v["payment_history"].is_null());
    let public = &v["payment_request"];
    assert_eq!(public["amount_cents"], 7000);
    for word in [
        "Private",
        "allocations",
        "charge_id",
        "digest",
        "latest_entry",
        "Practice Admin",
        "fingerprint",
        "reference",
        "identity",
        "provider",
        "title",
        "balance_cents",
    ] {
        assert!(!public.to_string().contains(word))
    }
    for (k, x, status) in [
        ("id", json!(3), 409),
        ("revision", json!(0), 409),
        ("amount_cents", json!(100), 422),
        ("confirm", json!(false), 422),
        ("card_number", json!("blocked"), 422),
        ("reported_on", date_at(-1), 422),
        ("reported_on", date_at(1), 422),
    ] {
        let mut v = response(&r, "reported");
        v[k] = x;
        act(&a, &u, v, status).await;
    }
    act(&a, &u, response(&r, "reported"), 200).await;
    act(&a, &u, response(&r, "reported"), 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 2);
    assert_eq!(s["family_receipts"], json!([]));
    assert_eq!(
        s["payment_requests"][0]["events"][0]["recorded_by"]["role"],
        "patient_portal"
    );
    let staff = demo_staff(&a, &t, "billing").await;
    let q = match_payment(&a, &staff, review(&r)).await;
    let mut stale = q.clone();
    stale["selection"]["reference"] = json!("CHANGED");
    call(&a, &staff, POST, stale, 409).await;
    let settlement = call(&a, &staff, POST, q.clone(), 200).await;
    assert_eq!(settlement, call(&a, &staff, POST, q, 200).await);
    let now = state(&a, &t).await;
    assert_eq!(now["ledger"].as_array().unwrap().len(), 3);
    assert_eq!(
        now["family_receipts"][0]["id"],
        settlement["family_receipt_id"]
    );
    assert_eq!(now["allocations"][0]["charge_id"], main["id"]);
    assert_eq!(now["allocations"][0]["amount_cents"], 5000);
    assert_eq!(now["allocations"][1]["charge_id"], second["id"]);
    assert_eq!(now["allocations"][1]["amount_cents"], 2000);
    let latest = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert_eq!(latest["payment_request"]["status"], "recorded");
    assert!(!latest.to_string().contains("EXTERNAL"));
}
#[tokio::test]
async fn payment_requests_match_existing_payment_without_a_second_credit() {
    let (a, t, _) = demo_with_admin().await;
    charge(&a, &t, 25000).await;
    let r = make(&a, &t, ask(12000)).await;
    report(&a, &t, &r).await;
    let old = match_payment(&a, &t, review(&r)).await;
    let wrong = payment(&a, &t, 5000).await;
    let paid = payment(&a, &t, 12000).await;
    call(&a, &t, POST, old, 409).await;
    let mut m =
        json!({"id":r["id"],"revision":2,"patient_id":1,"mode":"link","payment_id":wrong["id"]});
    call(&a, &t, MATCH, m.clone(), 409).await;
    m["payment_id"] = paid["id"].clone();
    let reviewed = match_payment(&a, &t, m).await;
    let x = call(&a, &t, POST, reviewed, 200).await;
    assert_eq!(x["summary"]["posted_cents"], 0);
    assert_eq!(x["summary"]["unallocated_cents"], 12000);
    assert_eq!(x["payment_id"], paid["id"]);
    assert!(x["family_receipt_id"].is_null());
    let after = state(&a, &t).await;
    assert_eq!(after["ledger"].as_array().unwrap().len(), 3);
    assert_eq!(after["allocations"], json!([]));
}
#[tokio::test]
async fn payment_requests_one_unallocated_deposit_per_future_visit() {
    let (a, t, _) = demo_with_admin().await;
    let day = date_at(6);
    let day = day.as_str().unwrap();
    let visit=call(&a,&t,"/api/appointments",json!({"patient_id":1,"start":format!("{day}T09:00"),"end":format!("{day}T09:30"),"reason":"Private exam","provider":"Dr. Morgan","operatory":"Room 1"}),201).await;
    let mut q = json!({"patient_id":1,"purpose":"deposit","appointment_id":visit["id"],"amount_cents":8000,"expires_on":date_at(7)});
    call(&a, &t, PREVIEW, q.clone(), 409).await;
    q["expires_on"] = date_at(4);
    let r = make(&a, &t, q.clone()).await;
    report(&a, &t, &r).await;
    let x = call(&a, &t, POST, match_payment(&a, &t, review(&r)).await, 200).await;
    assert_eq!(x["appointment_id"], visit["id"]);
    assert_eq!(x["summary"]["unallocated_cents"], 8000);
    call(&a, &t, PREVIEW, q, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after["ledger"][0]["amount_cents"], -8000);
    assert_eq!(after["allocations"], json!([]));
    assert_eq!(after["appointments"][4], visit);
}
#[tokio::test]
async fn payment_requests_eligibility_checks_hold_household_plan_expiry_and_changed_ledger() {
    let (a, t, _) = demo_with_admin().await;
    plan(&a, &t, 1, 35000).await;
    call(&a, &t, PREVIEW, ask(100), 409).await;
    charge(&a, &t, 10000).await;
    for n in [0, -1, 100000001] {
        call(&a, &t, PREVIEW, ask(n), 422).await;
    }
    for days in [-1, 31] {
        let mut x = ask(200);
        x["expires_on"] = date_at(days);
        call(&a, &t, PREVIEW, x, 409).await;
    }
    let old = prepare(&a, &t, ask(5000)).await;
    charge(&a, &t, 5000).await;
    call(&a, &t, CREATE, old, 409).await;
    let r = make(&a, &t, ask(10000)).await;
    let (u, _) = open(&a, &t, pass(&r)).await;
    charge(&a, &t, 2000).await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["payment_request"].is_null());
    act(&a, &u, response(&r, "reported"), 409).await;
    let withdraw =
        json!({"patient_id":1,"id":r["id"],"revision":1,"reason":"replaced","confirm":true});
    call(&a, &t, WITHDRAW, withdraw.clone(), 200).await;
    call(&a, &t, WITHDRAW, withdraw, 409).await;
    let r = make(&a, &t, ask(10500)).await;
    assert_eq!(
        authenticated_request(&a, &t, "PUT", "/api/patients/1", json!({"guarantor_id":4}))
            .await
            .0,
        200
    );
    call(&a, &t, ISSUE, pass(&r), 409).await;
}
#[tokio::test]
async fn payment_requests_roles_assistance_decline_and_rollback_on_failed_matching() {
    let (a, t, db) = demo_with_admin().await;
    charge(&a, &t, 90000).await;
    let first = make(&a, &t, ask(1000)).await;
    let (u, _) = open(&a, &t, pass(&first)).await;
    act(&a, &u, response(&first, "declined"), 200).await;
    let second = make(&a, &t, ask(2000)).await;
    let (u, _) = open(&a, &t, pass(&second)).await;
    act(&a, &u, response(&second, "help"), 200).await;
    call(&a, &t, MATCH, review(&second), 409).await;
    call(
        &a,
        &t,
        WITHDRAW,
        json!({"id":second["id"],"patient_id":1,"reason":"resolved","revision":2,"confirm":true}),
        200,
    )
    .await;
    let r = make(&a, &t, ask(4000)).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, ISSUE, pass(&r), 403).await;
        call(&a, &staff, PREVIEW, ask(2000), 403).await;
        if role != "read_only" {
            assert_eq!(state(&a, &staff).await["payment_requests"], json!([]))
        }
    }
    report(&a, &t, &r).await;
    let q = match_payment(&a, &t, review(&r)).await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["payments"])).await;
    call(&a, &limited, ISSUE, pass(&r), 403).await;
    call(&a, &limited, POST, q.clone(), 403).await;
    db.lock().unwrap().execute_batch("CREATE TRIGGER refuse_match BEFORE INSERT ON records WHEN NEW.kind='payment_matches' BEGIN SELECT RAISE(ABORT,'could not save');END;").unwrap();
    call(&a, &t, POST, q, 500).await;
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    for k in ["payment_matches", "allocations", "family_receipts"] {
        assert_eq!(s[k], json!([]))
    }
    assert_eq!(s["payment_requests"][2]["status"], "reported");
}
#[tokio::test]
async fn payment_requests_refuse_changed_holds_refunds_duplicates_and_untrusted_references() {
    let (a, t, _) = demo_with_admin().await;
    charge(&a, &t, 12000).await;
    let r = make(&a, &t, ask(5000)).await;
    let portal = report(&a, &t, &r).await;
    for key in ["123456", "A1234567890123", "PAY/DETAILS", "BAD"] {
        let mut v = review(&r);
        v["reference"] = json!(key);
        call(&a, &t, MATCH, v, 422).await;
    }
    let existing = payment(&a, &t, 5000).await;
    let selection =
        json!({"id":r["id"],"revision":2,"patient_id":1,"mode":"link","payment_id":existing["id"]});
    let matched = match_payment(&a, &t, selection.clone()).await;
    call(&a,&t,"/api/refunds/create",json!({"patient_id":1,"payment_id":existing["id"],"amount_cents":100,"reason":"Fictional return","request_id":"request-payment-return-01"}),201).await;
    call(&a, &t, POST, matched, 409).await;
    call(&a, &t, MATCH, selection, 409).await;
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":1,"status":"hold","note":"Private hold","expected_balance_cents":7100,"request_id":"hold-payment-match-0001"}),201).await;
    let v = act(&a, &portal, json!({"action":"refresh"}), 200).await;
    assert!(v["payment_request"].is_null());
    call(&a, &t, MATCH, review(&r), 409).await;
}
