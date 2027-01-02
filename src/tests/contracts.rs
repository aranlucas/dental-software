use super::benefits::{balance, plan};
use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open;
use super::projections::{PREVIEW, RELEASE, item, query, save};
use super::substitutions::{publish, rule, schedule, selection};
use super::*;
const CHECK: &str = "/api/benefits/contracts/check";
const SAVE: &str = "/api/benefits/contracts/save";
const K: &str = crate::benefits::contracts::VERSION;
fn period(allow: bool) -> Value {
    json!({"start":"2020-01-01","through":null,"include_substitutions":allow,"include_exclusions":allow,"include_zero_rate":allow,"include_limits":allow})
}
fn rows(plan: &Value, previous: &Value, v: Value) -> Value {
    json!({"plan_id":plan["id"],"expected_plan":plan,"previous_id":previous["id"],"periods":v})
}
async fn draft(a: &Router, t: &str, v: &Value) -> Value {
    let review = call(a, t, CHECK, v.clone(), 200).await;
    json!({"selection":v,"digest":review["digest"],"request_id":format!("contract-review-{}-{}",v["plan_id"],v["previous_id"]),"source":"Private contract clause","confirm":true})
}
async fn release(a: &Router, t: &str, v: &Value) -> Value {
    let request = draft(a, t, v).await;
    let event = call(a, t, SAVE, request.clone(), 200).await;
    assert_eq!(call(a, t, SAVE, request, 200).await, event);
    event
}
async fn review(a: &Router, t: &str, e: &Value, item: &Value) -> (Value, Value) {
    let q = query(&balance(a, t, e).await, json!([item["id"]]), true);
    let r = call(a, t, PREVIEW, q.clone(), 200).await;
    (q, r)
}
#[tokio::test]
async fn contracts_use_original_scheduled_fee_and_keep_patient_case_and_pass_consistent_without_a_posting()
 {
    let (a, t, db) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let p = schedule(&a, &t, &p).await;
    publish(&a, &t, &selection(&p, json!([rule("all", Some("ALT"))]))).await;
    let visit = item(&a, &t, "FIX", 20000).await;
    let before = state(&a, &t).await;
    let (base, estimate) = review(&a, &t, &e, &visit).await;
    assert_eq!(estimate["totals"]["patient_cents"], 16000);
    let v = rows(&p, &Value::Null, json!([period(false)]));
    let event = release(&a, &t, &v).await;
    call(&a, &t, RELEASE, save(&base, &estimate), 409).await;
    let (_, r) = review(&a, &t, &e, &visit).await;
    assert_eq!(r["lines"][0]["contract"]["status"], "alternate");
    assert_eq!(r["totals"]["reduction_cents"], 0);
    let current = release(&a, &t, &rows(&p, &event, json!([period(true)]))).await;
    let (q, r) = review(&a, &t, &e, &visit).await;
    let l = &r["lines"][0];
    assert_eq!(l["allowed_fee"]["allowed_cents"], 15000);
    assert_eq!(l["contract"]["original_allowed_cents"], 18000);
    assert_eq!(l["contract"]["reduction_cents"], 2000);
    assert_eq!(l["contract"]["status"], "applied");
    assert_eq!(l["insurance_cents"], 4000);
    assert_eq!(l["deductible_cents"], 10000);
    assert_eq!(r["totals"]["patient_cents"], 14000);
    assert_eq!(r["totals"]["reduction_cents"], 2000);
    assert_eq!(r["review_needed"], false);
    let manual=call(&a,&t,"/api/insurance/estimate",json!({"patient_id":1,"enrollment_id":e["id"],"expected_plan":p,"service_date":date_at(0),"procedure_ids":[visit["id"]],"annual_used_cents":0,"deductible_met_cents":0}),200).await;
    assert_eq!(manual["totals"], r["totals"]);
    let projection = call(&a, &t, RELEASE, save(&q, &r), 200).await;
    let print = json!({"projection_id":projection["id"],"patient_id":1,"digest":r["digest"]});
    let clean = call(&a, &t, "/api/benefits/copy", print.clone(), 200).await;
    assert_eq!(clean["reduction_cents"], 2000);
    assert_eq!(clean["lines"][0]["reduction_cents"], 2000);
    assert_eq!(clean["patient_cents"], 14000);
    let v = json!({"patient_id":1,"name":"Care","follow_up":date_at(1),"options":[{"name":"Option","estimate":{"source":"office","id":projection["id"],"revision":1},"lines":[{"procedure_id":visit["id"],"fee_cents":20000,"phase":1}]}]});
    let case = call(&a, &t, "/api/care/cases", v, 201).await;
    let (session,pass)=open(&a,&t,json!({"patient_id":1,"form_ids":[],"show_balance":false,"case_id":case["id"],"case_revision":1})).await;
    let option = &pass["treatment"]["options"][0];
    assert_eq!(option["insurance_cents"], 4000);
    assert_eq!(option["estimate"]["reduction_cents"], 2000);
    assert_eq!(option["estimate"]["patient_cents"], 14000);
    for hidden in [
        "Private contract clause",
        "schedule_version_id",
        "substitution",
        "include_zero_rate",
        "allowed_cents",
        "ALT",
    ] {
        assert!(!option.to_string().contains(hidden));
        assert!(!clean.to_string().contains(hidden));
    }
    let after = state(&a, &t).await;
    for k in [
        "insurance_plans",
        "claims",
        "ledger",
        "enrollments",
        "claim_outcomes",
    ] {
        assert_eq!(before[k], after[k]);
    }
    assert_eq!(
        after["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == visit["id"])
            .unwrap()["fee_cents"],
        20000
    );
    let retired = release(&a, &t, &rows(&p, &current, json!([]))).await;
    assert_eq!(retired["edition"], 3);
    call(&a, &t, "/api/benefits/copy", print, 409).await;
    assert!(act(&a, &session, json!({"action":"refresh"}), 200).await["treatment"].is_null());
    let c = db.lock().unwrap();
    let snap = insurance_verification::snapshot(&c, "eligibility", e["id"].as_i64().unwrap())
        .ok()
        .unwrap();
    assert_eq!(snap["plan"]["contract_version_id"], retired["id"]);
}
#[tokio::test]
async fn contracts_hold_missing_or_reassigned_prices_and_refresh_after_a_reviewed_assignment() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let v = rows(&p, &Value::Null, json!([period(false)]));
    call(&a, &t, CHECK, v, 422).await;
    let p = schedule(&a, &t, &p).await;
    let missing = item(&a, &t, "NODATE", 12345).await;
    let capped = item(&a, &t, "FIX", 15000).await;
    let zero = item(&a, &t, "FREE", 10000).await;
    let event = release(&a, &t, &rows(&p, &Value::Null, json!([period(false)]))).await;
    let (q, r) = review(&a, &t, &e, &missing).await;
    assert_eq!(r["review_needed"], true);
    assert_eq!(r["lines"][0]["contract"]["status"], "missing_fee");
    assert_eq!(r["totals"]["reduction_cents"], 0);
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    let (_, r) = review(&a, &t, &e, &capped).await;
    assert_eq!(r["lines"][0]["contract"]["status"], "no_difference");
    assert_eq!(r["totals"]["reduction_cents"], 0);
    let (_, r) = review(&a, &t, &e, &zero).await;
    assert_eq!(r["totals"]["reduction_cents"], 10000);
    assert_eq!(r["totals"]["patient_cents"], 0);
    assert_eq!(r["totals"]["deductible_cents"], 0);
    let fees=call(&a,&t,"/api/insurance/fee-schedules",json!({"purpose":"allowed","name":"New reductions","reason":"Updated terms","fees":[{"code":"FIX","cents":13000,"effective_from":"2020-01-01","effective_through":""}]}),200).await;
    let reassigned = call(
        &a,
        &t,
        "/api/insurance/fee-schedules/assign",
        json!({"plan_id":p["id"],"expected":p,"version_id":fees["id"],"reason":"Updated rates"}),
        200,
    )
    .await["after"]
        .clone();
    let (q, r) = review(&a, &t, &e, &capped).await;
    assert_eq!(r["review_needed"], true);
    assert_eq!(r["lines"][0]["contract"]["status"], "changed_schedule");
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    let reviewed = release(&a, &t, &rows(&reassigned, &event, json!([period(false)]))).await;
    assert_eq!(reviewed["schedule_version_id"], fees["id"]);
    let (_, r) = review(&a, &t, &e, &capped).await;
    assert_eq!(r["review_needed"], false);
    assert_eq!(r["totals"]["reduction_cents"], 2000);
    assert_eq!(r["totals"]["patient_cents"], 10600);
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn contracts_enforce_permissions_inclusive_dates_and_stale_approvals() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let p = schedule(&a, &t, &p).await;
    let x = item(&a, &t, "FIX", 23000).await;
    let mut day = period(false);
    day["start"] = date_at(0);
    day["through"] = date_at(0);
    let v = rows(&p, &Value::Null, json!([day]));
    let pending = draft(&a, &t, &v).await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let trainee = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    for who in [&desk, &reader, &trainee] {
        call(
            &a,
            who,
            CHECK,
            v.clone(),
            if who == &desk { 403 } else { 200 },
        )
        .await;
        call(&a, who, SAVE, pending.clone(), 403).await;
    }
    let mut bad_dates = day.clone();
    bad_dates["through"] = date_at(-1);
    let mut missing = day.clone();
    missing.as_object_mut().unwrap().remove("include_zero_rate");
    let mut extra = day.clone();
    extra["post_now"] = json!(true);
    for periods in [
        json!([bad_dates]),
        json!([day, period(false)]),
        json!([missing]),
        json!([extra]),
        json!(vec![day.clone(); 51]),
    ] {
        call(&a, &t, CHECK, rows(&p, &Value::Null, periods), 422).await;
    }
    call(
        &a,
        &t,
        "/api/benefit_contract_versions",
        pending.clone(),
        404,
    )
    .await;
    super::benefits::enroll(&a, &t, &p, 4, "SECOND").await;
    call(&a, &t, SAVE, pending, 409).await;
    let old = draft(&a, &t, &v).await;
    let first = release(&a, &t, &v).await;
    let mut duplicate = old;
    duplicate["request_id"] = json!("competing-publish-request");
    call(&a, &t, SAVE, duplicate, 409).await;
    assert_eq!(first["edition"], 1);
    for offset in [-1, 0, 1] {
        let calc=call(&a,&t,"/api/insurance/estimate",json!({"patient_id":1,"enrollment_id":e["id"],"expected_plan":p,"service_date":date_at(offset),"procedure_ids":[x["id"]],"annual_used_cents":0,"deductible_met_cents":0}),200).await;
        assert_eq!(
            calc["totals"]["reduction_cents"],
            if offset == 0 {
                json!(5000)
            } else {
                Value::Null
            }
        );
    }
    assert_eq!(state(&a, &reader).await[K].as_array().unwrap().len(), 1);
    assert_eq!(state(&a, &desk).await[K], json!([]));
}
#[tokio::test]
async fn contracts_keep_exclusions_zero_coverage_and_patient_overrides_distinct() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let p = schedule(&a, &t, &p).await;
    let x = item(&a, &t, "FIX", 23000).await;
    let event = release(&a, &t, &rows(&p, &Value::Null, json!([period(false)]))).await;
    let rates = json!({"scope":"enrollment","target_id":e["id"],"expected":e,"revision":0,"reason":"Fixture","rules":[{"label":"No coverage","matcher":{"kind":"all"},"priority":1,"percent":0,"effective_from":"2020-01-01","effective_through":""}]});
    call(&a, &t, "/api/insurance/benefits", rates, 200).await;
    let (_, r) = review(&a, &t, &e, &x).await;
    assert_eq!(r["totals"]["insurance_cents"], 0);
    assert_eq!(r["totals"]["patient_cents"], 23000);
    assert_eq!(r["lines"][0]["contract"]["status"], "zero_rate");
    let exclude = json!({"scope":"plan","target_id":p["id"],"expected":p,"revision":0,"reason":"Rule test","rules":[{"label":"Excluded","matcher":{"kind":"all"},"priority":1,"excluded":true,"effective_from":"2020-01-01","effective_through":""}]});
    call(&a, &t, "/api/insurance/exclusions", exclude, 200).await;
    assert_eq!(
        review(&a, &t, &e, &x).await.1["lines"][0]["contract"]["status"],
        "excluded"
    );
    let mut only = period(false);
    only["include_exclusions"] = json!(true);
    let next = release(&a, &t, &rows(&p, &event, json!([only]))).await;
    assert_eq!(
        review(&a, &t, &e, &x).await.1["lines"][0]["contract"]["status"],
        "zero_rate"
    );
    release(&a, &t, &rows(&p, &next, json!([period(true)]))).await;
    let (_, r) = review(&a, &t, &e, &x).await;
    assert_eq!(r["totals"]["insurance_cents"], 0);
    assert_eq!(r["totals"]["reduction_cents"], 5000);
    assert_eq!(r["totals"]["patient_cents"], 18000);
}
