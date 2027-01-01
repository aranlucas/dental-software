use super::activation::{INTEREST, details, review, start};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const INDEX: &str = "/api/financing/list";
const ASSIGN: &str = "/api/financing/followup";
pub(super) async fn plan(a: &Router, t: &str, pid: i64, n: i64) -> Value {
    let debit=call(a,t,"/api/ledger",json!({"patient_id":pid,"amount_cents":n,"kind":"charge","description":"Private chart details"}),201).await;
    call(a,t,"/api/payment-plans/create",json!({"patient_id":pid,"title":"Reviewed plan","charge_ids":[debit["id"]],"frequency":"monthly","first_due_date":date_at(0),"installment_count":2}),201).await
}
fn batch(s: &Value) -> Value {
    let items = s["plans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| json!({"plan_id":x["id"],"patient_id":x["patient_id"],"digest":x["digest"]}))
        .collect::<Vec<_>>();
    json!({"items":items,"confirm":true,"due_date":date_at(1),"assignee_id":1,"request_id":"plan-task-run-0001"})
}
fn linked_tasks(s: &Value) -> usize {
    s["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| !t["patient_id"].is_null())
        .count()
}
#[tokio::test]
async fn plan_manager_matches_detail_principal_outside_interest_and_payment_reversal() {
    let (a, t, _) = demo_with_admin().await;
    let p = start(&a, &t).await;
    let d = details(&a, &t, &p).await;
    let first = call(&a, &t, INDEX, Value::Null, 200).await;
    assert_eq!(first["plans"][0]["interest_review_cents"], 1000);
    call(&a, &t, INTEREST, review(&d, "post"), 200).await;
    let credit=call(&a,&t,"/api/ledger",json!({"patient_id":1,"amount_cents":-22000,"kind":"payment","description":"Fictional cash"}),201).await;
    let receipt=call(&a,&t,&format!("/api/payment-plans/{}/payments",p["id"]),json!({"payment_id":credit["id"],"amount_cents":22000,"request_id":"plan-manager-example-001"}),201).await;
    let _other = plan(&a, &t, 4, 25000).await;
    let now = call(&a, &t, INDEX, Value::Null, 200).await;
    let r = &now["plans"][0];
    let detail = details(&a, &t, &p).await;
    assert_eq!(r["last_payment"]["amount_cents"], 22000);
    assert_eq!(r["due_cents"], 6885);
    assert_eq!(r["remaining_cents"], 99000);
    for k in [
        "overdue_cents",
        "due_cents",
        "paid_cents",
        "remaining_cents",
    ] {
        assert_eq!(detail[k], r[k]);
    }
    assert!(now["plans"][1]["last_payment"].is_null());
    assert!(!now.to_string().contains("Fictional cash"));
    assert!(!now.to_string().contains("Private chart details"));
    call(
        &a,
        &t,
        &format!("/api/allocations/{}/reverse", receipt["allocation_ids"][0]),
        json!({"reason":"Example reversal"}),
        200,
    )
    .await;
    let changed = call(&a, &t, INDEX, Value::Null, 200).await;
    assert_eq!(changed["plans"][0]["last_payment"]["amount_cents"], 21000);
    assert_eq!(changed["plans"][0]["due_cents"], 7885);
    call(&a, &t, ASSIGN, batch(&now), 409).await;
    assert_eq!(linked_tasks(&state(&a, &t).await), 0);
}
#[tokio::test]
async fn plan_manager_assigns_one_private_review_per_patient_and_rejects_stale_batches() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t, 1, 19000).await;
    plan(&a, &t, 1, 49000).await;
    plan(&a, &t, 4, 39000).await;
    let list = call(&a, &t, INDEX, Value::Null, 200).await;
    let q = batch(&list);
    let saved = call(&a, &t, ASSIGN, q.clone(), 200).await;
    assert_eq!(saved["plan_count"], 3);
    assert_eq!(saved["task_ids"].as_array().unwrap().len(), 2);
    assert_eq!(call(&a, &t, ASSIGN, q, 200).await, saved);
    let fresh = call(&a, &t, INDEX, Value::Null, 200).await;
    assert_eq!(
        fresh["plans"][0]["open_task"],
        fresh["plans"][1]["open_task"]
    );
    let mut repeat = batch(&fresh);
    repeat["request_id"] = json!("second-batch-review-123");
    call(&a, &t, ASSIGN, repeat, 409).await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let s = state(&a, &desk).await;
    assert_eq!(linked_tasks(&s), 2);
    for word in [
        "Reviewed plan",
        "payment",
        "19000",
        "49000",
        "Private chart",
    ] {
        assert!(!contains_display_value(&s["tasks"], word))
    }
    assert_eq!(s["plan_followups"], json!([]));
    assert_eq!(s["plan_task_runs"], json!([]));
    call(
        &a,
        &t,
        &format!("/api/payment-plans/{}/close", p["id"]),
        json!({"reason":"Close pending","revision":1}),
        200,
    )
    .await;
    assert_eq!(
        call(&a, &t, INDEX, Value::Null, 200).await["plans"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
#[tokio::test]
async fn plan_manager_enforces_current_guarantor_assignment_and_holds() {
    let (a, t, _) = demo_with_admin().await;
    plan(&a, &t, 1, 15000).await;
    let s = call(&a, &t, INDEX, Value::Null, 200).await;
    assert_eq!(
        authenticated_request(&a, &t, "PUT", "/api/patients/1", json!({"guarantor_id":4}))
            .await
            .0,
        200
    );
    call(&a,&t,"/api/cashier/collections",json!({"patient_id":4,"status":"hold","note":"Hold","expected_balance_cents":0,"request_id":"hold-plan-manager-01"}),201).await;
    let now = call(&a, &t, INDEX, Value::Null, 200).await;
    assert_eq!(now["plans"][0]["signer"], "Jamie Chen");
    assert_eq!(now["plans"][0]["hold"], true);
    assert_eq!(now["plans"][0]["household_changed"], true);
    call(&a, &t, ASSIGN, batch(&s), 409).await;
    for role in ["read_only", "clinician", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(
            &a,
            &u,
            INDEX,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &u, ASSIGN, batch(&now), 403).await;
    }
    let limited = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    call(&a, &limited, ASSIGN, batch(&now), 403).await;
    let mut wrong = batch(&now);
    wrong["assignee_id"] = json!(2);
    call(&a, &t, ASSIGN, wrong, 422).await;
    let fresh = state(&a, &t).await;
    assert_eq!(linked_tasks(&fresh), 0);
}
