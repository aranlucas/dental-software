use super::benefits::plan;
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;

const RULES: &str = "/api/insurance/benefits";
const ESTIMATE: &str = "/api/insurance/estimate";
fn rule(n: Option<i64>, waived: bool) -> Value {
    json!({"label":"Ordinary coverage","matcher":{"kind":"all"},"percent":null,"copay_cents":n,"waive_deductible":waived,
    "priority":1,"effective_from":"2020-01-01","effective_through":""})
}
fn entry(p: &Value, scope: &str, r: Value, revision: i64) -> Value {
    json!({"scope":scope,"target_id":p["id"],"expected":p,"revision":revision,"rules":[r],"reason":"Reviewed fictional plan handbook"})
}
fn service(e: &Value) -> Value {
    json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":[3],"service_date":date_at(0),"annual_used_cents":0,"deductible_met_cents":0})
}
#[tokio::test]
async fn copays_apply_after_unmet_deductible_and_respect_later_cap_and_waiver() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let original = state(&a, &t).await;
    let terms = entry(&p, "plan", rule(Some(2500), false), 0);
    call(&a, &t, RULES, terms.clone(), 200).await;
    call(&a, &t, RULES, terms, 409).await;
    let mut q = service(&e);
    let result = call(&a, &t, ESTIMATE, q.clone(), 200).await;
    assert_eq!(result["lines"][0]["deductible_cents"], 8500);
    assert_eq!(result["lines"][0]["copayment"]["applied_cents"], 0);
    assert_eq!(result["lines"][0]["insurance_cents"], 0);
    q["deductible_met_cents"] = json!(9000);
    let result = call(&a, &t, ESTIMATE, q.clone(), 200).await;
    let item = &result["lines"][0];
    assert_eq!(item["deductible_cents"], 1000);
    assert_eq!(item["insurance_cents"], 5000);
    assert_eq!(item["patient_cents"], 3500);
    assert_eq!(item["copayment"]["applied_cents"], 2500);
    q["annual_used_cents"] = json!(99000);
    let result = call(&a, &t, ESTIMATE, q.clone(), 200).await;
    assert_eq!(result["lines"][0]["insurance_cents"], 1000);
    assert_eq!(result["lines"][0]["patient_cents"], 7500);
    let personal = entry(&e, "enrollment", rule(Some(1500), true), 0);
    call(&a, &t, RULES, personal, 200).await;
    let result = call(&a, &t, ESTIMATE, service(&e), 200).await;
    let item = &result["lines"][0];
    assert_eq!(item["insurance_cents"], 7000);
    assert_eq!(item["deductible_cents"], 0);
    assert_eq!(item["coinsurance"]["scope"], "enrollment");
    assert_eq!(item["copayment"]["scheduled_cents"], 1500);
    let after = state(&a, &t).await;
    for k in [
        "ledger",
        "procedures",
        "claims",
        "enrollments",
        "insurance_plans",
    ] {
        assert_eq!(original[k], after[k]);
    }
}
#[tokio::test]
async fn copays_distinguish_zero_unknown_and_no_coverage_and_keep_exclusions_first() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let q = service(&e);
    let mut mixed = rule(Some(100), false);
    mixed["percent"] = json!(60);
    for invalid in [
        mixed,
        rule(Some(100_000_001), false),
        rule(Some(-1), false),
        rule(None, true),
    ] {
        call(&a, &t, RULES, entry(&p, "plan", invalid, 0), 422).await;
    }
    for (revision, amount, percent, expected) in [
        (0, Some(0), None, 8500),
        (1, Some(9125), None, 0),
        (2, None, Some(0), 0),
        (3, None, Some(60), 5100),
        (4, Some(123), None, 8377),
    ] {
        let mut r = rule(amount, true);
        r["percent"] = json!(percent);
        call(&a, &t, RULES, entry(&p, "plan", r, revision), 200).await;
        let result = call(&a, &t, ESTIMATE, q.clone(), 200).await;
        assert_eq!(result["lines"][0]["insurance_cents"], expected);
        assert_eq!(result["lines"][0]["patient_cents"], 8500 - expected);
    }
    call(
        &a,
        &t,
        RULES,
        entry(&e, "enrollment", rule(None, false), 0),
        200,
    )
    .await;
    call(&a, &t, ESTIMATE, q.clone(), 422).await;
    let exclusion = json!({"label":"Excluded","matcher":{"kind":"all"},"excluded":true,"priority":1,"effective_from":"2020-01-01","effective_through":""});
    call(
        &a,
        &t,
        "/api/insurance/exclusions",
        entry(&e, "enrollment", exclusion, 0),
        200,
    )
    .await;
    let result = call(&a, &t, ESTIMATE, q.clone(), 200).await;
    assert_eq!(result["lines"][0]["insurance_cents"], 0);
    call(
        &a,
        &t,
        RULES,
        entry(&e, "enrollment", rule(Some(1000), false), 1),
        200,
    )
    .await;
    let result = call(&a, &t, ESTIMATE, q, 200).await;
    assert_eq!(result["lines"][0]["copayment"]["blocked"], true);
    assert_eq!(result["lines"][0]["deductible_cents"], 0);
    assert_eq!(result["lines"][0]["insurance_cents"], 0);
}
#[tokio::test]
async fn copays_are_bounded_by_the_applicable_allowed_fee_on_the_last_effective_day() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let q = service(&e);
    let fees=call(&a,&t,"/api/insurance/fee-schedules",json!({"purpose":"allowed","name":"Exams","reason":"Fictional terms","fees":[{"code":"DEMO-EXAM","cents":950,"effective_from":"2020-01-01","effective_through":q["service_date"]}]}),200).await;
    let pin = call(
        &a,
        &t,
        "/api/insurance/fee-schedules/assign",
        json!({"plan_id":p["id"],"expected":p,"version_id":fees["id"],"reason":"Fictional terms"}),
        200,
    )
    .await;
    let r = entry(&pin["after"], "plan", rule(Some(1800), true), 0);
    call(&a, &t, RULES, r, 200).await;
    call(&a, &t, ESTIMATE, q.clone(), 409).await;
    let mut q = q;
    q["expected_plan"] = pin["after"].clone();
    let selected = call(&a, &t, ESTIMATE, q.clone(), 200).await;
    let l = &selected["lines"][0];
    assert_eq!(l["copayment"]["scheduled_cents"], 1800);
    assert_eq!(l["copayment"]["applied_cents"], 950);
    assert_eq!(l["insurance_cents"], 0);
    assert_eq!(l["patient_cents"], 8500);
    let mut next = q;
    next["service_date"] = date_at(1);
    let l = call(&a, &t, ESTIMATE, next, 200).await;
    assert_eq!(l["lines"][0]["copayment"]["applied_cents"], 1800);
    assert_eq!(l["lines"][0]["insurance_cents"], 6700);
}
