use super::cycles::{SAVE, edit, hold, line, prefs, ready, row};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const PREVIEW: &str = "/api/cycles/preview";
pub(super) const PREPARE: &str = "/api/cycles/prepare";
pub(super) const RECORD: &str = "/api/cycles/record";
pub(super) const CHECK: &str = "/api/cycles/check";
pub(super) fn form() -> Value {
    json!({"patient_ids":[1],"period":"activity"})
}
pub(super) fn prepare(form: &Value, review: &Value) -> Value {
    json!({"form":form,"digest":review["digest"],"reference":"First run","request_id":"family-statements-reviewed-create-1","confirm":true})
}
pub(super) fn items(list: &Value) -> Value {
    let entries = list
        .as_array()
        .unwrap()
        .iter()
        .map(|x| json!({"copy_id":x["id"],"last_id":null}))
        .collect::<Vec<_>>();
    json!({"items":entries})
}
pub(super) fn action(v: &Value, status: &str) -> Value {
    json!({"items":v["items"],"status":status,"note":"Office tracking note","confirm":true,"request_id":format!("family-statement-review-{status}")})
}
pub(super) async fn issue(a: &Router, t: &str, f: &Value) -> Value {
    let review = call(a, t, PREVIEW, f.clone(), 200).await;
    let input = prepare(f, &review);
    let created = call(a, t, PREPARE, input.clone(), 200).await;
    assert_eq!(created, call(a, t, PREPARE, input, 200).await);
    state(a, t).await["family_statements"].clone()
}
#[tokio::test]
async fn family_statements_reconcile_members_preserve_credits_and_avoid_personal_details() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    edit(&a, &t, 7, json!({"guarantor_id":1})).await;
    line(&a, &t, 1, 12000).await;
    line(&a, &t, 1, -3000).await;
    line(&a, &t, 4, 1900).await;
    line(&a, &t, 7, -18000).await;
    let before = state(&a, &t).await;
    ready(&a, &t, 1).await;
    let f = form();
    let review = call(&a, &t, PREVIEW, f.clone(), 200).await;
    assert_eq!(review["total_cents"], 10900);
    let snap = &review["copies"][0]["snapshot"];
    assert_eq!(snap["aging"], json!([10900, 0, 0, 0]));
    assert_eq!(snap["due_date"], date_at(30));
    assert_eq!(snap["people"].as_array().unwrap().len(), 2);
    assert_eq!(snap["people"][0]["balance_cents"], 9000);
    assert!(snap["address"].is_null());
    for s in [
        "Private office comment",
        "Sam Taylor",
        "18000",
        "patient_id",
        "phone_number",
        "dob",
    ] {
        assert!(!contains_display_value(snap, s), "{s}");
    }
    let copies = issue(&a, &t, &f).await;
    assert_eq!(copies[0]["snapshot"], *snap);
    assert_eq!(copies[0]["member_ids"], json!([1, 4]));
    assert_eq!(row(&a, &t, 1).await["status"], "later");
    call(&a, &t, PREVIEW, f, 409).await;
    call(
        &a,
        &t,
        "/api/statements/create",
        json!({"patient_id":4}),
        409,
    )
    .await;
    let check = items(&copies);
    let display = call(&a, &t, CHECK, check.clone(), 200).await;
    assert_eq!(display["copies"][0]["snapshot"], *snap);
    assert_eq!(state(&a, &t).await["ledger"], before["ledger"]);
    let mark = action(&check, "printed");
    let event = call(&a, &t, RECORD, mark.clone(), 200).await;
    assert_eq!(event, call(&a, &t, RECORD, mark, 200).await);
    call(&a, &t, CHECK, check.clone(), 409).await;
    let mut current = check.clone();
    current["items"][0]["last_id"] =
        state(&a, &t).await["family_statement_events"][0]["id"].clone();
    call(&a, &t, RECORD, action(&current, "delivered"), 200).await;
    current["items"][0]["last_id"] =
        state(&a, &t).await["family_statement_events"][1]["id"].clone();
    call(&a, &t, CHECK, current.clone(), 409).await;
    call(&a, &t, RECORD, action(&current, "withdrawn"), 409).await;
    assert_eq!(state(&a, &t).await["family_statements"], copies);
}
#[tokio::test]
async fn family_statements_reject_stale_batches_and_withdraw_one_held_family_without_releasing_another()
 {
    let (a, t, _) = demo_with_admin().await;
    for id in [1, 4] {
        line(&a, &t, id, 10000).await;
        ready(&a, &t, id).await;
    }
    let f = json!({"patient_ids":[1,4],"period":"since_zero"});
    let review = call(&a, &t, PREVIEW, f.clone(), 200).await;
    line(&a, &t, 4, -2000).await;
    call(&a, &t, PREPARE, prepare(&f, &review), 409).await;
    assert_eq!(state(&a, &t).await["family_statement_runs"], json!([]));
    let copies = issue(&a, &t, &f).await;
    let all = items(&copies);
    hold(&a, &t, 4, 8000).await;
    call(&a, &t, CHECK, all.clone(), 409).await;
    call(&a, &t, RECORD, action(&all, "delivered"), 409).await;
    assert_eq!(state(&a, &t).await["family_statement_events"], json!([]));
    call(&a, &t, CHECK, items(&json!([copies[0]])), 200).await;
    let held = items(&json!([copies[1]]));
    call(&a, &t, RECORD, action(&held, "withdrawn"), 200).await;
    assert_eq!(row(&a, &t, 1).await["status"], "later");
    let b = row(&a, &t, 4).await;
    assert!(b["last"].is_null());
    assert_eq!(b["status"], "hold");
}
#[tokio::test]
async fn family_statements_custom_period_and_last_zero_match_the_ledger_and_recheck_contact_access()
{
    let (a, t, _) = demo_with_admin().await;
    edit(
        &a,
        &t,
        1,
        json!({"address":"15 Demo Street","city":"Demo","region":"CA","postal_code":"91909"}),
    )
    .await;
    for n in [3000, -3000, 1500] {
        line(&a, &t, 1, n).await;
    }
    let mut v = prefs(&row(&a, &t, 1).await);
    v["settings"]["method"] = json!("mail");
    call(&a, &t, SAVE, v, 200).await;
    let f = json!({"patient_ids":[1],"period":"since_zero"});
    let snap = call(&a, &t, PREVIEW, f, 200).await["copies"][0]["snapshot"].clone();
    assert_eq!(snap["address"][0], "15 Demo Street");
    assert_eq!(snap["people"][0]["lines"].as_array().unwrap().len(), 1);
    let f = json!({"patient_ids":[1],"period":"custom","from":date_at(0)});
    let before = call(&a, &t, PREVIEW, f.clone(), 200).await;
    assert_eq!(
        before["copies"][0]["snapshot"]["people"][0]["lines"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let copies = issue(&a, &t, &f).await;
    edit(&a, &t, 1, json!({"address":"Different address"})).await;
    call(&a, &t, CHECK, items(&copies), 409).await;
    call(&a, &t, RECORD, action(&items(&copies), "withdrawn"), 200).await;
    assert_eq!(row(&a, &t, 1).await["status"], "setup");
}
#[tokio::test]
async fn family_statements_denied_to_front_desk_duplicate_selection_and_invalid_period() {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let observer = demo_staff(&a, &t, "read_only").await;
    line(&a, &t, 1, 5000).await;
    ready(&a, &bill, 1).await;
    for v in [
        json!({"patient_ids":[1,1],"period":"activity"}),
        json!({"patient_ids":[1],"period":"custom","from":date_at(1)}),
    ] {
        call(&a, &bill, PREVIEW, v, 422).await;
    }
    let copies = issue(&a, &bill, &form()).await;
    let q = items(&copies);
    for role in [&front, &observer] {
        call(&a, role, CHECK, q.clone(), 403).await;
        call(&a, role, RECORD, action(&q, "delivered"), 403).await;
    }
    assert_eq!(state(&a, &front).await["family_statements"], json!([]));
    let old = state(&a, &t).await["ledger"].clone();
    call(&a, &t, RECORD, action(&q, "withdrawn"), 200).await;
    assert_eq!(row(&a, &bill, 1).await["status"], "ready");
    call(
        &a,
        &t,
        "/api/statements/create",
        json!({"patient_id":1}),
        201,
    )
    .await;
    assert_eq!(state(&a, &t).await["ledger"], old);
}
