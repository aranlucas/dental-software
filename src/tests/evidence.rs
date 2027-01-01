use super::exchange::{create, plan, profile, reviewed};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const WORK: &str = "/api/evidence/work";
pub(super) const POLICY: &str = "/api/evidence/policy";
pub(super) const EVENT: &str = "/api/evidence/event";
pub(super) async fn row_for(a: &Router, t: &str, claim: &Value) -> Value {
    let view = call(a, t, WORK, Value::Null, 200).await;
    view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["claim_id"] == claim["id"])
        .unwrap()
        .clone()
}
pub(super) fn policy(plan: &Value) -> Value {
    json!({"plan_id":plan["id"],"last_id":null,"by_type":{"radiograph":["demo-exam"],"narrative":["*"],"eob":["DEMO-X"]},"basis":"Fictional practice checklist","enforce":true,"request_id":"evidence-practice-policy-01","confirm":true})
}
pub(super) fn action(r: &Value, status: &str, seq: i64) -> Value {
    let mut v = json!({"patient_id":r["patient_id"],"claim_id":r["claim_id"],"digest":r["digest"],"status":status,
  "note":"Reviewed office instructions","confirm":true,"request_id":format!("evidence-review-{seq:04}")});
    if matches!(status, "external" | "requested") {
        v["needs"] = json!(["narrative", "radiograph"]);
    }
    if status == "requested" {
        v["assignee_id"] = json!(1);
        v["due_date"] = date_at(1);
    }
    if status == "external" {
        v["reference"] = json!(format!("DEMO-ATTACH-{seq}"));
    }
    v
}
pub(super) async fn submit(a: &Router, t: &str, c: &Value, status: u16) {
    let (s, out) = authenticated_request(
        a,
        t,
        "PUT",
        &format!("/api/claims/{}/status", c["id"]),
        json!({"status":"submitted"}),
    )
    .await;
    assert_eq!(s, status, "{out}");
}
#[tokio::test]
async fn evidence_keeps_subscriber_and_fee_data_out_of_clinical_requests_and_checks_assignees() {
    let (a, t, _) = demo_with_admin().await;
    let plan = plan(&a, &t).await;
    let claim = create(&a, &t, &plan, 1, "self").await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let read = demo_staff(&a, &t, "read_only").await;
    let bill = demo_staff(&a, &t, "billing").await;
    let rules = policy(&plan);
    for user in [&clinician, &bill, &front, &read] {
        call(&a, user, POLICY, rules.clone(), 403).await;
    }
    call(&a, &front, WORK, Value::Null, 403).await;
    let version = call(&a, &t, POLICY, rules.clone(), 200).await;
    assert_eq!(version, call(&a, &t, POLICY, rules, 200).await);
    let r = row_for(&a, &bill, &claim).await;
    assert_eq!(r["suggestions"], json!(["narrative", "radiograph"]));
    assert_eq!(r["blocked"], true);
    assert_eq!(
        call(&a, &clinician, WORK, Value::Null, 200).await["rows"],
        json!([])
    );
    let mut req = action(&r, "requested", 1);
    for user in [&read, &front, &clinician] {
        call(&a, user, EVENT, req.clone(), 403).await;
    }
    req["assignee_id"] = json!(3);
    call(&a, &bill, EVENT, req.clone(), 422).await;
    req["assignee_id"] = json!(2);
    let mut missing = req.clone();
    missing["needs"] = json!(["narrative"]);
    call(&a, &bill, EVENT, missing, 422).await;
    let item = call(&a, &bill, EVENT, req.clone(), 200).await;
    assert_eq!(item, call(&a, &bill, EVENT, req, 200).await);
    let assigned = row_for(&a, &clinician, &claim).await;
    assert_eq!(assigned["event_id"], item["id"]);
    assert_eq!(assigned["lines"][0]["code"], "DEMO-EXAM");
    for name in [
        "carrier",
        "amount",
        "subscriber",
        "fee_cents",
        "EX-1",
        "plan_id",
    ] {
        assert!(!assigned.to_string().contains(name));
    }
    assert_eq!(
        state(&a, &clinician).await["claim_attachment_events"],
        json!([])
    );
    submit(&a, &bill, &claim, 409).await;
    call(&a, &bill, EVENT, action(&r, "exempt", 2), 409).await;
    let current = row_for(&a, &bill, &claim).await;
    call(&a, &bill, EVENT, action(&current, "exempt", 3), 200).await;
    submit(&a, &bill, &claim, 200).await;
    assert_eq!(
        call(&a, &clinician, WORK, Value::Null, 200).await["rows"],
        json!([])
    );
}
#[tokio::test]
async fn evidence_change_blocks_submission_and_rechecks_the_external_control_in_an_837d() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t).await;
    let claim = create(&a, &t, &p, 1, "self").await;
    let c2 = create(&a, &t, &p, 4, "child").await;
    let baseline = state(&a, &t).await["ledger"].clone();
    call(&a, &t, "/api/exchange/profiles", profile(&p), 200).await;
    let version = call(&a, &t, POLICY, policy(&p), 200).await;
    submit(&a, &t, &claim, 409).await;
    let r = row_for(&a, &t, &claim).await;
    let body = action(&r, "external", 5);
    call(&a, &t, EVENT, body.clone(), 200).await;
    let second = row_for(&a, &t, &c2).await;
    let mut other = action(&second, "external", 6);
    other["reference"] = body["reference"].clone();
    call(&a, &t, EVENT, other, 409).await;
    let queued = call(&a, &t, "/api/exchange/queue", Value::Null, 200).await;
    let q = queued
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["claim_id"] == claim["id"])
        .unwrap();
    assert_eq!(
        q["source"]["packet"]["support"]["reference"],
        body["reference"]
    );
    let mut details = reviewed(q);
    call(&a, &t, "/api/exchange/details", details.clone(), 409).await;
    details["values"]["attachment_ref"] = body["reference"].clone();
    let d = call(&a, &t, "/api/exchange/details", details, 200).await;
    let batch = json!({"items":[{"claim_id":claim["id"],"source_digest":q["source_digest"],"last_id":d["id"],"profile_id":q["profile_id"]}]});
    let test = call(&a, &t, "/api/exchange/preview", batch.clone(), 200).await;
    assert!(
        test["data"]
            .as_str()
            .unwrap()
            .contains("PWK*OZ*EL***AC*DEMO-ATTACH-5~")
    );
    let mut update = policy(&p);
    update["last_id"] = version["id"].clone();
    update["request_id"] = json!("policy-changes-after-review");
    update["by_type"]["perio"] = json!(["*"]);
    call(&a, &t, POLICY, update, 200).await;
    assert_eq!(row_for(&a, &t, &claim).await["stage"], "changed");
    call(&a, &t, "/api/exchange/preview", batch, 409).await;
    submit(&a, &t, &claim, 409).await;
    assert_eq!(state(&a, &t).await["ledger"], baseline);
}
#[tokio::test]
async fn evidence_enforces_staff_policy_shapes_safely_and_rechecks_current_plan() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t).await;
    let claim = create(&a, &t, &p, 1, "self").await;
    let before = row_for(&a, &t, &claim).await;
    for invalid in [
        json!({"narrative":["*","DEMO"]}),
        json!({"bogus":["DEMO"]}),
        json!({"photo":["A","a"]}),
        json!({"perio":["<tag>"]}),
        json!({}),
    ] {
        let mut input = policy(&p);
        input["by_type"] = invalid;
        call(&a, &t, POLICY, input, 422).await;
    }
    let mut advisory = policy(&p);
    advisory["enforce"] = json!(false);
    call(&a, &t, POLICY, advisory, 200).await;
    call(&a, &t, EVENT, action(&before, "external", 7), 409).await;
    let current = row_for(&a, &t, &claim).await;
    assert_eq!(current["blocked"], false);
    let mut bad = action(&current, "external", 8);
    bad["reference"] = json!("AC~PWK*");
    call(&a, &t, EVENT, bad, 422).await;
    submit(&a, &t, &claim, 200).await;
}
