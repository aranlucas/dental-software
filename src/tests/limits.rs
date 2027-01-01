use super::benefits::{
    CALENDAR, RECORD, STATEMENT, balance, context, draft, enroll, plan, submit, terms, usage,
};
use super::implants::state;
use super::ortho::{call, date_at};
use super::projections::{PREVIEW, RELEASE, item, query, save};
use super::*;
pub(super) const SET: &str = "/api/benefits/limits";
pub(super) const HISTORY: &str = "/api/benefits/dates";
pub(super) fn sample() -> Value {
    json!({"label":"Covered exams","start":"2020-01-01","matcher":{"kind":"codes","codes":["demo-exam","MOCK"]},"wait_months":0,
     "waive_deductible":true,"frequency":{"period":"benefit_year","tooth":false,"quantity":1}})
}
pub(super) fn publish(p: &Value, rules: Value) -> Value {
    json!({"scope":"plan","target_id":p["id"],"expected":p,"rules":rules,"inherit":false,
        "source":"Outside terms checked","confirm":true,"request_id":format!("limit-publish-test-{}",p["id"])})
}
pub(super) fn outside(e: &Value, day: &str) -> Value {
    json!({"patient_id":e["patient_id"],"enrollment_id":e["id"],"expected":e,"day":day,"code":"MOCK","tooth":"8",
        "source":"Private service evidence","confirm":true,"request_id":format!("outside-service-{}-{day}",e["id"])})
}
async fn simulate(a: &Router, t: &str, e: &Value, day: &str, ids: Value) -> Value {
    let b = call(a, t, STATEMENT, context(e, json!(day)), 200).await;
    call(a, t, PREVIEW, query(&b, ids, true), 200).await
}
#[tokio::test]
async fn limits_service_year_shares_code_group_across_services_and_ignores_other_patients() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let family = enroll(&a, &t, &p, 4, "DEMO-123").await;
    call(&a, &t, CALENDAR, terms(&p), 200).await;
    let spec = publish(&p, json!([sample()]));
    let v = call(&a, &t, SET, spec.clone(), 200).await;
    assert_eq!(v, call(&a, &t, SET, spec, 200).await);
    let second = item(&a, &t, "MOCK", 10000).await;
    let ids = json!([3, second["id"]]);
    call(&a, &t, HISTORY, outside(&family, "2024-02-01"), 200).await;
    let p1 = simulate(&a, &t, &e, "2024-02-29", ids.clone()).await;
    assert_eq!(p1["lines"][0]["insurance_cents"], 6800);
    assert_eq!(p1["lines"][0]["deductible_cents"], 0);
    assert_eq!(p1["lines"][1]["limits"]["blocked"], true);
    assert_eq!(p1["lines"][1]["limits"]["rules"][0]["next"], "2024-03-01");
    assert_eq!(p1["totals"]["insurance_cents"], 6800);
    call(&a, &t, HISTORY, outside(&e, "2024-02-01"), 200).await;
    assert_eq!(
        simulate(&a, &t, &e, "2024-02-29", ids.clone()).await["totals"]["insurance_cents"],
        0
    );
    assert_eq!(
        simulate(&a, &t, &e, "2024-03-01", ids).await["totals"]["insurance_cents"],
        6800
    );
}
#[tokio::test]
async fn limits_rolling_month_end_and_tooth_specific_history_block_only_matching_sites() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let mut r = sample();
    r["frequency"] = json!({"period":"rolling","quantity":1,"months":1,"tooth":true});
    call(&a, &t, SET, publish(&p, json!([r])), 200).await;
    let second = item(&a, &t, "MOCK", 10000).await;
    let ids = json!([second["id"]]);
    let mut other = outside(&e, "2024-02-01");
    other["tooth"] = json!("7");
    call(&a, &t, HISTORY, other, 200).await;
    let v = call(&a, &t, HISTORY, outside(&e, "2024-01-31"), 200).await;
    let prev = simulate(&a, &t, &e, "2024-02-29", ids.clone()).await;
    assert_eq!(prev["lines"][0]["insurance_cents"], 0);
    assert_eq!(prev["lines"][0]["limits"]["rules"][0]["count"], 1);
    assert_eq!(prev["lines"][0]["limits"]["rules"][0]["next"], "2024-03-01");
    assert_eq!(
        simulate(&a, &t, &e, "2024-03-01", ids.clone()).await["totals"]["insurance_cents"],
        8000
    );
    let mut again = outside(&e, "2024-01-31");
    again["request_id"] = json!("another-duplicate-event");
    call(&a, &t, HISTORY, again, 409).await;
    let correction = json!({"patient_id":1,"enrollment_id":e["id"],"expected":e,"void_id":v["id"],"source":"Incorrect date","request_id":"clear-external-service","confirm":true});
    call(&a, &t, HISTORY, correction.clone(), 200).await;
    assert_eq!(
        simulate(&a, &t, &e, "2024-02-29", ids).await["totals"]["insurance_cents"],
        8000
    );
    let q = query(&balance(&a, &t, &e).await, json!([3]), true);
    let warning = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(warning["review_needed"], true);
    call(&a, &t, RELEASE, save(&q, &warning), 409).await;
}
#[tokio::test]
async fn limits_apply_waiting_through_birthdays_and_effective_dates_with_independent_enrollment_overrides()
 {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let mut r = sample();
    r["minimum_age"] = json!(29);
    r["through_age"] = json!(30);
    r["frequency"] = Value::Null;
    r["wait_months"] = json!(3);
    r["through"] = json!("2022-01-01");
    let edition = call(&a, &t, SET, publish(&p, json!([r])), 200).await;
    for (day, n) in [
        ("2020-03-31", 0),
        ("2020-04-01", 6800),
        ("2021-04-11", 6800),
        ("2021-04-12", 0),
    ] {
        let result = simulate(&a, &t, &e, day, json!([3])).await;
        assert_eq!(result["totals"]["insurance_cents"], n, "{day}");
    }
    assert!(simulate(&a, &t, &e, "2022-01-02", json!([3])).await["lines"][0]["limits"].is_null());
    let mut override_terms = publish(&e, json!([sample()]));
    override_terms["scope"] = json!("enrollment");
    override_terms["plan_edition_id"] = edition["id"].clone();
    let personal = call(&a, &t, SET, override_terms.clone(), 200).await;
    assert_eq!(
        simulate(&a, &t, &e, "2021-04-12", json!([3])).await["totals"]["insurance_cents"],
        6800
    );
    override_terms["request_id"] = json!("release-override-rules-1");
    override_terms["rules"] = json!([]);
    override_terms["inherit"] = json!(true);
    call(&a, &t, SET, override_terms.clone(), 409).await;
    override_terms["previous_id"] = personal["id"].clone();
    call(&a, &t, SET, override_terms, 200).await;
    assert_eq!(
        simulate(&a, &t, &e, "2021-04-12", json!([3])).await["totals"]["insurance_cents"],
        0
    );
}
#[tokio::test]
async fn limits_pending_dates_are_optional_and_settled_claims_use_their_paid_lines() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let claim = draft(&a, &t, &e).await;
    let svc = item(&a, &t, "MOCK", 10000).await;
    call(&a, &t, SET, publish(&p, json!([sample()])), 200).await;
    let mut reserve = usage(&balance(&a, &t, &e).await, 5000, 0);
    reserve["claim_id"] = claim["id"].clone();
    call(&a, &t, RECORD, reserve, 200).await;
    for (pending, n) in [(false, 8000), (true, 0)] {
        let q = query(&balance(&a, &t, &e).await, json!([svc["id"]]), pending);
        let result = call(&a, &t, PREVIEW, q, 200).await;
        assert_eq!(result["totals"]["insurance_cents"], n);
    }
    submit(&a, &t, &claim).await;
    let path = format!("/api/claims/{}", claim["id"]);
    let payment = call(
        &a,
        &t,
        &format!("{path}/receive"),
        json!({"amount_cents":4900}),
        200,
    )
    .await;
    call(&a,&t,&format!("{path}/outcomes"),json!({"expected":payment,"revision":0,"lines":[{"procedure_id":3,"payment_cents":4900,"writeoff_cents":1100,"deductible_cents":600}],"note":"Mock EOB"}),200).await;
    let q = query(&balance(&a, &t, &e).await, json!([svc["id"]]), false);
    let result = call(&a, &t, PREVIEW, q, 200).await;
    assert_eq!(result["review_needed"], false);
    assert_eq!(result["lines"][0]["limits"]["rules"][0]["count"], 1);
    assert_eq!(result["totals"]["insurance_cents"], 0);
}
#[tokio::test]
async fn limits_recheck_stale_offers_safeguard_outside_dates_and_reject_invalid_versions() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let mut r = sample();
    r["frequency"]["period"] = json!("lifetime");
    let spec = publish(&p, json!([r]));
    let history = outside(&e, "2023-09-01");
    let doc = demo_staff(&a, &t, "clinician").await;
    call(&a, &doc, SET, spec.clone(), 403).await;
    call(&a, &doc, HISTORY, history.clone(), 403).await;
    for role in ["receptionist", "read_only"] {
        let who = demo_staff(&a, &t, role).await;
        call(&a, &who, SET, spec.clone(), 403).await;
        call(&a, &who, HISTORY, history.clone(), 403).await;
    }
    let limited = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    call(&a, &limited, SET, spec.clone(), 403).await;
    call(&a, &limited, HISTORY, history.clone(), 403).await;
    let mut invalid = spec.clone();
    invalid["rules"][0]["frequency"]["months"] = json!(3);
    call(&a, &t, SET, invalid, 422).await;
    let mut wrong = history.clone();
    wrong["patient_id"] = json!(4);
    call(&a, &t, HISTORY, wrong, 422).await;
    let mut future = history.clone();
    future["day"] = date_at(1);
    call(&a, &t, HISTORY, future, 422).await;
    call(&a, &t, SET, spec, 200).await;
    let q = query(&balance(&a, &t, &e).await, json!([3]), true);
    let report = call(&a, &t, PREVIEW, q.clone(), 200).await;
    call(&a, &t, RELEASE, save(&q, &report), 200).await;
    call(&a, &t, HISTORY, history, 200).await;
    assert_eq!(state(&a, &t).await["case_estimates"], json!([]));
    let mut revised = save(&q, &report);
    revised["request_id"] = json!("save-after-history-update");
    call(&a, &t, RELEASE, revised, 409).await;
    let s = state(&a, &doc).await;
    assert_eq!(s["benefit_service_dates"], json!([]));
    assert_eq!(s["benefit_limit_editions"], json!([]));
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
