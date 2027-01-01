use super::implants::state;
use super::incoming_summary::{document, stored};
use super::ortho::call;
use super::summaries::allergy;
use super::*;
const COMPARE: &str = "/api/summaries/incoming/compare";
const RESOLVE: &str = "/api/summaries/incoming/resolve";
fn request(receipt: &Value, ids: &[&Value], decisions: Value) -> Value {
    json!({"patient_id":1,"receipt_id":receipt["id"],"decisions":decisions,"medical_snapshot":{"entry_ids":ids,"review_id":null}})
}
fn add(line: i64) -> Value {
    json!({"line":line,"action":"add","body":"Clinician reviewed detail","note":"Checked with fictional patient","flag":false})
}
fn skip(line: i64) -> Value {
    json!({"line":line,"action":"skip","note":"Received for background only"})
}
async fn sign(a: &Router, t: &str, plan: Value) -> Value {
    let preview = call(a, t, COMPARE, plan.clone(), 200).await;
    assert!(!preview.to_string().contains("saved_id"));
    json!({"plan":plan,"digest":preview["digest"],"request_id":format!("decide-summary-{}",preview["digest"].as_str().unwrap()),"confirm":true})
}
#[tokio::test]
async fn outside_review_can_match_add_defer_and_skip_without_clearing_other_medical_items() {
    let doc = document().await;
    let (a, t, _) = demo_with_admin().await;
    let old = allergy(&a, &t).await;
    let u = demo_staff(&a, &t, "clinician").await;
    let input = stored(&a, &t, &doc).await;
    let choices = json!([{"line":1,"action":"match","entry_id":old["id"],"note":"Same allergy confirmed"},add(3)]);
    let p = request(&input, &[&old["id"]], choices);
    let before = state(&a, &t).await;
    let q = sign(&a, &u, p.clone()).await;
    assert_eq!(
        state(&a, &t).await["medical_entries"],
        before["medical_entries"]
    );
    let saved = call(&a, &u, RESOLVE, q.clone(), 200).await;
    assert_eq!(saved, call(&a, &u, RESOLVE, q.clone(), 200).await);
    assert_eq!(saved["remaining"], 1);
    assert_eq!(saved["recorded_by"]["role"], "clinician");
    let current = state(&a, &t).await;
    assert_eq!(current["medical_entries"][0], old);
    let e = &current["medical_entries"][1];
    assert_eq!(e["title"], "Sample medication");
    assert_eq!(e["summary_receipt_id"], input["id"]);
    assert_eq!(e["summary_line"], 3);
    assert_eq!(e["body"], "Clinician reviewed detail");
    assert_eq!(e["source"], "Prior chart");
    assert_eq!(e["started_on"], "2020-01-05");
    assert_eq!(e["id"], saved["decisions"][1]["saved_id"]);
    call(&a, &u, COMPARE, p, 409).await;
    let q = sign(
        &a,
        &t,
        request(&input, &[&old["id"], &e["id"]], json!([skip(2)])),
    )
    .await;
    let done = call(&a, &t, RESOLVE, q, 200).await;
    assert_eq!(done["remaining"], 0);
    let current = state(&a, &t).await;
    assert_eq!(
        current["summary_reconciliations"].as_array().unwrap().len(),
        2
    );
    assert_eq!(current["medical_entries"].as_array().unwrap().len(), 2);
    for key in [
        "procedures",
        "ledger",
        "patients",
        "list_reviews",
        "health_reviews",
        "rx_history",
        "incoming_summaries",
    ] {
        assert_eq!(current[key], before[key], "{key}")
    }
}
#[tokio::test]
async fn outside_review_revisions_append_history_and_roll_back_duplicate_unknown_mixed_or_changed_inputs()
 {
    let doc = document().await;
    let (a, t, _) = demo_with_admin().await;
    let original = allergy(&a, &t).await;
    let input = stored(&a, &t, &doc).await;
    let id = &original["id"];
    let choice = json!({"line":1,"action":"revise","note":"Patient confirms the outside reaction","entry_id":id,"body":"Updated chart text","flag":true});
    for (entries, status) in [
        (json!([add(2), add(1)]), 409),
        (json!([add(3), skip(3)]), 409),
        (json!([choice, skip(20)]), 409),
        (
            json!([{"line":2,"action":"match","note":"Different category","entry_id":id}]),
            409,
        ),
        (
            json!([{"line":1,"action":"add","note":"No flag specified","body":"Fact"}]),
            422,
        ),
        (
            json!([{"line":1,"action":"skip","body":"Unexpected detail","note":"OK"}]),
            422,
        ),
        (json!([]), 422),
    ] {
        call(&a, &t, COMPARE, request(&input, &[id], entries), status).await;
    }
    assert_eq!(state(&a, &t).await["medical_entries"], json!([original]));
    let second = sign(&a, &t, request(&input, &[id], json!([skip(2)]))).await;
    let a1 = sign(&a, &t, request(&input, &[id], json!([choice]))).await;
    let mut altered = a1.clone();
    altered["plan"]["decisions"][0]["body"] = json!("After preview");
    call(&a, &t, RESOLVE, altered, 409).await;
    call(&a, &t, RESOLVE, a1, 200).await;
    call(&a, &t, RESOLVE, second, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["medical_entries"][0], original);
    let next = &s["medical_entries"][1];
    assert_eq!(next["previous_id"], *id);
    assert_eq!(next["reason"], "Patient confirms the outside reaction");
    assert_eq!(next["reaction"], "Example reaction");
    assert_eq!(next["severity"], "Unknown");
    assert_eq!(next["flag"], true);
    assert_eq!(s["summary_reconciliations"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn outside_review_checks_original_scope_permissions_and_concurrent_clinical_activity() {
    let mut x = document().await;
    x["entry"][5]["resource"]["status"] = json!("not-taken");
    for key in ["clinical", "documents"] {
        let (a, t, _) = demo_with_admin().await;
        let r = stored(&a, &t, &x).await;
        let u = super::permissions::setup(&a, &t, "clinician", json!([key])).await;
        let plan = request(&r, &[], json!([add(2)]));
        call(&a, &u, COMPARE, plan.clone(), 403).await;
        call(&a, &u, RESOLVE, sign(&a, &t, plan).await, 403).await;
    }
    let (a, t, _) = demo_with_admin().await;
    let r = stored(&a, &t, &x).await;
    call(&a, &t, COMPARE, request(&r, &[], json!([add(3)])), 409).await;
    let mut plan = request(&r, &[], json!([add(2), skip(3)]));
    let signed = sign(&a, &t, plan.clone()).await;
    let user = demo_staff(&a, &t, "clinician").await;
    call(&a, &user, RESOLVE, signed.clone(), 409).await;
    plan["patient_id"] = json!(4);
    call(&a, &t, COMPARE, plan, 422).await;
    allergy(&a, &t).await;
    call(&a, &t, COMPARE, signed["plan"].clone(), 409).await;
    call(&a, &t, RESOLVE, signed, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["summary_reconciliations"], json!([]));
    assert_eq!(s["medical_entries"].as_array().unwrap().len(), 1);
}
