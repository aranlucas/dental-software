use super::cycles::{edit, hold, line, ready};
use super::implants::state;
use super::income::{allocate, post, reverse};
use super::ortho::call;
use super::*;
const WORK: &str = "/api/cycles/fees/work";
const TERMS: &str = "/api/cycles/fees/terms";
const RULE: &str = "/api/cycles/fees/rule";
const PREVIEW: &str = "/api/cycles/fees/preview";
const POST: &str = "/api/cycles/fees/post";
const OFFSET: &str = "/api/cycles/fees/offset";
fn config() -> Value {
    json!({"billing_type":"Standard","enabled":true,"note":"Test monthly rules","confirm":true,"request_id":"fee-rule-version-001",
    "previous_id":null,"policy":{"method":"annual","amount_cents":0,"annual_bps":1200,"age_days":30,"balance_min_cents":500,"skip_below_cents":0,"minimum_cents":0,"maximum_cents":0,"delivery_days":0}})
}
async fn row(a: &Router, t: &str, p: i64) -> Value {
    call(a, t, WORK, Value::Null, 200).await["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["patient_id"] == p)
        .unwrap()
        .clone()
}
fn consent(r: &Value, enabled: bool) -> Value {
    json!({"patient_id":r["patient_id"],"digest":r["digest"],"enabled":enabled,"reference":"Fictional agreement","confirm":true,"request_id":format!("fee-terms-review-{}-{}-{enabled}",r["patient_id"],r["agreement_id"])})
}
async fn enable(a: &Router, t: &str, p: i64) -> Value {
    let r = row(a, t, p).await;
    let q = consent(&r, true);
    let agreement = call(a, t, TERMS, q.clone(), 200).await;
    assert_eq!(agreement, call(a, t, TERMS, q, 200).await);
    row(a, t, p).await
}
fn input(rows: &[Value]) -> Value {
    json!({"items":rows.iter().map(|v|json!({"patient_id":v["patient_id"],"digest":v["digest"]})).collect::<Vec<_>>()})
}
async fn review(a: &Router, t: &str, rows: &[Value]) -> Value {
    let q = input(rows);
    let preview = call(a, t, PREVIEW, q.clone(), 200).await;
    json!({"request":q,"digest":preview["digest"],"expected_cents":preview["total_cents"],"request_id":"billing-fee-post-0001","confirm":true})
}
fn offset(fee: &Value) -> Value {
    json!({"charge_id":fee["id"],"ledger_id":fee["ledger_id"],"amount_cents":fee["amount_cents"],"confirm":true,"reason":"Reviewed correction","request_id":"offset-late-charge-001"})
}
async fn account(a: &Router, t: &str, p: i64) -> Value {
    post(a, t, p, 10000, "Dr. Example", -45).await;
    ready(a, t, p).await;
    enable(a, t, p).await
}
#[tokio::test]
async fn late_fees_apply_once_on_reviewed_household_age_after_credits_and_offset_without_deleting()
{
    let (a, t, _) = demo_with_admin().await;
    let policy = call(&a, &t, RULE, config(), 200).await;
    assert_eq!(call(&a, &t, RULE, config(), 200).await, policy);
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    post(&a, &t, 1, 10000, "Dr. Example", -31).await;
    post(&a, &t, 4, 30000, "Dr. Example", -30).await;
    post(&a, &t, 4, 22000, "Dr. Example", -35).await;
    line(&a, &t, 4, -3000).await;
    ready(&a, &t, 1).await;
    let before = row(&a, &t, 1).await;
    assert_eq!(before["status"], "setup");
    call(&a, &t, PREVIEW, input(&[before]), 409).await;
    let r = enable(&a, &t, 1).await;
    assert_eq!(r["status"], "ready");
    assert_eq!(r["base_cents"], 29000);
    assert_eq!(r["amount_cents"], 290);
    assert!(!r.to_string().contains("Private office"));
    let q = review(&a, &t, std::slice::from_ref(&r)).await;
    let saved = call(&a, &t, POST, q.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, POST, q, 200).await);
    call(&a, &t, PREVIEW, input(&[r]), 409).await;
    assert_eq!(row(&a, &t, 1).await["status"], "posted");
    let s = state(&a, &t).await;
    let fee = &s["overdue_charges"][0];
    let debit = &s["ledger"][4];
    assert_eq!(fee["ledger_id"], debit["id"]);
    assert_eq!(debit["patient_id"], 1);
    assert_eq!(debit["amount_cents"], 290);
    assert_eq!(debit["kind"], "adjustment");
    let payment = line(&a, &t, 1, -100).await;
    let used = allocate(&a, &t, &payment, debit, 100).await;
    call(&a, &t, OFFSET, offset(fee), 409).await;
    reverse(&a, &t, &used).await;
    let correction = call(&a, &t, OFFSET, offset(fee), 200).await;
    assert_eq!(call(&a, &t, OFFSET, offset(fee), 200).await, correction);
    call(
        &a,
        &t,
        &format!("/api/allocations/{}/reverse", correction["allocation_id"]),
        json!({"reason":"Try again"}),
        409,
    )
    .await;
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"][4], *debit);
    assert_eq!(s["ledger"][6]["amount_cents"], -290);
    assert_eq!(row(&a, &t, 1).await["status"], "ready");
    let mut duplicate = offset(fee);
    duplicate["request_id"] = json!("offset-late-charge-002");
    call(&a, &t, OFFSET, duplicate, 409).await;
    call(&a,&t,"/api/ledger",json!({"patient_id":1,"overdue_batch_id":saved["id"],"amount_cents":999,"description":"Forged","kind":"adjustment"}),422).await;
}
#[tokio::test]
async fn late_fees_batch_refuses_stale_inputs_and_rolls_back_after_the_second_ledger_write() {
    let (a, t, db) = demo_with_admin().await;
    call(&a, &t, RULE, config(), 200).await;
    let one = account(&a, &t, 1).await;
    let two = account(&a, &t, 4).await;
    let q = review(&a, &t, &[one.clone(), two]).await;
    line(&a, &t, 4, -500).await;
    call(&a, &t, POST, q, 409).await;
    let q = review(&a, &t, &[one, row(&a, &t, 4).await]).await;
    let before = state(&a, &t).await;
    db.lock().unwrap().execute_batch("CREATE TRIGGER fail_second BEFORE INSERT ON records WHEN NEW.kind='overdue_charges' AND EXISTS (SELECT 1 FROM records WHERE kind='overdue_charges') BEGIN SELECT RAISE(ABORT,'test rollback'); END;").unwrap();
    call(&a, &t, POST, q, 500).await;
    let after = state(&a, &t).await;
    for kind in ["ledger", "overdue_charges", "overdue_fee_batches"] {
        assert_eq!(after[kind], before[kind]);
    }
}
#[tokio::test]
async fn late_fees_require_current_authorization_and_omit_claims_plans_and_statement_holds() {
    let (a, t, _) = demo_with_admin().await;
    let original = call(&a, &t, RULE, config(), 200).await;
    let one = account(&a, &t, 1).await;
    let old = review(&a, &t, &[one]).await;
    let mut changed = config();
    changed["policy"]["annual_bps"] = json!(0);
    changed["policy"]["amount_cents"] = json!(350);
    changed["policy"]["method"] = json!("flat");
    changed["request_id"] = json!("fee-rule-version-002");
    changed["billing_type"] = json!("standard");
    call(&a, &t, RULE, changed.clone(), 409).await;
    changed["previous_id"] = original["id"].clone();
    call(&a, &t, RULE, changed, 200).await;
    call(&a, &t, POST, old, 409).await;
    assert_eq!(row(&a, &t, 1).await["status"], "setup");
    let r = enable(&a, &t, 1).await;
    assert_eq!(r["amount_cents"], 350);
    call(&a, &t, TERMS, consent(&r, false), 200).await;
    assert_eq!(row(&a, &t, 1).await["enabled"], false);
    enable(&a, &t, 1).await;
    hold(&a, &t, 1, 10000).await;
    assert_eq!(row(&a, &t, 1).await["status"], "hold");
    account(&a, &t, 4).await;
    super::manager::plan(&a, &t, 4, 6500).await;
    assert_eq!(row(&a, &t, 4).await["status"], "hold");
    account(&a, &t, 7).await;
    let plan = super::exchange::plan(&a, &t).await;
    super::exchange::create(&a, &t, &plan, 7, "self").await;
    assert_eq!(row(&a, &t, 7).await["status"], "hold");
}
#[tokio::test]
async fn late_fees_use_a_delivered_family_copy_and_refuse_unauthorized_staff() {
    use super::family_statements as family;
    let (a, t, _) = demo_with_admin().await;
    let mut rule = config();
    rule["policy"]["delivery_days"] = json!(35);
    let restricted = super::permissions::setup(&a, &t, "billing", json!(["adjust"])).await;
    call(&a, &restricted, RULE, rule.clone(), 403).await;
    call(&a, &t, RULE, rule, 200).await;
    let r = account(&a, &t, 1).await;
    assert_eq!(r["status"], "hold");
    let copies = family::issue(&a, &t, &family::form()).await;
    assert_eq!(row(&a, &t, 1).await["status"], "hold");
    call(
        &a,
        &t,
        family::RECORD,
        family::action(&family::items(&copies), "delivered"),
        200,
    )
    .await;
    let r = row(&a, &t, 1).await;
    assert_eq!(r["status"], "ready");
    let req = review(&a, &restricted, &[r]).await;
    call(&a, &restricted, POST, req.clone(), 403).await;
    assert_eq!(state(&a, &t).await["overdue_fee_batches"], json!([]));
    for role in ["read_only", "receptionist", "clinician"] {
        let u = demo_staff(&a, &t, role).await;
        call(
            &a,
            &u,
            WORK,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        for path in [RULE, TERMS, POST, PREVIEW, OFFSET] {
            call(&a, &u, path, json!({}), 403).await;
        }
    }
    call(&a, &t, POST, req, 200).await;
}
