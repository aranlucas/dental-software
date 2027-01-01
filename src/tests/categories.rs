use super::benefits::{
    CALENDAR, RECORD, STATEMENT, balance, context, enroll, plan, submit, terms, usage,
};
use super::implants::state;
use super::ortho::{call, date_at};
use super::projections::{PREVIEW, RELEASE, item, query, save};
use super::*;
const CONFIG: &str = "/api/benefits/categories";
const OUTSIDE: &str = "/api/benefits/usage";
const SPLIT: &str = "/api/benefits/split";

fn group() -> Value {
    json!({"name":"Alignment","period":"lifetime","separate":true,"matcher":{"kind":"codes","codes":["moCk","SVC"]},"individual_cents":75000,"family_cents":100000})
}
fn configure(p: &Value, g: Value) -> Value {
    json!({"plan_id":p["id"],"expected_plan":p,"groups":g,"confirm":true,"source":"Checked category terms","request_id":"category-setup-testing-1"})
}
fn record(s: &Value, n: i64) -> Value {
    json!({"patient_id":s["patient_id"],"enrollment_id":s["enrollment_id"],"service_date":s["service_date"],"digest":s["digest"],"category_key":s["categories"][0]["key"],
 "amount_cents":n,"confirm":true,"source":"Private category note","request_id":format!("category-input-{}-{}",s["enrollment_id"],n)})
}
#[tokio::test]
async fn categories_lifetime_ceilings_use_family_and_individual_remaining_without_using_general_funds()
 {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let f = enroll(&a, &t, &p, 4, "DEMO-123").await;
    let separate = enroll(&a, &t, &p, 7, "DEMO-999").await;
    let spec = configure(&p, json!([group()]));
    let r = call(&a, &t, CONFIG, spec.clone(), 200).await;
    assert_eq!(call(&a, &t, CONFIG, spec, 200).await, r);
    let prior = call(&a, &t, STATEMENT, context(&f, json!("2022-05-01")), 200).await;
    let old = balance(&a, &t, &e).await;
    call(&a, &t, OUTSIDE, record(&prior, 84000), 200).await;
    call(&a, &t, OUTSIDE, record(&old, 20000), 409).await;
    let current = balance(&a, &t, &e).await;
    assert_eq!(current["categories"][0]["remaining_cents"], 16000);
    assert_eq!(current["remaining_cents"], 100000);
    assert!(
        !current.to_string().contains("Jamie Chen")
            && !current.to_string().contains("Private category")
    );
    assert_eq!(
        balance(&a, &t, &separate).await["categories"][0]["remaining_cents"],
        75000
    );
    call(&a, &t, OUTSIDE, record(&current, 1000), 200).await;
    let p1 = item(&a, &t, "MOCK", 25000).await;
    let p2 = item(&a, &t, "SVC", 35000).await;
    let s = balance(&a, &t, &e).await;
    let q = query(&s, json!([p1["id"], p2["id"], 3]), true);
    let calc = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(calc["lines"][0]["insurance_cents"], 12000);
    assert_eq!(calc["lines"][1]["insurance_cents"], 3000);
    assert_eq!(calc["lines"][1]["category"]["remaining_cents"], 0);
    assert_eq!(calc["lines"][2]["insurance_cents"], 6800);
    assert_eq!(calc["remaining_cents"], 93200);
    call(&a, &t, RELEASE, save(&q, &calc), 200).await;
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn categories_annual_shared_sub_limit_consumes_the_general_max_and_resets_on_renewal() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let mut g = group();
    g["period"] = json!("annual");
    g["separate"] = json!(false);
    g["individual_cents"] = json!(12000);
    call(&a, &t, CONFIG, configure(&p, json!([g])), 200).await;
    call(&a, &t, CALENDAR, terms(&p), 200).await;
    let period = |d: &str| context(&e, json!(d));
    let current = call(&a, &t, STATEMENT, period("2024-02-29"), 200).await;
    call(&a, &t, RECORD, usage(&current, 98000, 10000), 200).await;
    let before = call(&a, &t, STATEMENT, period("2024-02-29"), 200).await;
    call(&a, &t, OUTSIDE, record(&before, 8800), 200).await;
    let svc = item(&a, &t, "MOCK", 50000).await;
    let ids = json!([svc["id"]]);
    for (d, n, limit, rem) in [
        ("2024-02-29", 2000, 3200, 0),
        ("2024-03-01", 12000, 12000, 88000),
    ] {
        let s = call(&a, &t, STATEMENT, period(d), 200).await;
        assert_eq!(s["categories"][0]["remaining_cents"], limit);
        let result = call(&a, &t, PREVIEW, query(&s, ids.clone(), true), 200).await;
        assert_eq!(result["totals"]["insurance_cents"], n);
        assert_eq!(result["remaining_cents"], rem);
    }
}
async fn mixed(a: &Router, t: &str, e: &Value) -> (Value, Value) {
    let extra = item(a, t, "MOCK", 20000).await;
    for id in [3, extra["id"].as_i64().unwrap()] {
        call(
            a,
            t,
            &format!("/api/procedures/{id}/complete"),
            json!({}),
            200,
        )
        .await;
    }
    let claim = call(
        a,
        t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":[3,extra["id"]]}),
        201,
    )
    .await;
    let mut u = usage(&balance(a, t, e).await, 15000, 0);
    u["claim_id"] = claim["id"].clone();
    call(a, t, RECORD, u, 200).await;
    (claim, extra)
}
#[tokio::test]
async fn categories_mixed_reserve_splits_require_exact_sum_and_yield_to_actual_payer_lines() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    call(&a, &t, CONFIG, configure(&p, json!([group()])), 200).await;
    let (claim, svc) = mixed(&a, &t, &e).await;
    let open = item(&a, &t, "MOCK", 100000).await;
    let s = balance(&a, &t, &e).await;
    assert_eq!(s["claims"][0]["mixed"], true);
    assert_eq!(s["categories"][0]["unpriced"], 1);
    let q = query(&s, json!([open["id"]]), true);
    let calc = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(calc["review_needed"], true);
    call(&a, &t, RELEASE, save(&q, &calc), 409).await;
    let split = json!({"patient_id":1,"enrollment_id":e["id"],"service_date":date_at(0),"claim_id":claim["id"],"digest":s["digest"],"lines":[
    {"procedure_id":3,"amount_cents":5000},{"procedure_id":svc["id"],"amount_cents":10000}],"source":"Private estimate split","confirm":true,"request_id":"category-split-testing-1"});
    let mut wrong = split.clone();
    wrong["lines"][0]["amount_cents"] = json!(5001);
    call(&a, &t, SPLIT, wrong, 422).await;
    let split_entry = call(&a, &t, SPLIT, split.clone(), 200).await;
    assert_eq!(call(&a, &t, SPLIT, split, 200).await, split_entry);
    let reserved = balance(&a, &t, &e).await;
    assert_eq!(reserved["claims"][0]["general_cents"], 5000);
    assert_eq!(reserved["categories"][0]["available_cents"], 65000);
    assert_eq!(reserved["available_cents"], 95000);
    submit(&a, &t, &claim).await;
    let base = format!("/api/claims/{}", claim["id"]);
    let paid = call(
        &a,
        &t,
        &format!("{base}/receive"),
        json!({"amount_cents":18000}),
        200,
    )
    .await;
    assert_eq!(balance(&a, &t, &e).await["categories"][0]["unknown"], 1);
    call(&a,&t,&format!("{base}/outcomes"),json!({"expected":paid,"revision":0,"lines":[
    {"procedure_id":3,"payment_cents":4000,"writeoff_cents":0,"deductible_cents":0},
    {"procedure_id":svc["id"],"payment_cents":14000,"writeoff_cents":0,"deductible_cents":0}],"note":"Fictional EOB"}),200).await;
    let final_s = balance(&a, &t, &e).await;
    assert_eq!(final_s["available_cents"], 96000);
    assert_eq!(final_s["categories"][0]["remaining_cents"], 61000);
    assert_eq!(final_s["categories"][0]["unpriced"], 0);
}
#[tokio::test]
async fn categories_changed_separate_maxima_require_rechecking_outside_general_usage_and_amounts_have_audit_history()
 {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    call(
        &a,
        &t,
        RECORD,
        usage(&balance(&a, &t, &e).await, 9000, 500),
        200,
    )
    .await;
    call(&a, &t, CONFIG, configure(&p, json!([group()])), 200).await;
    let b = balance(&a, &t, &e).await;
    assert_eq!(b["review_external"], 1);
    let q = query(&b, json!([3]), true);
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(r["review_needed"], true);
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    call(&a, &t, RECORD, usage(&b, 8200, 500), 200).await;
    let s = balance(&a, &t, &e).await;
    assert!(s["review_external"].is_null());
    let prev = call(&a, &t, OUTSIDE, record(&s, 800), 200).await;
    let next = call(
        &a,
        &t,
        OUTSIDE,
        record(&balance(&a, &t, &e).await, 700),
        200,
    )
    .await;
    assert_eq!(next["previous_id"], prev["id"]);
    let result = balance(&a, &t, &e).await;
    assert_eq!(result["categories"][0]["remaining_cents"], 74300);
    assert_eq!(result["remaining_cents"], 91800);
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn categories_reject_overlap_cross_patient_inputs_and_unauthorized_rewrites() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let valid = configure(&p, json!([group()]));
    let mut overlapping = group();
    overlapping["name"] = json!("Other");
    overlapping["matcher"] = json!({"kind":"range","from":"M","to":"Z"});
    call(
        &a,
        &t,
        CONFIG,
        configure(&p, json!([group(), overlapping])),
        422,
    )
    .await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    for who in [
        &desk,
        &demo_staff(&a, &t, "clinician").await,
        &demo_staff(&a, &t, "read_only").await,
    ] {
        call(&a, who, CONFIG, valid.clone(), 403).await;
    }
    let staff = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    call(&a, &staff, CONFIG, valid.clone(), 403).await;
    call(&a, &t, CONFIG, valid, 200).await;
    let receipt = record(&balance(&a, &t, &e).await, 500);
    call(&a, &staff, OUTSIDE, receipt.clone(), 403).await;
    let mut wrong = receipt.clone();
    wrong["patient_id"] = json!(4);
    call(&a, &t, OUTSIDE, wrong, 422).await;
    call(&a, &t, OUTSIDE, receipt, 200).await;
    let s = state(&a, &desk).await;
    assert_eq!(s["category_usage"], json!([]));
    assert_eq!(s["benefit_categories"], json!([]));
}
