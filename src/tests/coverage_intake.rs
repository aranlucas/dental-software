use super::implants::state;
use super::ortho::call;
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::*;
use super::{payers as catalog, uploads};
const OPEN: &str = "/api/coverage-intake/open";
const PREVIEW: &str = "/api/coverage-intake/preview";
const SAVE: &str = "/api/coverage-intake/save";
fn issue() -> Value {
    json!({"patient_id":1,"form_ids":[],"show_balance":false,"collect_insurance":true})
}
fn submission(n: i64) -> Value {
    json!({"action":"coverage_submission","priority":n,"values":{"carrier":" River ","group_number":"g-44","plan_name":"North Plus","member_id":"SUB-18","relationship":"self","effective_date":"2026-01-01","employer":"Fictional Practice"},"signer":"Alex Rivera","signer_role":"patient","attest":true,"request_id":format!("demo-report-plan-{n}-insurance")})
}
async fn plan(a: &Router, t: &str) -> Value {
    let payer = catalog::publish(a, t, catalog::org("River", "RV88"), "reception").await;
    let group = catalog::publish(a, t, catalog::plan(&payer["entity_id"]), "dental").await;
    group["plan_ids"][0].clone()
}
async fn inspect(a: &Router, t: &str) -> Value {
    let ticket = state(a, t).await["coverage_submissions"][0].clone();
    call(
        a,
        t,
        OPEN,
        json!({"patient_id":1,"submission_id":ticket["id"]}),
        200,
    )
    .await
}
fn enroll(report: &Value) -> Value {
    let plan = &report["plans"][0];
    json!({"decision":"enroll","patient_id":1,"submission_id":report["ticket"]["id"],"stamp":report["stamp"],"reason":"Checked group and member with office records","plan_id":plan["id"],"plan_stamp":plan["stamp"],"effective_date":"2026-01-01","end_date":""})
}
fn signed(d: &Value, r: &Value) -> Value {
    json!({"draft":d,"stamp":r["stamp"],"accept_warnings":false,"request_id":"coverage-staff-decision-example","confirm":true})
}
#[tokio::test]
async fn coverage_intake_with_two_slots_is_scoped_idempotent_and_never_returns_coverage_details() {
    let (a, t, _) = demo_with_admin().await;
    let _ = plan(&a, &t).await;
    let receptionist = demo_staff(&a, &t, "receptionist").await;
    let (plain, v) = open(
        &a,
        &t,
        json!({"patient_id":1,"show_balance":false,"form_ids":[]}),
    )
    .await;
    assert!(v["insurance_request"].is_null());
    act(&a, &plain, submission(1), 409).await;
    let (k, v) = open(&a, &receptionist, issue()).await;
    assert_eq!(
        v["insurance_request"],
        json!({"slots":[{"priority":1,"sent":false},{"priority":2,"sent":false}]})
    );
    act(&a, &k, submission(3), 409).await;
    for n in [1, 2] {
        for _ in 0..2 {
            let out = act(&a, &k, submission(n), 200).await;
            assert_eq!(
                out["insurance_request"]["slots"][(n - 1) as usize]["sent"],
                true
            );
            for term in [
                "SUB-18",
                "Fictional Practice",
                "North Plus",
                "carrier",
                "subscriber_name",
                "RV88",
                "group_number",
            ] {
                assert!(!out.to_string().contains(term), "{term}");
            }
        }
        let mut change = submission(n);
        change["values"]["carrier"] = json!("Changed insurer");
        act(&a, &k, change.clone(), 409).await;
        change["request_id"] = json!("replacement-on-a-submitted-pass");
        act(&a, &k, change, 409).await;
    }
    call(&a, &receptionist, ISSUE, issue(), 409).await;
    let tickets = state(&a, &t).await["coverage_submissions"].clone();
    assert_eq!(tickets.as_array().unwrap().len(), 2);
    assert_eq!(tickets[0]["values"]["subscriber_name"], "Alex Rivera");
    for role in ["receptionist", "clinician", "read_only"] {
        let r = if role == "receptionist" {
            receptionist.clone()
        } else {
            demo_staff(&a, &t, role).await
        };
        assert_eq!(state(&a, &r).await["coverage_submissions"], json!([]));
        for path in [OPEN, PREVIEW, SAVE] {
            call(&a, &r, path, json!({}), 403).await;
        }
    }
}
#[tokio::test]
async fn coverage_intake_rehearses_one_attachment_then_links_an_existing_policy_without_duplicate_charges()
 {
    let (a, t, _) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    let plan = plan(&a, &t).await;
    let (k, _) = open(&a, &t, issue()).await;
    act(&a, &k, submission(1), 200).await;
    let report = inspect(&a, &billing).await;
    assert_eq!(report["plans"][0]["exact"], true);
    assert_eq!(report["plans"][0]["id"], plan);
    let draft = enroll(&report);
    let result = call(&a, &billing, PREVIEW, draft.clone(), 200).await;
    assert_eq!(result["warnings"], json!([]));
    assert_eq!(state(&a, &t).await["enrollments"], json!([]));
    let input = signed(&draft, &result);
    let done = call(&a, &billing, SAVE, input.clone(), 200).await;
    assert_eq!(call(&a, &billing, SAVE, input, 200).await, done);
    let after = state(&a, &t).await;
    assert_eq!(after["enrollments"][0]["id"], done["enrollment_id"]);
    assert_eq!(after["enrollments"][0]["subscriber_id"], "SUB-18");
    assert_eq!(after["enrollments"][0]["relationship"], "self");
    assert_eq!(after["ledger"], json!([]));
    let (k, _) = open(&a, &t, issue()).await;
    let mut second = submission(1);
    second["request_id"] = json!("resubmission-policy-1234");
    act(&a, &k, second, 200).await;
    let id = state(&a, &t).await["coverage_submissions"][1]["id"].clone();
    let data = call(
        &a,
        &t,
        OPEN,
        json!({"patient_id":1,"submission_id":id}),
        200,
    )
    .await;
    call(&a, &t, PREVIEW, enroll(&data), 409).await;
    let link = json!({"patient_id":1,"submission_id":id,"stamp":data["stamp"],"plan_id":plan,"plan_stamp":data["plans"][0]["stamp"],"decision":"link","enrollment_id":done["enrollment_id"],"reason":"Reconfirmed the same coverage"});
    let report = call(&a, &t, PREVIEW, link.clone(), 200).await;
    let mut accept = signed(&link, &report);
    accept["request_id"] = json!("signed-office-link-0001");
    let result = call(&a, &t, SAVE, accept, 200).await;
    assert_eq!(result["enrollment_id"], done["enrollment_id"]);
    assert_eq!(state(&a, &t).await["enrollments"], after["enrollments"]);
}
#[tokio::test]
async fn coverage_intake_limits_card_selection_to_this_pass_and_rechecks_file_review() {
    let (a, t, _) = demo_with_admin().await;
    plan(&a, &t).await;
    let mut q = issue();
    q["allow_uploads"] = json!(true);
    let (k, _) = open(&a, &t, q.clone()).await;
    let mut file = uploads::file();
    file["kind"] = json!("insurance");
    act(&a, &k, file.clone(), 200).await;
    let (k, _) = open(&a, &t, q).await;
    let mut request = submission(1);
    request["front_slot"] = json!(1);
    act(&a, &k, request.clone(), 422).await;
    let mut other = uploads::file();
    other["request_id"] = json!("new-referral-on-this-pass");
    other["content_base64"] =
        json!(STANDARD.encode(b"%PDF-1.7\nFictional unrelated referral\n%%EOF\n"));
    act(&a, &k, other, 200).await;
    act(&a, &k, request.clone(), 422).await;
    file["request_id"] = json!("new-card-on-this-pass");
    file["content_base64"] = json!(STANDARD.encode(b"%PDF-1.7\nFictional insurance card\n%%EOF\n"));
    act(&a, &k, file, 200).await;
    request["front_slot"] = json!(2);
    request["back_slot"] = json!(2);
    act(&a, &k, request.clone(), 422).await;
    request["back_slot"] = Value::Null;
    act(&a, &k, request, 200).await;
    let opened = inspect(&a, &t).await;
    assert_eq!(opened["cards"][0]["status"], "pending");
    let draft = enroll(&opened);
    call(&a, &t, PREVIEW, draft.clone(), 409).await;
    let u = state(&a, &t).await["patient_uploads"][2].clone();
    let mut decision = uploads::review(&u, true);
    decision["document"]["name"] = json!("Patient card");
    decision["document"]["category"] = json!("Insurance");
    let accepted = call(&a, &t, uploads::REVIEW, decision, 200).await;
    call(&a, &t, PREVIEW, draft, 409).await;
    let new = inspect(&a, &t).await;
    assert_eq!(new["cards"][0]["document_id"], accepted["document_id"]);
    assert!(!new.to_string().contains("Private review notes"));
    let draft = enroll(&new);
    let result = call(&a, &t, PREVIEW, draft.clone(), 200).await;
    let done = call(&a, &t, SAVE, signed(&draft, &result), 200).await;
    assert_eq!(done["cards"], new["cards"]);
}
#[tokio::test]
async fn coverage_intake_rolls_back_an_unconfirmed_subscriber_or_changed_chart_and_preserves_the_submission()
 {
    let (a, t, _) = demo_with_admin().await;
    plan(&a, &t).await;
    let (k, _) = open(&a, &t, issue()).await;
    let mut msg = submission(2);
    msg["values"]["relationship"] = json!("child");
    act(&a, &k, msg.clone(), 422).await;
    msg["values"]["subscriber_name"] = json!("Example Other");
    msg["values"]["subscriber_dob"] = json!("2100-11-09");
    act(&a, &k, msg.clone(), 422).await;
    msg["values"]["subscriber_dob"] = json!("1965-11-09");
    msg["values"]["group_number"] = json!("NOT-EXACT");
    act(&a, &k, msg, 200).await;
    let r = inspect(&a, &t).await;
    assert_eq!(r["plans"][0]["exact"], false);
    assert_eq!(r["subscribers"], json!([]));
    let d = enroll(&r);
    let draft = call(&a, &t, PREVIEW, d.clone(), 200).await;
    assert_eq!(draft["warnings"].as_array().unwrap().len(), 2);
    let mut body = signed(&d, &draft);
    call(&a, &t, SAVE, body.clone(), 422).await;
    body["accept_warnings"] = json!(true);
    let mut altered = body.clone();
    altered["draft"]["reason"] = json!("Another reason");
    call(&a, &t, SAVE, altered, 409).await;
    let current = state(&a, &t).await;
    assert_eq!(current["enrollments"], json!([]));
    let mut p = current["patients"][0].clone();
    p["name"] = json!("Revised patient");
    super::letters::change(&a, &t, 1, p).await;
    call(&a, &t, SAVE, body, 409).await;
    let now = inspect(&a, &t).await;
    assert_eq!(now["identity_changed"], true);
    call(&a, &t, PREVIEW, enroll(&now), 409).await;
    let decline = json!({"patient_id":1,"submission_id":now["ticket"]["id"],"decision":"decline","stamp":now["stamp"],"reason":"Request current information."});
    let ready = call(&a, &t, PREVIEW, decline.clone(), 200).await;
    let done = call(&a, &t, SAVE, signed(&decline, &ready), 200).await;
    assert!(done["enrollment_id"].is_null());
    let s = state(&a, &t).await;
    assert_eq!(s["enrollments"], json!([]));
    assert_eq!(s["coverage_submissions"][0], r["ticket"]);
    assert_eq!(s["coverage_reviews"], json!([done]));
}
#[tokio::test]
async fn coverage_intake_requires_warning_acknowledgment_after_a_second_matching_plan_and_enforces_permissions()
 {
    let (a, t, _) = demo_with_admin().await;
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    let first = plan(&a, &t).await;
    let (k, _) = open(&a, &t, issue()).await;
    act(&a, &k, submission(1), 200).await;
    let d = enroll(&inspect(&a, &t).await);
    call(&a, &blocked, PREVIEW, d.clone(), 403).await;
    let result = call(&a, &t, PREVIEW, d.clone(), 200).await;
    call(&a, &blocked, SAVE, signed(&d, &result), 403).await;
    let owner = state(&a, &t).await["payer_organizations"][0]["id"].clone();
    let mut other = catalog::plan(&owner);
    other["definition"]["plan_name"] = json!("Other North");
    catalog::publish(&a, &t, other, "other-north").await;
    call(&a, &t, SAVE, signed(&d, &result), 409).await;
    let new = inspect(&a, &t).await;
    assert_eq!(
        new["plans"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["exact"] == true)
            .count(),
        2
    );
    let d = enroll(&new);
    assert_eq!(d["plan_id"], first);
    let result = call(&a, &t, PREVIEW, d.clone(), 200).await;
    assert_eq!(result["warnings"].as_array().unwrap().len(), 1);
    let mut input = signed(&d, &result);
    call(&a, &t, SAVE, input.clone(), 422).await;
    input["accept_warnings"] = json!(true);
    let saved = call(&a, &t, SAVE, input, 200).await;
    assert_eq!(saved["plan"]["id"], first);
    assert_eq!(
        state(&a, &t).await["enrollments"].as_array().unwrap().len(),
        1
    );
}
#[tokio::test]
async fn coverage_intake_matches_only_the_same_household_and_prevents_a_second_self_subscriber() {
    let (a, t, _) = demo_with_admin().await;
    let first = plan(&a, &t).await;
    let p = state(&a, &t).await["patients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == 4)
        .unwrap()
        .clone();
    let mut dependent = state(&a, &t).await["patients"][0].clone();
    dependent["guarantor_id"] = json!(4);
    super::letters::change(&a, &t, 1, dependent).await;
    let (k, _) = open(&a, &t, issue()).await;
    let mut msg = submission(1);
    msg["values"]["relationship"] = json!("spouse");
    msg["values"]["subscriber_name"] = p["name"].clone();
    msg["values"]["subscriber_dob"] = p["dob"].clone();
    act(&a, &k, msg, 200).await;
    let data = inspect(&a, &t).await;
    assert_eq!(data["subscribers"][0]["id"], 4);
    let draft = enroll(&data);
    let result = call(&a, &t, PREVIEW, draft.clone(), 200).await;
    assert_eq!(result["warnings"], json!([]));
    call(&a,&t,"/api/enrollments",json!({"plan_id":first,"patient_id":7,"subscriber_id":"SUB-18","subscriber_name":"Unrelated Member","relationship":"self","effective_date":"2025-01-01"}),201).await;
    call(&a, &t, SAVE, signed(&draft, &result), 409).await;
    assert_eq!(state(&a, &t).await["coverage_reviews"], json!([]));
}
