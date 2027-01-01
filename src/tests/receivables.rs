use super::cycles::{edit, line, ready};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const LIST: &str = "/api/cycles/receivables";
pub(super) async fn tree(a: &Router, t: &str, id: i64) -> Value {
    let data = call(a, t, LIST, Value::Null, 200).await;
    data["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["patient_id"] == id)
        .unwrap()
        .clone()
}
pub(super) async fn promise(a: &Router, t: &str, pid: i64) -> Value {
    call(a,t,"/api/cashier/collections",json!({"patient_id":pid,"status":"promised","expected_balance_cents":9000,"promise_cents":3500,
 "request_id":format!("promise-on-this-chart-{pid}"),"note":"Private promise note","due_date":date_at(3),"assignee_id":1}),201).await
}
#[tokio::test]
async fn receivables_distinguish_other_charts_refunds_and_prior_receipts_and_preserve_the_staff_task()
 {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    line(&a, &t, 4, 11000).await;
    line(&a, &t, 4, -2000).await;
    ready(&a, &t, 1).await;
    let event = promise(&a, &t, 4).await;
    line(&a, &t, 1, -3700).await;
    let r = tree(&a, &t, 1).await;
    assert_eq!(r["members"][1]["promise"]["since_cents"], 0);
    assert_eq!(r["members"][1]["last_receipt"]["amount_cents"], 2000);
    assert!(!r.to_string().contains("Private promise note"));
    let payment = line(&a, &t, 4, -4000).await;
    let changed = tree(&a, &t, 1).await;
    assert_eq!(changed["members"][1]["promise"]["status"], "met");
    assert_eq!(changed["members"][1]["task"]["id"], event["task_id"]);
    assert_eq!(changed["members"][1]["task"]["status"], "open");
    assert_ne!(changed["members"][1]["digest"], r["members"][1]["digest"]);
    call(&a,&t,"/api/refunds/create",json!({"patient_id":4,"payment_id":payment["id"],"amount_cents":1000,"reason":"Returned payment","request_id":"receivables-refund-01"}),201).await;
    let reviewed = tree(&a, &t, 1).await;
    let m = &reviewed["members"][1];
    assert_eq!(m["promise"]["status"], "partial");
    assert_eq!(m["promise"]["remaining_cents"], 500);
    assert_eq!(m["last_receipt"]["amount_cents"], 3000);
    assert_eq!(m["aging"], json!([6000, 0, 0, 0]));
    assert_eq!(state(&a, &t).await["collection_events"][0], event);
}
#[tokio::test]
async fn receivables_are_financial_and_skip_clinical_descriptions_and_staff_notes() {
    let (a, t, _) = demo_with_admin().await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    for staff in [&front, &doc] {
        call(&a, staff, LIST, Value::Null, 403).await;
    }
    let bill = demo_staff(&a, &t, "billing").await;
    let read = demo_staff(&a, &t, "read_only").await;
    line(&a, &t, 1, 9000).await;
    promise(&a, &t, 1).await;
    let data = tree(&a, &bill, 1).await;
    assert_eq!(data, tree(&a, &read, 1).await);
    for word in ["Private", "@", "DEMO-EXAM"] {
        assert!(!data.to_string().contains(word));
    }
}
