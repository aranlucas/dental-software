use super::benefits::{CALENDAR, enroll, plan, terms};
use super::implants::state;
use super::limits::{SET, publish, sample};
use super::ortho::call;
use super::*;
const COMPARE: &str = "/api/payers/terms/compare";
const PREVIEW: &str = "/api/payers/terms/preview";
const COMMIT: &str = "/api/payers/terms/save";
const CATEGORIES: &str = "/api/benefits/categories";
const RATES: &str = "/api/insurance/benefits";
fn parts(a: &Value, b: &Value) -> Value {
    json!({"source_id":a["id"],"target_id":b["id"],"sections":["base","fees","rates","limits","calendar","categories","exclusions"],"reason":"Use updated plan booklet"})
}
async fn another(a: &Router, t: &str) -> Value {
    call(a,t,"/api/insurance_plans",json!({"carrier":"North Dental","plan_name":"Family group","annual_max_cents":200000,"deductible_cents":7500,"coverage_percent":70}),201).await
}
async fn prepare(a: &Router, t: &str, d: &Value, key: &str) -> Value {
    let v = call(a, t, PREVIEW, d.clone(), 200).await;
    json!({"draft":d,"stamp":v["stamp"],"acknowledge_clear":false,"confirm":true,"request_id":format!("term-transfer-{key}-confirm")})
}
fn sample_fee(x: &Value, y: &Value) -> Value {
    json!({"plan_ids":[x["id"],y["id"]],"sample":{"code":"DEMO-EXAM","tooth":"8","billed_cents":8000,"service_date":"2028-08-04"}})
}
fn rates(plan: &Value, scope: &str, cents: i64) -> Value {
    json!({"scope":scope,"target_id":plan["id"],"expected":plan,"revision":0,"reason":"Practice rules","rules":[{"label":"Exam","matcher":{"kind":"all"},"priority":1,"copay_cents":cents,"waive_deductible":true,"effective_from":"2024-01-01","effective_through":""}]})
}
async fn define(a: &Router, t: &str, x: &Value, e: &Value) {
    call(a, t, CALENDAR, terms(x), 200).await;
    call(a, t, SET, publish(x, json!([sample()])), 200).await;
    call(a, t, RATES, rates(x, "plan", 1500), 200).await;
    call(a, t, RATES, rates(e, "enrollment", 8299), 200).await;
    call(a,t,CATEGORIES,json!({"plan_id":x["id"],"expected_plan":x,"groups":[{"name":"Evaluation","period":"annual","separate":false,"matcher":{"kind":"codes","codes":["DEMO-EXAM"]},"individual_cents":55000,"family_cents":77000}],"source":"Example practice","confirm":true,"request_id":"example-rule-for-transfer"}),200).await;
    let rule = json!({"label":"Tooth excluded","matcher":{"kind":"all"},"teeth":["8"],"priority":1,"excluded":true,"effective_from":"2020-01-01","effective_through":""});
    call(a,t,"/api/insurance/exclusions",json!({"scope":"plan","target_id":x["id"],"revision":0,"rules":[rule],"expected":x,"reason":"Specific tooth example"}),200).await;
}
#[tokio::test]
async fn plan_terms_transfer_six_sections_excluding_personal_rules_and_old_claims() {
    let (a, t, _) = demo_with_admin().await;
    let (x, e) = plan(&a, &t).await;
    let y = another(&a, &t).await;
    let member = enroll(&a, &t, &y, 4, "PROTECTED-ALTERNATE").await;
    define(&a, &t, &x, &e).await;
    let before = state(&a, &t).await;
    let view = call(&a, &t, COMPARE, sample_fee(&x, &y), 200).await;
    let sample = &view["plans"][0]["sample"];
    assert_eq!(sample["rate"]["rule"]["copay_cents"], 1500);
    assert_eq!(sample["exclusion"]["excluded"], true);
    assert_eq!(sample["categories"][0]["name"], "Evaluation");
    assert_eq!(sample["limits"][0]["label"], "Covered exams");
    assert!(!view.to_string().contains("PROTECTED-ALTERNATE"));
    assert!(!view.to_string().contains("\"copay_cents\":8299"));
    let d = parts(&x, &y);
    let req = prepare(&a, &t, &d, "edition").await;
    let st = state(&a, &t).await;
    assert_eq!(st["benefit_calendars"], before["benefit_calendars"]);
    let saved = call(&a, &t, COMMIT, req.clone(), 201).await;
    assert_eq!(saved["sections"].as_array().unwrap().len(), 6);
    assert_eq!(saved["patients"], 1);
    assert_eq!(call(&a, &t, COMMIT, req, 200).await, saved);
    let after = state(&a, &t).await;
    assert_eq!(after["enrollments"][1], member);
    assert_eq!(after["insurance_plans"][0], x);
    assert_eq!(after["insurance_plans"][1]["carrier"], "North Dental");
    assert_eq!(after["insurance_plans"][1]["coverage_percent"], 80);
    assert_eq!(
        after["insurance_benefit_versions"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    for key in [
        "enrollments",
        "procedures",
        "ledger",
        "claims",
        "benefit_usage",
        "exchange_profiles",
    ] {
        assert_eq!(before[key], after[key]);
    }
    let view = call(&a, &t, COMPARE, sample_fee(&x, &y), 200).await;
    assert_eq!(view["plans"][0]["terms"], view["plans"][1]["terms"]);
    assert_ne!(view["plans"][0]["versions"], view["plans"][1]["versions"]);
    call(&a, &t, PREVIEW, d, 422).await;
}
#[tokio::test]
async fn plan_terms_copy_allowed_fee_and_restore_from_plan_defaults_with_specific_confirmation() {
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = plan(&a, &t).await;
    let y = another(&a, &t).await;
    let third = another(&a, &t).await;
    let version=call(&a,&t,"/api/insurance/fee-schedules",json!({"purpose":"allowed","name":"Negotiated","reason":"Booklet","fees":[{"code":"DEMO-EXAM","cents":6890,"effective_from":"2022-01-01","effective_through":"2028-08-04"}]}),200).await;
    call(
        &a,
        &t,
        "/api/insurance/fee-schedules/assign",
        json!({"plan_id":x["id"],"expected":x,"version_id":version["id"],"reason":"Booklet"}),
        200,
    )
    .await;
    call(&a, &t, RATES, rates(&y, "plan", 1500), 200).await;
    let mut d = parts(&x, &y);
    d["sections"] = json!(["fees"]);
    let req = prepare(&a, &t, &d, "fees").await;
    call(&a, &t, COMMIT, req, 201).await;
    let mut arg = sample_fee(&x, &y);
    let compare = call(&a, &t, COMPARE, arg.clone(), 200).await;
    assert_eq!(compare["plans"][1]["sample"]["allowed_cents"], 6890);
    assert_eq!(
        compare["plans"][1]["sample"]["rate"]["rule"]["copay_cents"],
        1500
    );
    arg["sample"]["service_date"] = json!("2028-08-05");
    let after = call(&a, &t, COMPARE, arg, 200).await;
    assert_eq!(after["plans"][1]["sample"]["allowed_cents"], 8000);
    let mut change = prepare(&a, &t, &parts(&third, &y), "default").await;
    call(&a, &t, COMMIT, change.clone(), 422).await;
    change["acknowledge_clear"] = json!(true);
    call(&a, &t, COMMIT, change, 201).await;
    let result = state(&a, &t).await;
    assert_eq!(
        result["fee_schedule_assignments"].as_array().unwrap().len(),
        3
    );
    assert_eq!(result["fee_schedule_versions"].as_array().unwrap().len(), 1);
    assert!(result["insurance_plans"][1]["fee_schedule_version_id"].is_null());
    assert_eq!(result["insurance_benefit_versions"][1]["revision"], 2);
    assert_eq!(result["insurance_benefit_versions"][1]["rules"], json!([]));
}
#[tokio::test]
async fn plan_terms_edit_shared_plan_preserves_submitted_claim_and_invalidates_concurrent_copy() {
    let (a, t, _) = demo_with_admin().await;
    let (x, e) = plan(&a, &t).await;
    let y = another(&a, &t).await;
    let claim = super::benefits::draft(&a, &t, &e).await;
    super::benefits::submit(&a, &t, &claim).await;
    let before = state(&a, &t).await;
    let pending = prepare(&a, &t, &parts(&x, &y), "stale").await;
    let d = json!({"target_id":x["id"],"base":{"coverage_percent":30,"deductible_cents":1800,"annual_max_cents":99000},"reason":"Updated policy"});
    let req = prepare(&a, &t, &d, "edit").await;
    let complete = call(&a, &t, COMMIT, req, 201).await;
    assert_eq!(complete["claims"], 1);
    assert_eq!(complete["sections"], json!(["base"]));
    call(&a, &t, COMMIT, pending, 409).await;
    let current = state(&a, &t).await;
    for k in ["claims", "procedures", "enrollments", "ledger"] {
        assert_eq!(current[k], before[k]);
    }
    assert_eq!(current["insurance_plans"][0]["coverage_percent"], 30);
    assert_eq!(current["insurance_plans"][1], y);
}
#[tokio::test]
async fn plan_terms_require_permissions_reject_direct_record_creation_and_match_the_reviewed_scope()
{
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = plan(&a, &t).await;
    let y = another(&a, &t).await;
    let d = parts(&x, &y);
    let cmp = sample_fee(&x, &y);
    let save = prepare(&a, &t, &d, "permissions").await;
    let bill = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    call(&a, &bill, PREVIEW, d.clone(), 403).await;
    call(&a, &bill, COMMIT, save.clone(), 403).await;
    call(&a, &bill, COMPARE, cmp.clone(), 200).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let who = demo_staff(&a, &t, role).await;
        call(
            &a,
            &who,
            COMPARE,
            cmp.clone(),
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &who, PREVIEW, d.clone(), 403).await;
        call(&a, &who, COMMIT, save.clone(), 403).await;
    }
    call(&a, &t, "/api/plan_term_changes", d.clone(), 404).await;
    call(&a, &t, COMPARE, json!({"plan_ids":[x["id"],x["id"]]}), 422).await;
    let mut dup = d.clone();
    for invalid in [
        json!([]),
        json!(["rates", "rates"]),
        json!(["claims"]),
        json!(["personal"]),
        json!(["routing"]),
    ] {
        dup["sections"] = invalid;
        call(&a, &t, PREVIEW, dup.clone(), 422).await;
    }
    let mut bad = save;
    bad["draft"]["target_id"] = x["id"].clone();
    call(&a, &t, COMMIT, bad, 422).await;
    let trial = json!({"target_id":x["id"],"base":{"annual_max_cents":1,"coverage_percent":101,"deductible_cents":0},"reason":"Invalid"});
    call(&a, &t, PREVIEW, trial, 422).await;
}
#[tokio::test]
async fn plan_terms_abort_after_source_rule_change_or_new_member_and_guard_classification() {
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = plan(&a, &t).await;
    let y = another(&a, &t).await;
    let medical = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Example medical","plan_name":"Medical group","is_medical":true}),
        201,
    )
    .await;
    call(&a, &t, PREVIEW, parts(&medical, &x), 422).await;
    let mut malformed = sample_fee(&x, &y);
    malformed["sample"]["tooth"] = json!("205");
    call(&a, &t, COMPARE, malformed, 422).await;
    let mut d = parts(&x, &y);
    d["sections"] = json!(["base", "rates"]);
    let stale = prepare(&a, &t, &d, "rule-edit").await;
    call(&a, &t, RATES, rates(&x, "plan", 1350), 200).await;
    call(&a, &t, COMMIT, stale, 409).await;
    let stale = prepare(&a, &t, &d, "added-person").await;
    enroll(&a, &t, &y, 4, "NEW-ENROLLMENT").await;
    call(&a, &t, COMMIT, stale, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["plan_term_changes"], json!([]));
    assert_eq!(s["insurance_plans"][1], y);
    assert_eq!(s["insurance_benefit_versions"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn plan_terms_rollback_all_tables_if_final_receipt_cannot_be_recorded() {
    let (a, t, db) = demo_with_admin().await;
    let (x, e) = plan(&a, &t).await;
    let y = another(&a, &t).await;
    define(&a, &t, &x, &e).await;
    let change = prepare(&a, &t, &parts(&x, &y), "fail").await;
    let before = state(&a, &t).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_receipt BEFORE INSERT ON records WHEN NEW.kind='plan_term_changes' BEGIN SELECT RAISE(ABORT,'test rollback'); END;").unwrap();
    call(&a, &t, COMMIT, change.clone(), 500).await;
    let after = state(&a, &t).await;
    for k in [
        "insurance_plans",
        "insurance_benefit_versions",
        "insurance_exclusion_versions",
        "benefit_limit_editions",
        "benefit_categories",
        "benefit_calendars",
        "plan_term_changes",
    ] {
        assert_eq!(before[k], after[k], "{k}");
    }
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_receipt;")
        .unwrap();
    call(&a, &t, COMMIT, change, 201).await;
}
#[tokio::test]
async fn plan_terms_copy_substitutions_separately_or_with_their_fee_table_and_report_missing_prices()
 {
    use super::substitutions::{publish, rule, schedule, selection};
    let (a, t, _) = demo_with_admin().await;
    let (x, _) = plan(&a, &t).await;
    let x = schedule(&a, &t, &x).await;
    let y = another(&a, &t).await;
    let r = selection(
        &x,
        json!([rule("molar", Some("ALT")), rule("second_molar", None)]),
    );
    let original = publish(&a, &t, &r).await;
    let mut q = sample_fee(&x, &y);
    q["sample"]["code"] = json!("FIX");
    q["sample"]["billed_cents"] = json!(22000);
    q["sample"]["tooth"] = json!("3");
    let shown = call(&a, &t, COMPARE, q.clone(), 200).await;
    let left = &shown["plans"][0];
    assert_eq!(left["sample"]["allowed_cents"], 15000);
    assert_eq!(left["sample"]["substitution"]["original_cents"], 18000);
    assert_eq!(left["fee_gaps"], json!([]));
    assert_eq!(shown["plans"][1]["sample"]["allowed_cents"], 22000);
    q["sample"]["tooth"] = json!("a");
    assert_eq!(
        call(&a, &t, COMPARE, q.clone(), 200).await["plans"][0]["sample"]["allowed_cents"],
        18000
    );
    let mut d = parts(&x, &y);
    d["sections"] = json!(["substitutions"]);
    let warn = call(&a, &t, PREVIEW, d.clone(), 200).await;
    assert_eq!(
        warn["fee_gaps"],
        json!([{"code":"FIX","area":"molar","substitute":"ALT","missing_from":"2020-01-01"}])
    );
    let delayed = prepare(&a, &t, &d, "only").await;
    d = parts(&x, &y);
    d["sections"]
        .as_array_mut()
        .unwrap()
        .push(json!("substitutions"));
    assert_eq!(
        call(&a, &t, PREVIEW, d.clone(), 200).await["fee_gaps"],
        json!([])
    );
    let req = prepare(&a, &t, &d, "all").await;
    let change = call(&a, &t, COMMIT, req, 201).await;
    assert_eq!(change["sections"], json!(["base", "fees", "substitutions"]));
    // The later publication already supplied every requested term.
    let stale = call(&a, &t, COMMIT, delayed, 422).await;
    assert_eq!(
        stale["error"],
        "The selected plan terms are already the same."
    );
    let s = state(&a, &t).await;
    let copied = &s["benefit_substitution_versions"][1];
    assert_eq!(copied["plan_id"], y["id"]);
    assert_eq!(copied["copied_from"]["version_id"], original["id"]);
    assert_eq!(copied["schedule_version_id"], x["fee_schedule_version_id"]);
    assert_eq!(copied["rules"], original["rules"]);
    assert_eq!(copied["edition"], 1);
    q["sample"]["tooth"] = json!("30");
    let shown = call(&a, &t, COMPARE, q.clone(), 200).await;
    assert_eq!(shown["plans"][1]["sample"]["allowed_cents"], 15000);
    let mut remove = selection(&x, json!([]));
    remove["previous_id"] = original["id"].clone();
    publish(&a, &t, &remove).await;
    assert_eq!(
        call(&a, &t, COMPARE, q, 200).await["plans"][1]["sample"]["allowed_cents"],
        15000
    );
    let mut req = prepare(&a, &t, &d, "clear").await;
    call(&a, &t, COMMIT, req.clone(), 422).await;
    req["acknowledge_clear"] = json!(true);
    call(&a, &t, COMMIT, req, 201).await;
    let s = state(&a, &t).await;
    let cleared = &s["benefit_substitution_versions"][3];
    assert_eq!(cleared["previous_id"], copied["id"]);
    assert_eq!(cleared["rules"], json!([]));
    assert_eq!(cleared["edition"], 2);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn plan_terms_substitution_price_gaps_use_inclusive_intervals_even_for_a_free_or_ending_fee()
{
    use super::substitutions::{rule, selection};
    let (a, t, _) = demo_with_admin().await;
    let (p, _) = plan(&a, &t).await;
    let schedule=call(&a,&t,"/api/insurance/fee-schedules",json!({"purpose":"allowed","name":"Two fee ranges","reason":"Fixture","fees":[
        {"code":"ALT","cents":0,"effective_from":"2028-01-01","effective_through":"2028-02-28"},
        {"code":"ALT","cents":10000,"effective_from":"2028-02-29","effective_through":"2028-04-30"},
        {"code":"ALT","cents":20000,"effective_from":"2028-05-02","effective_through":""}
    ]}),200).await;
    let x=call(&a,&t,"/api/insurance/fee-schedules/assign",json!({"plan_id":p["id"],"expected":p,"version_id":schedule["id"],"reason":"Example handbook"}),200).await["after"].clone();
    let mut q = selection(&x, json!([rule("all", Some("ALT")), rule("molar", None)]));
    q["sample"] = Value::Null;
    q["rules"][0]["effective_from"] = json!("2028-01-01");
    for (end, gap) in [
        (json!("2028-02-29"), Value::Null),
        (json!("2028-04-30"), Value::Null),
        (json!("2028-05-01"), json!("2028-05-01")),
        (Value::Null, json!("2028-05-01")),
    ] {
        q["rules"][0]["effective_through"] = end;
        let r = call(&a, &t, "/api/benefits/substitutions/check", q.clone(), 200).await;
        assert_eq!(r["fee_gaps"][0]["missing_from"], gap);
        assert_eq!(
            r["fee_gaps"].as_array().unwrap().len(),
            usize::from(!gap.is_null())
        );
    }
}
