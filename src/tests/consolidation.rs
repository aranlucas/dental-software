use super::duplicates::{BOARD, REVIEW, add, compare, decision};
use super::implants::state;
use super::ortho::call;
use super::portal::act;
use super::portal_accounts::open;
use super::*;
const PREVIEW: &str = "/api/duplicates/preview";
const FILE: &str = "/api/duplicates/file";
const HISTORY: &str = "/api/duplicates/timeline";
fn pair(id: i64) -> Value {
    json!({"left":1,"right":id,"keep_id":1})
}
async fn reviewed(a: &Router, t: &str) -> i64 {
    let id = add(a, t).await;
    let v = decision(&compare(a, t, id).await, "same", "verified-charts-proof");
    call(a, t, REVIEW, v, 201).await;
    id
}
async fn preview(a: &Router, t: &str, id: i64) -> Value {
    call(a, t, PREVIEW, pair(id), 200).await
}
fn sign(plan: &Value) -> Value {
    let id = &plan["source"]["id"];
    json!({"left":1,"right":id,"keep_id":1,"action":plan["action"],"reason":"Reviewed fictional charts separately","chart_number":id.to_string(),"digest":plan["digest"],"confirm":true,
 "request_id":format!("sign-link-{}-{}-0001",id,plan["action"])})
}
#[tokio::test]
async fn consolidation_blocks_open_work_including_a_zero_net_unallocated_balance() {
    let (a, t, _) = demo_with_admin().await;
    let id = reviewed(&a, &t).await;
    let s = call(
        &a,
        &t,
        "/api/procedures",
        json!({"patient_id":id,"code":"DEMO","description":"Full exam","fee_cents":2000}),
        201,
    )
    .await;
    let plan = preview(&a, &t, id).await;
    assert!(
        plan["inventory"]["blockers"]
            .to_string()
            .contains("Open treatment")
    );
    call(&a, &t, FILE, sign(&plan), 409).await;
    call(
        &a,
        &t,
        &format!("/api/procedures/{}/complete", s["id"]),
        json!({}),
        200,
    )
    .await;
    let plan = preview(&a, &t, id).await;
    assert_eq!(plan["inventory"]["balance_cents"], 2000);
    let pay = call(
        &a,
        &t,
        "/api/ledger",
        json!({"patient_id":id,"kind":"payment","description":"Payment memo","amount_cents":2000}),
        201,
    )
    .await;
    let plan = preview(&a, &t, id).await;
    assert_eq!(plan["inventory"]["balance_cents"], 0);
    assert!(
        plan["inventory"]["blockers"]
            .to_string()
            .contains("Unresolved charges")
    );
    let charge = state(&a, &t).await["ledger"][0]["id"].clone();
    call(
        &a,
        &t,
        "/api/allocations/create",
        json!({"patient_id":id,"credit_id":pay["id"],"charge_id":charge,"amount_cents":2000}),
        201,
    )
    .await;
    let plan = preview(&a, &t, id).await;
    assert_eq!(plan["inventory"]["blockers"], json!([]));
    let before = state(&a, &t).await;
    let item = call(&a, &t, FILE, sign(&plan), 201).await;
    assert_eq!(call(&a, &t, FILE, sign(&plan), 200).await, item);
    let after = state(&a, &t).await;
    assert_eq!(after["duplicate_charts"][id.to_string()], 1);
    for kind in ["procedures", "ledger", "allocations"] {
        assert_eq!(before[kind], after[kind]);
    }
    let entry = call(
        &a,
        &t,
        HISTORY,
        json!({"keep_id":1,"duplicate_id":id,"q":"Full exam"}),
        200,
    )
    .await;
    assert_eq!(entry["events"][0]["chart_id"], id);
    assert_eq!(entry["events"][0]["record"]["description"], "Full exam");
    assert!(!entry.to_string().contains("Payment memo"));
    assert!(!entry.to_string().contains("fee_cents"));
}
#[tokio::test]
async fn consolidation_requires_admin_current_file_review_and_closes_the_old_pass_permanently() {
    let (a, t, _) = demo_with_admin().await;
    let id = reviewed(&a, &t).await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let (token, _) = open(
        &a,
        &t,
        json!({"patient_id":id,"form_ids":[],"show_balance":true}),
    )
    .await;
    let first = preview(&a, &t, id).await;
    call(&a, &front, PREVIEW, pair(id), 403).await;
    call(&a, &clinician, FILE, sign(&first), 403).await;
    call(
        &a,
        &t,
        "/api/notes",
        json!({"patient_id":id,"body":"Earlier patient history"}),
        201,
    )
    .await;
    call(&a, &t, FILE, sign(&first), 409).await;
    let plan = preview(&a, &t, id).await;
    let mut wrong = sign(&plan);
    wrong["chart_number"] = json!("1");
    call(&a, &t, FILE, wrong, 422).await;
    call(&a, &t, FILE, sign(&plan), 201).await;
    act(&a, &token, json!({"action":"refresh"}), 401).await;
    let view = json!({"keep_id":1,"duplicate_id":id});
    call(&a, &front, HISTORY, view.clone(), 403).await;
    let both = call(&a, &clinician, HISTORY, view.clone(), 200).await;
    assert_eq!(
        both["events"][0]["record"]["body"],
        "Earlier patient history"
    );
    call(&a, &t, HISTORY, json!({"keep_id":4,"duplicate_id":id}), 409).await;
    call(
        &a,
        &t,
        "/api/notes",
        json!({"patient_id":id,"body":"Attempt"}),
        409,
    )
    .await;
    call(
        &a,
        &t,
        "/api/patients",
        json!({"name":"Linked attempt","guarantor_id":id}),
        409,
    )
    .await;
    let (status, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/patients/{id}"),
        json!({"status":"active"}),
    )
    .await;
    assert_eq!(status, 409);
    let c = compare(&a, &front, id).await;
    assert_eq!(c["status"], "filed");
    call(
        &a,
        &t,
        REVIEW,
        decision(&c, "reopen", "try-to-bypass-archival"),
        409,
    )
    .await;
    let q = call(
        &a,
        &front,
        BOARD,
        json!({"patient_id":id,"filter":"filed"}),
        200,
    )
    .await;
    assert_eq!(q["total"], 1);
    let restore = preview(&a, &t, id).await;
    assert_eq!(restore["action"], "restore");
    call(&a, &t, FILE, sign(&restore), 201).await;
    assert_eq!(compare(&a, &t, id).await["status"], "changed");
    call(&a, &t, HISTORY, view, 409).await;
    act(&a, &token, json!({"action":"refresh"}), 401).await;
    call(
        &a,
        &t,
        "/api/notes",
        json!({"patient_id":id,"body":"Now allowed"}),
        201,
    )
    .await;
    call(&a, &t, PREVIEW, pair(id), 409).await;
}
#[tokio::test]
async fn consolidation_checks_the_entire_family_and_rejects_unreviewed_or_swapped_pairs() {
    let (a, t, _) = demo_with_admin().await;
    let id = reviewed(&a, &t).await;
    call(
        &a,
        &t,
        PREVIEW,
        json!({"left":1,"right":id,"keep_id":id}),
        409,
    )
    .await;
    call(&a, &t, PREVIEW, pair(4), 409).await;
    let old = preview(&a, &t, id).await;
    call(
        &a,
        &t,
        "/api/patients",
        json!({"name":"Family member","guarantor_id":id}),
        201,
    )
    .await;
    call(&a, &t, FILE, sign(&old), 409).await;
    let blocked = preview(&a, &t, id).await;
    assert!(
        blocked["inventory"]["blockers"]
            .to_string()
            .contains("Family members billed")
    );
    call(&a, &t, FILE, sign(&blocked), 409).await;
}
