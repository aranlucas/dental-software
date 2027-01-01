use super::cycles::{edit, hold, line};
use super::implants::state;
use super::ortho::{call, date_at};
use super::receivables::{promise, tree};
use super::*;
const ASSIGN: &str = "/api/cycles/assign";
fn request(rows: &[&Value], id: i64) -> Value {
    let items = rows
        .iter()
        .map(|v| json!({"patient_id":v["patient_id"],"digest":v["digest"]}))
        .collect::<Vec<_>>();
    json!({"items":items,"assignee_id":1,"due_date":date_at(1),"request_id":format!("receivable-task-batch-{id}"),"confirm":true})
}
async fn get(a: &Router, t: &str, id: i64) -> Value {
    tree(a, t, id).await["members"][0].clone()
}
#[tokio::test]
async fn ar_tasks_follow_individual_charts_and_never_copy_financial_notes_to_shared_tasks() {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let read = demo_staff(&a, &t, "read_only").await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    for pid in [1, 4] {
        line(&a, &t, pid, 91371).await;
    }
    let f = tree(&a, &bill, 1).await;
    let body = request(&[&f["members"][0], &f["members"][1]], 1);
    for denied in [&front, &read] {
        call(&a, denied, ASSIGN, body.clone(), 403).await;
    }
    let assignment = call(&a, &bill, ASSIGN, body.clone(), 200).await;
    assert_eq!(assignment, call(&a, &bill, ASSIGN, body, 200).await);
    let shared = state(&a, &front).await;
    assert_eq!(shared[crate::cycles::ASSIGN], json!([]));
    let items = assignment["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for item in items {
        let task = shared["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == item["task_id"])
            .unwrap();
        assert_eq!(task["patient_id"], item["patient_id"]);
        assert_eq!(task["title"], "Review this account with the billing team");
        assert_eq!(task["assignee"]["id"], 1);
        assert!(!task.to_string().contains("Private"));
        assert!(!contains_display_value(task, "91371"));
    }
    let new = get(&a, &t, 1).await;
    assert_eq!(new["assignable"], false);
    assert_eq!(new["task"]["id"], items[0]["task_id"]);
    call(&a, &t, ASSIGN, request(&[&new], 2), 409).await;
    let (code, out) = authenticated_request(
        &a,
        &bill,
        "PUT",
        &format!("/api/tasks/{}", items[0]["task_id"]),
        json!({"revision":1,"status":"done","comment":"Checked in person"}),
    )
    .await;
    assert_eq!(code, 200, "{out}");
    let refreshed = get(&a, &bill, 1).await;
    assert_eq!(refreshed["assignable"], true);
    assert!(!refreshed.to_string().contains("Checked in person"));
    call(&a, &bill, ASSIGN, request(&[&refreshed], 3), 200).await;
    let latest = get(&a, &bill, 1).await;
    assert_eq!(latest["linked_tasks"].as_array().unwrap().len(), 2);
    assert_eq!(latest["task"]["status"], "open");
}
#[tokio::test]
async fn ar_tasks_recheck_unseen_payments_and_reject_holds_duplicates_existing_tasks_and_credits() {
    let (a, t, _) = demo_with_admin().await;
    for id in [1, 4, 7] {
        line(&a, &t, id, 9000).await;
    }
    line(&a, &t, 10, -100).await;
    let initial = state(&a, &t).await["tasks"].clone();
    let a1 = get(&a, &t, 1).await;
    let b = get(&a, &t, 4).await;
    let stale = request(&[&a1, &b], 1);
    line(&a, &t, 4, -100).await;
    call(&a, &t, ASSIGN, stale, 409).await;
    call(&a, &t, ASSIGN, request(&[&a1, &a1], 2), 422).await;
    let mut invalid = request(&[&a1], 3);
    invalid["assignee_id"] = json!(9999);
    call(&a, &t, ASSIGN, invalid, 422).await;
    let mut old = request(&[&a1], 4);
    old["due_date"] = date_at(-1);
    call(&a, &t, ASSIGN, old, 422).await;
    assert_eq!(state(&a, &t).await["tasks"], initial);
    hold(&a, &t, 4, 8900).await;
    promise(&a, &t, 7).await;
    for id in [4, 7, 10] {
        let m = get(&a, &t, id).await;
        assert_eq!(m["assignable"], false);
        call(&a, &t, ASSIGN, request(&[&a1, &m], id), 409).await;
    }
    assert_eq!(
        state(&a, &t).await["tasks"].as_array().unwrap().len(),
        initial.as_array().unwrap().len() + 1
    );
}
#[tokio::test]
async fn ar_tasks_account_for_prior_installment_followups() {
    let (a, t, _) = demo_with_admin().await;
    super::manager::plan(&a, &t, 1, 10000).await;
    let before = get(&a, &t, 1).await;
    let view = call(&a, &t, "/api/financing/list", Value::Null, 200).await;
    let p = &view["plans"][0];
    let task = call(
        &a,
        &t,
        "/api/financing/followup",
        json!({"items":[{"plan_id":p["id"],"patient_id":1,"digest":p["digest"]}],
 "due_date":date_at(2),"assignee_id":1,"request_id":"assignment-existing-plan","confirm":true}),
        200,
    )
    .await;
    let after = get(&a, &t, 1).await;
    assert_eq!(after["task"]["id"], task["task_ids"][0]);
    assert_ne!(before["digest"], after["digest"]);
    assert_eq!(after["assignable"], false);
    call(&a, &t, ASSIGN, request(&[&after], 8), 409).await;
}
