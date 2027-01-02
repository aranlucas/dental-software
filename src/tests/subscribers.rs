use super::benefits::{draft, enroll, plan, submit};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const PREVIEW: &str = "/api/payers/subscribers/preview";
const SAVE: &str = "/api/payers/subscribers/save";
async fn setup(a: &Router, t: &str, d: &Value, key: &str) -> Value {
    let preview = call(a, t, PREVIEW, d.clone(), 200).await;
    json!({"draft":d,"stamp":preview["stamp"],"claim_ids":preview["claim_ids"],"request_id":format!("practice-sign-policy-{key}"),"confirm":true,"accept_warnings":true})
}
fn addition(p: &Value, e: &Value) -> Value {
    json!({"mode":"attach","plan_id":p["id"],"effective_date":date_at(0),"subscriber":{"enrollment_id":e["id"]},
          "members":[{"patient_id":4,"relationship":"child","priority":1},{"patient_id":7,"relationship":"spouse","priority":1}],"reason":"Reviewed coverage letter"})
}
async fn another(a: &Router, t: &str) -> Value {
    call(
        a,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Union Health","plan_name":"New group"}),
        201,
    )
    .await
}
#[tokio::test]
async fn subscribers_dependent_attach_is_a_single_reviewed_atomic_run_without_guarantor_or_ledger_changes()
 {
    let (a, t, _) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    let (p, e) = plan(&a, &t).await;
    let d = addition(&p, &e);
    let original = state(&a, &t).await;
    let mut req = setup(&a, &billing, &d, "add").await;
    assert_eq!(state(&a, &t).await["enrollments"], original["enrollments"]);
    req["accept_warnings"] = json!(false);
    call(&a, &billing, SAVE, req.clone(), 422).await;
    req["accept_warnings"] = json!(true);
    let single = call(&a, &billing, SAVE, req.clone(), 201).await;
    assert_eq!(call(&a, &billing, SAVE, req.clone(), 200).await, single);
    assert_eq!(single["created_ids"].as_array().unwrap().len(), 2);
    call(&a, &t, SAVE, req, 409).await;
    let result = state(&a, &t).await;
    assert_eq!(result["patients"], original["patients"]);
    assert_eq!(result["ledger"], json!([]));
    assert_eq!(
        result["subscriber_enrollments"].as_array().unwrap().len(),
        1
    );
    let deps = result["enrollments"].as_array().unwrap();
    assert_eq!(deps.len(), 3);
    for item in deps {
        assert_eq!(item["subscriber_id"], e["subscriber_id"]);
        assert_eq!(item["subscriber_name"], e["subscriber_name"]);
    }
    assert_eq!(deps[0], e);
    assert_eq!(deps[1]["relationship"], "child");
    assert_eq!(deps[2]["relationship"], "spouse");
    call(&a, &t, PREVIEW, d, 409).await;
}
#[tokio::test]
async fn subscribers_collision_or_stale_subscriber_rolls_every_member_back_and_respects_permissions()
 {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let d = addition(&p, &e);
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    let req = setup(&a, &t, &d, "before").await;
    for who in [
        blocked,
        demo_staff(&a, &t, "receptionist").await,
        demo_staff(&a, &t, "read_only").await,
        demo_staff(&a, &t, "clinician").await,
    ] {
        call(&a, &who, PREVIEW, d.clone(), 403).await;
        call(&a, &who, SAVE, req.clone(), 403).await;
    }
    let x = another(&a, &t).await;
    let mut test = d.clone();
    test["plan_id"] = x["id"].clone();
    call(&a, &t, PREVIEW, test, 409).await;
    let mut invalid = d.clone();
    invalid["subscriber"] =
        json!({"subscriber_id":"  demo-123 ","subscriber_name":"Different name"});
    call(&a, &t, PREVIEW, invalid, 409).await;
    let mut invalid = d.clone();
    invalid["members"][1]["patient_id"] = json!(4);
    call(&a, &t, PREVIEW, invalid, 422).await;
    let mut invalid = d.clone();
    invalid["members"][1]["relationship"] = json!("self");
    call(&a, &t, PREVIEW, invalid, 409).await;
    enroll(&a, &t, &x, 7, "ALT123").await;
    call(&a, &t, SAVE, req, 409).await;
    call(&a, &t, PREVIEW, d.clone(), 409).await;
    let result = state(&a, &t).await;
    assert_eq!(result["enrollments"].as_array().unwrap().len(), 2);
    assert_eq!(result["subscriber_enrollments"], json!([]));
}
#[tokio::test]
async fn subscribers_change_policy_preserves_coverage_history_and_frozen_claims_with_explicit_acknowledgment()
 {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let child = enroll(&a, &t, &p, 4, "DEMO-123").await;
    let next = another(&a, &t).await;
    let change = json!({"mode":"switch","source_id":e["id"],"plan_id":next["id"],"effective_date":date_at(0),
        "subscriber":{"subscriber_name":"Alex Rivera","subscriber_id":"Updated-44"},"members":[{"enrollment_id":child["id"],"relationship":"child","priority":1},{"enrollment_id":e["id"],"relationship":"self","priority":1}],"reason":"Group replacement"});
    let planned = setup(&a, &t, &change, "early").await;
    let claim = draft(&a, &t, &e).await;
    call(&a, &t, SAVE, planned.clone(), 409).await;
    call(&a, &t, PREVIEW, change.clone(), 409).await;
    submit(&a, &t, &claim).await;
    let before = state(&a, &t).await;
    call(&a, &t, SAVE, planned, 409).await;
    let mut req = setup(&a, &t, &change, "switch").await;
    assert_eq!(req["claim_ids"], json!([claim["id"]]));
    req["claim_ids"] = json!([]);
    call(&a, &t, SAVE, req.clone(), 409).await;
    let rolled = state(&a, &t).await;
    assert_eq!(rolled["enrollments"], before["enrollments"]);
    assert_eq!(rolled["enrollment_revisions"], json!([]));
    req["claim_ids"] = json!([claim["id"]]);
    let result = call(&a, &t, SAVE, req.clone(), 201).await;
    assert_eq!(call(&a, &t, SAVE, req, 200).await, result);
    let st = state(&a, &t).await;
    assert_eq!(st["claims"], before["claims"]);
    assert_eq!(st["ledger"], before["ledger"]);
    assert_eq!(st["enrollment_revisions"].as_array().unwrap().len(), 2);
    let all = st["enrollments"].as_array().unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(all[0]["end_date"], date_at(-1));
    assert_eq!(all[1]["end_date"], date_at(-1));
    assert_eq!(all[2]["effective_date"], date_at(0));
    assert_eq!(all[3]["subscriber_id"], "Updated-44");
    let end = json!({"mode":"end","source_id":all[2]["id"],"through":date_at(30),"reason":"Dependent leaving coverage","members":[{"enrollment_id":all[2]["id"]}]});
    let req = setup(&a, &t, &end, "drop").await;
    call(&a, &t, SAVE, req, 201).await;
    let last = state(&a, &t).await;
    assert_eq!(last["enrollments"][2]["end_date"], date_at(30));
    assert_eq!(last["enrollments"][3]["end_date"], "");
}
#[tokio::test]
async fn subscribers_cannot_end_another_policy_or_outlive_the_selected_subscriber() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let other = enroll(&a, &t, &p, 10, "ALTERNATE").await;
    let mut end = json!({"mode":"end","source_id":e["id"],"through":date_at(30),"members":[{"enrollment_id":e["id"]},{"enrollment_id":other["id"]}],"reason":"Review dates"});
    call(&a, &t, PREVIEW, end.clone(), 409).await;
    end["members"] = json!([{"enrollment_id":e["id"]}]);
    let req = setup(&a, &t, &end, "stop").await;
    call(&a, &t, SAVE, req, 201).await;
    let mut add = addition(&p, &e);
    call(&a, &t, PREVIEW, add.clone(), 422).await;
    add["end_date"] = date_at(30);
    call(&a, &t, PREVIEW, add, 200).await;
}
#[tokio::test]
async fn subscribers_same_plan_replacement_rechecks_the_final_policy_independently_of_member_order()
{
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let child = enroll(&a, &t, &p, 4, "DEMO-123").await;
    // Change which person is the policyholder without changing the plan or member ID.
    let mut change = json!({"mode":"switch","source_id":e["id"],"plan_id":p["id"],"effective_date":date_at(10),
        "subscriber":{"subscriber_name":"Jamie Chen","subscriber_id":"DEMO-123"},"members":[{"enrollment_id":child["id"],"relationship":"self","priority":1},{"enrollment_id":e["id"],"relationship":"other","priority":1}],"reason":"Correct subscriber prospectively"});
    call(&a, &t, PREVIEW, change.clone(), 200).await;
    change["members"].as_array_mut().unwrap().reverse();
    let req = setup(&a, &t, &change, "reverse").await;
    call(&a, &t, SAVE, req, 201).await;
    let result = state(&a, &t).await;
    let records = result["enrollments"].as_array().unwrap();
    assert_eq!(records[1]["end_date"], date_at(9));
    assert_eq!(records[2]["subscriber_name"], "Jamie Chen");
    assert_eq!(records[3]["relationship"], "self");
    assert_eq!(records[3]["patient_id"], 4);
    assert_eq!(records[3]["effective_date"], date_at(10));
}
