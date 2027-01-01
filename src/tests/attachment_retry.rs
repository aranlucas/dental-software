use super::attachment_advice::{record_response, recorded};
use super::attachments::{DECIDE, PREVIEW, PROPOSE, decision, key};
use super::claim_275::route;
use super::evidence::{EVENT, action, row_for};
use super::implants::state;
use super::ortho::call;
use super::*;
const PREPARE: &str = "/api/evidence/replacement";

async fn approved(a: &Router, t: &str, claim: &Value, seq: i64) -> (Value, Value) {
    let mut v = action(&row_for(a, t, claim).await, "requested", seq);
    v["needs"] = json!(["narrative"]);
    call(a, t, EVENT, v, 200).await;
    let mut form = key(&row_for(a, t, claim).await);
    form["selection"] = json!({"documents":[],"narrative":{"text":"Replacement selection only"}});
    let preview = call(a, t, PREVIEW, form.clone(), 200).await;
    form["confirm"] = json!(true);
    form["request_id"] = json!(format!("replacement-selection-{seq}"));
    form["packet_digest"] = preview["packet_digest"].clone();
    call(a, t, PROPOSE, form, 200).await;
    let body = decision(&key(&row_for(a, t, claim).await), &preview, "approved", seq);
    let ok = call(a, t, DECIDE, body, 200).await;
    (ok, preview)
}
async fn request(
    a: &Router,
    t: &str,
    claim: &Value,
    file: &Value,
    receipt: &Value,
    p: &Value,
) -> Value {
    let mut v = key(&row_for(a, t, claim).await);
    v["packet_digest"] = p["packet_digest"].clone();
    v["profile_id"] = file["profile_id"].clone();
    v["replaces_id"] = file["id"].clone();
    v["response_id"] = receipt["id"].clone();
    v["confirm"] = json!(true);
    v["request_id"] = json!(format!("replacement-approval-{}", file["id"]));
    v
}
fn finish(f: &Value) -> String {
    format!("{}/finish", route(f))
}
fn save(f: &Value, target: &str) -> Value {
    json!({"revision":f["revision"],"digest":f["digest"],"status":target,"note":"Outside test reference","confirm":true})
}
#[tokio::test]
async fn attachment_retry_only_admin_can_prepare_and_record_one_correction_for_a_rejected_attachment()
 {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let (cl, _, f) = recorded(&a, &t).await;
    let receipt = record_response(&a, &t, &f, true).await;
    let before = state(&a, &t).await;
    let (_, preview) = approved(&a, &t, &cl, 80).await;
    let v = request(&a, &t, &cl, &f, &receipt, &preview).await;
    call(&a, &bill, PREPARE, v.clone(), 403).await;
    let mut wrong = v.clone();
    wrong["profile_id"] = json!(123);
    call(&a, &t, PREPARE, wrong, 409).await;
    let corrected = call(&a, &t, PREPARE, v.clone(), 200).await;
    assert_eq!(corrected, call(&a, &t, PREPARE, v.clone(), 200).await);
    assert_ne!(corrected["control"], f["control"]);
    assert_eq!(corrected["reference"], f["reference"]);
    let mut again = v.clone();
    again["request_id"] = json!("another-test-correction");
    call(&a, &t, PREPARE, again.clone(), 409).await;
    call(
        &a,
        &bill,
        EVENT,
        action(&row_for(&a, &t, &cl).await, "exempt", 81),
        409,
    )
    .await;
    let returned = decision(&key(&row_for(&a, &t, &cl).await), &preview, "returned", 82);
    call(&a, &t, DECIDE, returned, 409).await;
    let data = save(&corrected, "recorded");
    call(&a, &bill, &finish(&corrected), data.clone(), 403).await;
    call(&a, &t, &finish(&corrected), data.clone(), 409).await;
    let result = call(&a, &t, &route(&corrected), Value::Null, 200).await;
    let content = result["data"].as_str().unwrap();
    assert!(content.contains("TRN*1*CASE-275-199~"));
    assert!(content.contains("<FileTypeExtension>RTF"));
    call(&a, &t, &finish(&corrected), data.clone(), 200).await;
    call(&a, &t, &route(&corrected), Value::Null, 409).await;
    call(&a, &t, &finish(&corrected), data, 409).await;
    call(&a, &t, PREPARE, again, 409).await;
    let response = record_response(&a, &t, &corrected, false).await;
    assert_eq!(response["result"], "accepted");
    let after = state(&a, &t).await;
    assert_eq!(after["claim_attachment_files"].as_array().unwrap().len(), 2);
    assert_eq!(
        after["claim_attachment_files"][0],
        before["claim_attachment_files"][0]
    );
    assert_eq!(after["claim_attachment_responses"][0], receipt);
    for k in [
        "ledger",
        "claims",
        "claim_activities",
        "claim_files",
        "claim_batches",
    ] {
        assert_eq!(before[k], after[k], "{k}");
    }
}
#[tokio::test]
async fn attachment_retry_rejects_acceptance_and_proof_preceding_the_rejection() {
    for good in [false, true] {
        let (a, t, _) = demo_with_admin().await;
        let (cl, _, f) = recorded(&a, &t).await;
        let preview = if good {
            Some(approved(&a, &t, &cl, 88).await.1)
        } else {
            None
        };
        let r = record_response(&a, &t, &f, good).await;
        let preview = if let Some(p) = preview {
            p
        } else {
            approved(&a, &t, &cl, 89).await.1
        };
        let v = request(&a, &t, &cl, &f, &r, &preview).await;
        call(&a, &t, PREPARE, v, 409).await;
    }
}
#[tokio::test]
async fn attachment_retry_survives_retirement_when_the_original_profile_changed() {
    let (a, t, _) = demo_with_admin().await;
    let (cl, _, f) = recorded(&a, &t).await;
    let response = record_response(&a, &t, &f, true).await;
    let (_, preview) = approved(&a, &t, &cl, 87).await;
    let v = request(&a, &t, &cl, &f, &response, &preview).await;
    let file = call(&a, &t, PREPARE, v, 200).await;
    call(&a, &t, &route(&file), Value::Null, 200).await;
    let mut p = super::exchange::profile(&json!({"id":cl["plan_id"]}));
    p["last_id"] = f["profile_id"].clone();
    p["values"]["receiver"] = json!("REPLACED");
    call(&a, &t, "/api/exchange/profiles", p, 200).await;
    call(&a, &t, &route(&file), Value::Null, 409).await;
    call(&a, &t, &finish(&file), save(&file, "recorded"), 409).await;
    call(&a, &t, &finish(&file), save(&file, "retired"), 200).await;
    let row = row_for(&a, &t, &cl).await;
    assert_eq!(row["stage"], "approved");
    call(
        &a,
        &t,
        DECIDE,
        decision(&key(&row), &preview, "returned", 90),
        200,
    )
    .await;
}
