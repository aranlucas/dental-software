use super::ortho::{call, date_at};
use super::*;
pub(super) const PATH: &str = "/api/predet/request";
pub(super) async fn setup(a: &Router, t: &str) -> (Value, Value) {
    let plan = call(
        a,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Dental","plan_name":"Example PPO"}),
        201,
    )
    .await;
    let e=call(a,t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"XX-1","effective_date":"2020-01-01"}),201).await;
    let p = &call(a, t, "/api/state", Value::Null, 200).await["procedures"][0];
    let line = json!({"procedure_id":3,"description":p["description"],"code":p["code"],"fee_cents":8500,"tooth":"","surfaces":""});
    (
        plan,
        json!({"patient_id":1,"procedure_ids":[3],"expected_lines":[line],"enrollment_id":e["id"],"service_date":date_at(14),"follow_up":date_at(5),"narrative":"Proposed treatment only","request_id":"test-benefit-request1","confirm":true}),
    )
}
pub(super) fn status(r: &Value) -> String {
    format!("/api/predet/{}/status", r["id"])
}
pub(super) fn sent(r: &Value) -> Value {
    json!({"revision":r["revision"],"patient_id":1,"status":"sent","reference":"Outside 1","sent_on":date_at(0),"follow_up":date_at(7),"note":"Simulated delivery","confirm":true})
}
pub(super) fn quote(r: &Value) -> Value {
    json!({"revision":r["revision"],"patient_id":1,"status":"quoted","note":"Internal reply summary","reference":"EST-17","received_on":date_at(0),"effective":date_at(-5),"expires":date_at(120),"lines":[{"procedure_id":3,"decision":"covered","benefit_cents":5200,"deductible_cents":1200,"reduction_cents":800}],"confirm":true})
}
pub(super) async fn quoted(a: &Router, t: &str, input: &Value) -> Value {
    let r = call(a, t, PATH, input.clone(), 200).await;
    let next = call(a, t, &status(&r), sent(&r), 200).await;
    call(a, t, &status(&r), quote(&next), 200).await
}
async fn complete(a: &Router, t: &str, v: &Value) -> Value {
    call(a, t, "/api/procedures/3/complete", json!({}), 200).await;
    call(
        a,
        t,
        "/api/claims/create",
        json!({"patient_id":1,"procedure_ids":[3],"enrollment_id":v["enrollment_id"]}),
        201,
    )
    .await
}
#[tokio::test]
async fn predet_response_is_separate_from_authorization_payment_and_claim_snapshots() {
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let q = quoted(&a, &t, &v).await;
    assert_eq!(q["estimate"]["patient_cents"], 2500);
    assert_eq!(q["estimate"]["deductible_cents"], 1200);
    assert_eq!(q["estimate"]["lines"][0]["patient_cents"], 2500);
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["procedures"][0]["status"], "planned");
    for k in ["claims", "preauthorizations", "ledger"] {
        assert_eq!(s[k], json!([]));
    }
    let claim = complete(&a, &t, &v).await;
    assert_eq!(claim["authorizations"], json!([]));
    assert_eq!(claim["predeterminations"][0]["reference"], "EST-17");
    assert!(!claim.to_string().contains("Internal reply"));
    let mut corrected = quote(&q);
    corrected["lines"][0]["benefit_cents"] = json!(4400);
    corrected["reference"] = json!("EST-18");
    let amendment = call(&a, &t, &status(&q), corrected.clone(), 200).await;
    assert_eq!(amendment["events"][1]["estimate"], q["estimate"]);
    assert_eq!(amendment["estimate"]["patient_cents"], 3300);
    call(&a, &t, &status(&q), corrected, 409).await;
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["claims"][0], claim);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn predet_retries_duplicates_stale_fees_and_wrong_patient_are_checked() {
    let (a, t, _) = demo_with_admin().await;
    let (_, mut v) = setup(&a, &t).await;
    v["expected_lines"][0]["fee_cents"] = json!(8400);
    call(&a, &t, PATH, v.clone(), 409).await;
    v["expected_lines"][0]["fee_cents"] = json!(8500);
    v["patient_id"] = json!(4);
    call(&a, &t, PATH, v.clone(), 422).await;
    v["patient_id"] = json!(1);
    let r = call(&a, &t, PATH, v.clone(), 200).await;
    assert_eq!(call(&a, &t, PATH, v.clone(), 200).await, r);
    v["narrative"] = json!("Changed");
    call(&a, &t, PATH, v.clone(), 409).await;
    v["request_id"] = json!("another-request-attempt");
    call(&a, &t, PATH, v, 409).await;
    call(&a, &t, &status(&r), quote(&r), 409).await;
    let mut wrong = sent(&r);
    wrong["patient_id"] = json!(4);
    call(&a, &t, &status(&r), wrong, 422).await;
    let (s, o) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/procedures/3",
        json!({"fee_cents":9500}),
    )
    .await;
    assert_eq!(s, 200, "{o}");
    call(&a, &t, &status(&r), sent(&r), 409).await;
    assert_eq!(
        call(&a, &t, "/api/state", Value::Null, 200).await["predeterminations"],
        json!([r])
    );
}
#[tokio::test]
async fn predet_reconciles_each_line_and_retains_requests_for_information() {
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let r = call(&a, &t, PATH, v, 200).await;
    let sent = call(&a, &t, &status(&r), sent(&r), 200).await;
    let info=call(&a,&t,&status(&r),json!({"patient_id":1,"revision":sent["revision"],"status":"information","follow_up":date_at(2),"note":"Extra information requested","confirm":true}),200).await;
    for (key, bad) in [
        ("procedure_id", json!(6)),
        ("benefit_cents", json!(-1)),
        ("benefit_cents", json!(i64::MAX)),
        ("reduction_cents", json!(4000)),
        ("deductible_cents", json!(2501)),
        ("decision", json!("excluded")),
        ("decision", json!("alternative")),
        ("payment_cents", json!(120)),
    ] {
        let mut q = quote(&info);
        q["lines"][0][key] = bad;
        call(&a, &t, &status(&r), q, 422).await;
    }
    let mut q = quote(&info);
    q["received_on"] = date_at(1);
    call(&a, &t, &status(&r), q, 422).await;
    let mut q = quote(&info);
    q["lines"][0] = json!({"procedure_id":3,"decision":"excluded","benefit_cents":0,"deductible_cents":0,"reduction_cents":0,"message":"Not a plan benefit"});
    let result = call(&a, &t, &status(&r), q, 200).await;
    assert_eq!(result["estimate"]["patient_cents"], 8500);
    assert_eq!(result["events"].as_array().unwrap().len(), 3);
    assert_eq!(result["events"][1]["note"], "Extra information requested");
}
#[tokio::test]
async fn predet_expired_withdrawn_and_different_services_never_supply_claim_references() {
    for scenario in ["expired", "withdrawn", "changed"] {
        let (a, t, _) = demo_with_admin().await;
        let (_, v) = setup(&a, &t).await;
        let q = quoted(&a, &t, &v).await;
        match scenario {
            "expired" => {
                let mut correction = quote(&q);
                correction["expires"] = date_at(-1);
                call(&a, &t, &status(&q), correction, 200).await;
            }
            "withdrawn" => {
                let old=call(&a,&t,&status(&q),json!({"revision":q["revision"],"patient_id":1,"status":"withdrawn","note":"Withdrew test request","confirm":true}),200).await;
                call(&a, &t, &status(&old), sent(&old), 409).await;
            }
            _ => {
                let (s, msg) = authenticated_request(
                    &a,
                    &t,
                    "PUT",
                    "/api/procedures/3",
                    json!({"fee_cents":8100}),
                )
                .await;
                assert_eq!(s, 200, "{msg}");
            }
        }
        assert_eq!(complete(&a, &t, &v).await["predeterminations"], json!([]));
    }
}
#[tokio::test]
async fn predet_restricts_evidence_and_writes_to_authorized_staff() {
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["claims"])).await;
    call(&a, &limited, PATH, v.clone(), 403).await;
    let item = call(&a, &t, PATH, v.clone(), 200).await;
    call(&a, &limited, &status(&item), sent(&item), 403).await;
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let billing = demo_staff(&a, &t, "billing").await;
    let mut with = v.clone();
    with["document_ids"] = json!([123]);
    call(&a, &billing, PATH, with, 403).await;
    let item = call(&a, &billing, PATH, v.clone(), 200).await;

    for role in ["receptionist", "clinician", "read_only"] {
        let token = demo_staff(&a, &t, role).await;
        call(&a, &token, PATH, v.clone(), 403).await;
        call(&a, &token, &status(&item), sent(&item), 403).await;
        let s = call(&a, &token, "/api/state", Value::Null, 200).await;
        assert_eq!(
            s["predeterminations"].as_array().unwrap().len(),
            usize::from(role == "read_only")
        );
    }
}
