use super::cycles::{edit, line};
use super::implants::state;
use super::income::{allocate, post, report, transfer};
use super::ortho::call;
use super::*;
pub(super) const WORK: &str = "/api/income/credits";
const PREVIEW: &str = "/api/income/preview";
const ALLOCATE: &str = "/api/income/allocate";

pub(super) async fn rows(a: &Router, t: &str) -> Vec<Value> {
    call(a, t, WORK, Value::Null, 200).await["rows"]
        .as_array()
        .unwrap()
        .clone()
}
fn key(r: &Value) -> Value {
    json!({"patient_id":r["patient_id"],"digest":r["digest"]})
}
fn oldest(data: &[Value]) -> Value {
    json!({"charts":data.iter().map(key).collect::<Vec<_>>(),"mode":"oldest"})
}
fn manual(r: &Value, id: &Value, charge: &Value, n: i64) -> Value {
    json!({"charts":[key(r)],"mode":"manual","credit_id":id,"splits":[{"charge_id":charge,"amount_cents":n}]})
}
fn request(v: &Value, p: &Value) -> Value {
    json!({"request":v,"digest":p["digest"],"expected_cents":p["amount_cents"],"request_id":"credit-review-batch-001","confirm":true})
}

#[tokio::test]
async fn credits_allocate_oldest_or_match_provider_and_preserve_the_original_ledger() {
    let (a, t, _) = demo_with_admin().await;
    let old = post(&a, &t, 1, 5000, "Dr Park", -3).await;
    let later = post(&a, &t, 1, 2500, "Dr Young", -1).await;
    post(&a, &t, 1, -3000, "Dr Young", 0).await;
    line(&a, &t, 4, 10000).await;
    line(&a, &t, 4, -5000).await;
    let r = rows(&a, &t).await;
    let before = state(&a, &t).await;
    let mut v = oldest(&r);
    let first = call(&a, &t, PREVIEW, v.clone(), 200).await;
    assert_eq!(first["charts"][0]["splits"][0]["charge_id"], old["id"]);
    assert_eq!(first["count"], 2);
    v["mode"] = json!("provider");
    let preferred = call(&a, &t, PREVIEW, v.clone(), 200).await;
    assert_eq!(
        preferred["charts"][0]["splits"][0]["charge_id"],
        later["id"]
    );
    assert_eq!(preferred["charts"][0]["splits"][0]["amount_cents"], 2500);
    assert_eq!(preferred["charts"][0]["splits"][1]["amount_cents"], 500);
    assert_eq!(preferred["count"], 3);
    assert_eq!(preferred["amount_cents"], 8000);
    call(&a, &t, ALLOCATE, request(&v, &first), 409).await;
    assert_eq!(state(&a, &t).await, before);
    let req = request(&v, &preferred);
    let run = call(&a, &t, ALLOCATE, req.clone(), 200).await;
    assert_eq!(run, call(&a, &t, ALLOCATE, req, 200).await);
    assert!(rows(&a, &t).await.is_empty());
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"], before["ledger"]);
    assert_eq!(s["allocations"].as_array().unwrap().len(), 3);
    let income = report(&a, &t, "allocation").await;
    assert_eq!(income["cash"]["difference_cents"], 0);
    assert_eq!(income["net_cents"], 8000);
}
#[tokio::test]
async fn credits_recheck_each_account_and_rollback_the_batch_if_any_write_fails() {
    let (a, t, db) = demo_with_admin().await;
    for id in [1, 4] {
        line(&a, &t, id, 4500).await;
        line(&a, &t, id, -5000).await;
    }
    let v = oldest(&rows(&a, &t).await);
    let first = call(&a, &t, PREVIEW, v.clone(), 200).await;
    line(&a, &t, 4, 200).await;
    call(&a, &t, ALLOCATE, request(&v, &first), 409).await;
    let v = oldest(&rows(&a, &t).await);
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    db.lock().unwrap().execute_batch("CREATE TRIGGER fail_credit BEFORE INSERT ON records WHEN NEW.kind='credit_allocation_runs' BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    call(&a, &t, ALLOCATE, request(&v, &p), 500).await;
    let s = state(&a, &t).await;
    assert_eq!(s["allocations"], json!([]));
    assert_eq!(s["credit_allocation_runs"], json!([]));
}
#[tokio::test]
async fn credits_do_not_cross_charts_or_account_for_the_same_credit_twice_and_keep_permission_checks()
 {
    let (a, t, _) = demo_with_admin().await;
    let restricted = super::permissions::setup(&a, &t, "billing", json!(["payments"])).await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    let payment = line(&a, &t, 1, -7000).await;
    let shared = transfer(&a, &t, 1, 4, &payment["id"], 5000).await;
    let target = line(&a, &t, 4, 6500).await;
    let r = rows(&a, &t).await;
    assert_eq!(r[1]["credits"][0]["receipt_id"], payment["id"]);
    assert!(!json!(r).to_string().contains("Private office comment"));
    let wrong = manual(&r[0], &payment["id"], &target["id"], 100);
    call(&a, &t, PREVIEW, wrong, 409).await;
    let too_much = manual(&r[1], &shared["credit_id"], &target["id"], 5001);
    call(&a, &t, PREVIEW, too_much, 422).await;
    let v = manual(&r[1], &shared["credit_id"], &target["id"], 1200);
    let mut duplicate = v.clone();
    duplicate["splits"]
        .as_array_mut()
        .unwrap()
        .push(v["splits"][0].clone());
    call(&a, &t, PREVIEW, duplicate, 422).await;
    let info = call(&a, &restricted, PREVIEW, v.clone(), 200).await;
    let req = request(&v, &info);
    call(&a, &restricted, ALLOCATE, req.clone(), 403).await;
    for role in ["read_only", "clinician", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(
            &a,
            &u,
            WORK,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &u, PREVIEW, v.clone(), 403).await;
        call(&a, &u, ALLOCATE, req.clone(), 403).await;
    }
    assert_eq!(
        state(&a, &t).await["allocations"].as_array().unwrap().len(),
        1
    );
    call(&a, &t, ALLOCATE, req, 200).await;
    let income = report(&a, &t, "allocation").await;
    assert_eq!(income["items"][0]["transferred"], true);
    assert_eq!(income["cash"]["closing_cents"], 5800);
}
#[tokio::test]
async fn credits_hold_patient_plan_charges_and_pending_claims_out_of_bulk_suggestions() {
    let (a, t, _) = demo_with_admin().await;
    let active = super::manager::plan(&a, &t, 1, 6500).await;
    let plan = super::exchange::plan(&a, &t).await;
    let cl = super::exchange::create(&a, &t, &plan, 1, "self").await;
    let payment = line(&a, &t, 1, -12000).await;
    let r = rows(&a, &t).await;
    assert_eq!(r[0]["charges"][0]["plan"], true);
    assert_eq!(r[0]["charges"][1]["pending"], true);
    call(&a, &t, PREVIEW, oldest(&r), 409).await;
    let v = manual(
        &r[0],
        &payment["id"],
        &active["charge_snapshots"][0]["id"],
        50,
    );
    call(&a, &t, PREVIEW, v, 409).await;
    super::evidence::submit(&a, &t, &cl, 200).await;
    let receipt = call(
        &a,
        &t,
        &format!("/api/claims/{}/receive", cl["id"]),
        json!({"amount_cents":3000}),
        200,
    )
    .await;
    call(&a,&t,&format!("/api/claims/{}/outcomes",cl["id"]),json!({"expected":receipt,"revision":0,"lines":[{"procedure_id":3,"payment_cents":3000,"writeoff_cents":0,"deductible_cents":0}],"note":"Test payment"}),200).await;
    let s = state(&a, &t).await;
    let ledger = s["ledger"].as_array().unwrap();
    call(&a,&t,"/api/allocations/create",json!({"patient_id":1,"credit_id":ledger[3]["id"],"charge_id":ledger[0]["id"],"amount_cents":1000}),409).await;
    allocate(&a, &t, &ledger[3], &ledger[1], 1000).await;
    let r = rows(&a, &t).await;
    call(&a, &t, PREVIEW, oldest(&r), 409).await;
    let payer = &r[0]["credits"][1];
    let allowed = &r[0]["charges"][1]["charge_id"];
    assert_eq!(payer["limits"][allowed.to_string()], 2000);
    let other = manual(&r[0], &payer["credit_id"], &ledger[0]["id"], 2000);
    call(&a, &t, PREVIEW, other, 409).await;
    let input = manual(&r[0], &payer["credit_id"], allowed, 2000);
    let preview = call(&a, &t, PREVIEW, input.clone(), 200).await;
    call(&a, &t, ALLOCATE, request(&input, &preview), 200).await;
    let v = oldest(&rows(&a, &t).await);
    let p = call(&a, &t, PREVIEW, v, 200).await;
    assert_eq!(p["amount_cents"], 5500);
}
