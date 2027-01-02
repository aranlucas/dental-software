use super::benefits::{balance, plan};
use super::implants::state;
use super::ortho::{call, date_at};
use super::projections::{PREVIEW, RELEASE, query, save};
use super::*;
const CHECK: &str = "/api/benefits/substitutions/check";
const SAVE: &str = "/api/benefits/substitutions/save";
const K: &str = crate::benefits::substitutions::VERSION;
const ESTIMATE: &str = "/api/insurance/estimate";
pub(super) async fn schedule(a: &Router, t: &str, p: &Value) -> Value {
    let rows:Vec<Value>=[("FIX",18000),("ORIG",17000),("ALT",15000),("LOW",10500),("FREE",0),("ABOVE",24000)]
       .into_iter().map(|(code,cents)|json!({"code":code,"cents":cents,"effective_from":"2020-01-01","effective_through":""})).collect();
    let version=call(a,t,"/api/insurance/fee-schedules",json!({"purpose":"allowed","name":"Alternate test prices","reason":"Fictional list","fees":rows}),200).await;
    call(a,t,"/api/insurance/fee-schedules/assign",json!({"plan_id":p["id"],"expected":p,"version_id":version["id"],"reason":"Fictional contract"}),200).await["after"].clone()
}
pub(super) fn rule(area: &str, sub: Option<&str>) -> Value {
    json!({"code":"fix","area":area,"substitute":sub,"effective_from":"2020-01-01","effective_through":null})
}
pub(super) fn selection(p: &Value, rules: Value) -> Value {
    json!({"plan_id":p["id"],"expected_plan":p,"previous_id":null,"rules":rules,
        "sample":{"billed_cents":20000,"service_date":date_at(0),"code":"FIX","tooth":"2"}})
}
async fn draft(a: &Router, t: &str, input: &Value) -> Value {
    let view = call(a, t, CHECK, input.clone(), 200).await;
    json!({"selection":input,"digest":view["digest"],"source":"Private plan memo","request_id":format!("substitution-rules-{}-{}",input["plan_id"],input["previous_id"]),"confirm":true})
}
pub(super) async fn publish(a: &Router, t: &str, input: &Value) -> Value {
    let v = draft(a, t, input).await;
    let saved = call(a, t, SAVE, v.clone(), 200).await;
    assert_eq!(saved, call(a, t, SAVE, v, 200).await);
    saved
}
async fn item(a: &Router, t: &str) -> Value {
    call(a,t,"/api/procedures",json!({"patient_id":1,"code":"FIX","description":"Fictional service","tooth":"2","fee_cents":20000}),201).await
}
#[tokio::test]
async fn substitutions_choose_most_specific_inclusive_tooth_group_without_chaining_or_raising_fees()
{
    let (a, t, _) = demo_with_admin().await;
    let (p, _) = plan(&a, &t).await;
    let p = schedule(&a, &t, &p).await;
    let mut second = rule("second_molar", None);
    second["effective_through"] = date_at(0);
    second["effective_from"] = date_at(0);
    let mut chain = rule("all", Some("FREE"));
    chain["code"] = json!("ALT");
    let mut input = selection(
        &p,
        json!([
            second,
            rule("posterior", Some("alt")),
            rule("all", Some("ORIG")),
            rule("molar", Some("LOW")),
            chain
        ]),
    );
    for (tooth, area, expected) in [
        ("2", "second_molar", 18000),
        ("A", "second_molar", 18000),
        ("31", "second_molar", 18000),
        ("j", "second_molar", 18000),
        ("18", "second_molar", 18000),
        ("L", "molar", 10500),
        ("3", "molar", 10500),
        ("32", "molar", 10500),
        ("29", "posterior", 15000),
        ("4", "posterior", 15000),
        ("11", "all", 17000),
        ("H", "all", 17000),
        ("", "all", 17000),
        ("AS", "all", 17000),
        ("52", "all", 17000),
    ] {
        input["sample"]["tooth"] = json!(tooth);
        let r = call(&a, &t, CHECK, input.clone(), 200).await;
        let s = &r["sample"];
        assert_eq!(s["current"]["allowed_cents"], 18000);
        assert_eq!(s["proposed"]["allowed_cents"], expected, "{tooth}");
        assert_eq!(s["proposed"]["substitution"]["rule"]["area"], area);
        assert_eq!(
            s["proposed"]["substitution"]["reduction_cents"],
            18000 - expected
        );
    }
    input["sample"]["tooth"] = json!("2");
    for day in [-1, 1] {
        input["sample"]["service_date"] = date_at(day);
        assert_eq!(
            call(&a, &t, CHECK, input.clone(), 200).await["sample"]["proposed"]["allowed_cents"],
            10500
        );
    }
    for (code, expected, kind) in [
        ("ABOVE", 18000, "no_reduction"),
        ("FREE", 0, "applied"),
        ("OTHER", 18000, "missing"),
    ] {
        input["rules"] = json!([rule("all", Some(code))]);
        let s = call(&a, &t, CHECK, input.clone(), 200).await;
        assert_eq!(s["sample"]["proposed"]["allowed_cents"], expected);
        assert_eq!(s["sample"]["proposed"]["substitution"]["outcome"], kind);
    }
    input["sample"]["billed_cents"] = json!(10000);
    input["rules"] = json!([rule("all", Some("ALT"))]);
    let s = call(&a, &t, CHECK, input, 200).await;
    assert_eq!(s["sample"]["proposed"]["allowed_cents"], 10000);
    assert_eq!(
        s["sample"]["proposed"]["substitution"]["outcome"],
        "no_reduction"
    );
    assert_eq!(state(&a, &t).await[K], json!([]));
}
#[tokio::test]
async fn substitutions_update_verification_and_release_without_modifying_ledger_or_chart() {
    let (a, t, db) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let p = schedule(&a, &t, &p).await;
    let x = item(&a, &t).await;
    let prior = state(&a, &t).await;
    let b = balance(&a, &t, &e).await;
    let q = query(&b, json!([x["id"]]), true);
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(r["totals"]["insurance_cents"], 6400);
    let bill = demo_staff(&a, &t, "billing").await;
    let mut data = selection(&p, json!([rule("posterior", Some("ALT"))]));
    let v = publish(&a, &bill, &data).await;
    assert_eq!(v["rules"][0]["code"], "FIX");
    assert_eq!(v["edition"], 1);
    assert_eq!(v["schedule_version_id"], p["fee_schedule_version_id"]);
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    call(&a, &t, PREVIEW, q, 409).await;
    let b = balance(&a, &t, &e).await;
    assert_eq!(b["substitution_version_id"], v["id"]);
    let q = query(&b, json!([x["id"]]), true);
    let r = call(&a, &bill, PREVIEW, q.clone(), 200).await;
    let l = &r["lines"][0];
    assert_eq!(l["fee_cents"], 20000);
    assert_eq!(l["code"], "FIX");
    assert_eq!(l["allowed_fee"]["allowed_cents"], 15000);
    assert_eq!(l["allowed_fee"]["substitution"]["version_id"], v["id"]);
    assert_eq!(l["deductible_cents"], 10000);
    assert_eq!(l["insurance_cents"], 4000);
    assert_eq!(l["patient_cents"], 16000);
    let released = call(&a, &bill, RELEASE, save(&q, &r), 200).await;
    let copy = json!({"patient_id":1,"projection_id":released["id"],"digest":r["digest"]});
    let patient_copy = call(&a, &bill, "/api/benefits/copy", copy.clone(), 200).await;
    for field in ["ALT", "substitution", "Private plan memo", "allowed_fee"] {
        assert!(!patient_copy.to_string().contains(field));
    }
    let manual = json!({"patient_id":1,"enrollment_id":e["id"],"service_date":date_at(0),"procedure_ids":[x["id"]],"annual_used_cents":0,"deductible_met_cents":0,"expected_plan":p});
    assert_eq!(
        call(&a, &bill, ESTIMATE, manual.clone(), 200).await["lines"][0]["insurance_cents"],
        4000
    );
    data["previous_id"] = v["id"].clone();
    data["rules"] = json!([]);
    let retired = publish(&a, &t, &data).await;
    assert_eq!(retired["edition"], 2);
    assert_eq!(
        call(&a, &bill, ESTIMATE, manual, 200).await["lines"][0]["insurance_cents"],
        6400
    );
    call(&a, &bill, "/api/benefits/copy", copy, 409).await;
    let after = state(&a, &t).await;
    for k in [
        "patients",
        "insurance_plans",
        "enrollments",
        "claims",
        "ledger",
        "procedures",
    ] {
        assert_eq!(prior[k], after[k]);
    }
    assert_eq!(after[K].as_array().unwrap().len(), 2);
    assert_eq!(state(&a, &bill).await["current_projection_ids"], json!([]));
    let c = db.lock().unwrap();
    for (scope, id) in [("benefits", &p["id"]), ("eligibility", &e["id"])] {
        let s = insurance_verification::snapshot(&c, scope, id.as_i64().unwrap())
            .ok()
            .unwrap();
        let plan = if scope == "benefits" { &s } else { &s["plan"] };
        assert_eq!(plan["substitution_version_id"], retired["id"]);
    }
}
#[tokio::test]
async fn substitutions_block_unresolved_fees_and_stale_malformed_or_unauthorized_editors() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let x = item(&a, &t).await;
    let data = selection(&p, json!([rule("all", Some("ALT"))]));
    let d = draft(&a, &t, &data).await;
    let read = demo_staff(&a, &t, "read_only").await;
    let staff = demo_staff(&a, &t, "receptionist").await;
    let trainee = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    call(&a, &staff, CHECK, data.clone(), 403).await;
    for user in [&read, &trainee] {
        assert_eq!(
            call(&a, user, CHECK, data.clone(), 200).await["sample"]["proposed"]["substitution"]["outcome"],
            "missing"
        );
        call(&a, user, SAVE, d.clone(), 403).await;
    }
    for (field, value) in [
        ("area", json!("first")),
        ("substitute", json!("Fix")),
        ("substitute", json!("")),
        ("effective_from", json!("2020-1-01")),
        ("effective_through", json!("2019-12-31")),
        ("extra", json!(1)),
    ] {
        let mut invalid = data.clone();
        invalid["rules"][0][field] = value;
        call(&a, &t, CHECK, invalid, 422).await;
    }
    let mut omit = data.clone();
    omit["rules"][0]
        .as_object_mut()
        .unwrap()
        .remove("substitute");
    call(&a, &t, CHECK, omit, 422).await;
    let mut duplicate = data.clone();
    duplicate["rules"][0]["effective_through"] = date_at(0);
    let mut same = rule("all", None);
    same["effective_from"] = date_at(0);
    duplicate["rules"].as_array_mut().unwrap().push(same);
    call(&a, &t, CHECK, duplicate, 422).await;
    let mut many = data.clone();
    many["rules"] = json!(vec![rule("all", None); 201]);
    call(&a, &t, CHECK, many, 422).await;
    let mut malformed = data.clone();
    malformed["sample"]["tooth"] = json!("00");
    call(&a, &t, CHECK, malformed, 422).await;
    let mut changed = d.clone();
    changed["selection"]["sample"]["billed_cents"] = json!(101);
    call(&a, &t, SAVE, changed, 409).await;
    let mut missing = d.clone();
    missing["source"] = json!(" ");
    call(&a, &t, SAVE, missing, 422).await;
    let first = call(&a, &t, SAVE, d.clone(), 200).await;
    let mut stale = d;
    stale["request_id"] = json!("stale-request-second-editor");
    call(&a, &t, SAVE, stale, 409).await;
    let mut no_change = data.clone();
    no_change["previous_id"] = first["id"].clone();
    call(&a, &t, SAVE, draft(&a, &t, &no_change).await, 422).await;
    let mut new = no_change;
    new["rules"] = json!([]);
    let res = draft(&a, &t, &new).await;
    assert_eq!(state(&a, &read).await[K].as_array().unwrap().len(), 1);
    assert!(
        !state(&a, &staff)
            .await
            .to_string()
            .contains("Private plan memo")
    );
    let q = query(&balance(&a, &t, &e).await, json!([x["id"]]), true);
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(r["review_needed"], true);
    assert_eq!(r["lines"][0]["allowed_fee"]["allowed_cents"], 20000);
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    schedule(&a, &t, &p).await;
    call(&a, &t, SAVE, res, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s[K].as_array().unwrap().len(), 1);
    assert_eq!(s["ledger"], json!([]));
    assert_eq!(s["office_projections"], json!([]));
}
#[tokio::test]
async fn substitutions_limit_secondary_basic_to_the_lower_allowance_and_respect_manual_overrides() {
    let (a, t, _) = demo_with_admin().await;
    let (primary, first) = plan(&a, &t).await;
    let other=call(&a,&t,"/api/insurance_plans",json!({"carrier":"Second","plan_name":"Alternative","annual_max_cents":120000,"deductible_cents":0,"coverage_percent":90}),201).await;
    let other = schedule(&a, &t, &other).await;
    let second=call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":other["id"],"subscriber_name":"Alex Rivera","subscriber_id":"SECOND","relationship":"self","effective_date":"2020-01-01","priority":20}),201).await;
    publish(
        &a,
        &t,
        &selection(&other, json!([rule("molar", Some("ALT"))])),
    )
    .await;
    let p = item(&a, &t).await;
    let mut q = json!({"patient_id":1,"service_date":date_at(0),"procedure_ids":[p["id"]],"coverages":[
      {"enrollment_id":first["id"],"expected":first,"expected_plan":primary,"annual_used_cents":0,"deductible_met_cents":0,"rule":"standard","allowed_fees":[],"outcomes":[]},
      {"enrollment_id":second["id"],"expected":second,"expected_plan":other,"annual_used_cents":0,"deductible_met_cents":0,"rule":"basic","allowed_fees":[],"outcomes":[]}]});
    const ROUTE: &str = "/api/insurance/coordinated-estimate";
    let r = call(&a, &t, ROUTE, q.clone(), 200).await;
    assert_eq!(
        r["coverage_results"][0]["lines"][0]["insurance_cents"],
        8000
    );
    let line = &r["coverage_results"][1]["lines"][0];
    assert_eq!(line["insurance_cents"], 7000);
    assert_eq!(line["coordination"]["allowed_cents"], 15000);
    assert_eq!(line["coordination"]["ceiling_cents"], 7000);
    assert_eq!(r["totals"]["remaining_cents"], 5000);
    q["coverages"][1]["allowed_fees"] = json!([{"procedure_id":p["id"],"cents":17000}]);
    let r = call(&a, &t, ROUTE, q, 200).await;
    let line = &r["coverage_results"][1]["lines"][0];
    assert_eq!(line["insurance_cents"], 9000);
    assert_eq!(line["allowed_fee"]["substitution"]["outcome"], "manual");
    assert_eq!(line["coordination"]["allowed_cents"], 17000);
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
async fn practice_rules(a: &Router, t: &str, input: &Value, key: &str) -> Value {
    let view = call(a, t, CHECK, input.clone(), 200).await;
    json!({"selection":input,"digest":view["digest"],"source":"Office policy","request_id":format!("shared-alternates-{key}"),"confirm":true})
}
#[tokio::test]
async fn shared_substitutions_use_only_selected_plans_and_prefer_even_a_broader_plan_exception() {
    let (a, t, db) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let p = schedule(&a, &t, &p).await;
    let y=call(&a,&t,"/api/insurance_plans",json!({"carrier":"Other carrier","plan_name":"Y dental","annual_max_cents":50000,"deductible_cents":0,"coverage_percent":75}),201).await;
    let x = item(&a, &t).await;
    let before = balance(&a, &t, &e).await;
    let mut input = json!({"scope":"practice","previous_id":null,"plan_ids":[p["id"]],"rules":[rule("second_molar",Some("LOW"))]});
    let d = practice_rules(&a, &t, &input, "first").await;
    let first = call(&a, &t, SAVE, d.clone(), 200).await;
    assert_eq!(call(&a, &t, SAVE, d, 200).await, first);
    assert_eq!(first["affected"], json!([p["id"]]));
    assert_eq!(first["impact"][0]["gap_count"], 0);
    assert_eq!(first["impact"][0]["status"], "add");
    let updated = balance(&a, &t, &e).await;
    assert_ne!(updated["digest"], before["digest"]);
    assert_eq!(updated["shared_substitution_id"], first["id"]);
    let q = query(&updated, json!([x["id"]]), true);
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    let price = &r["lines"][0]["allowed_fee"];
    assert_eq!(price["allowed_cents"], 10500);
    assert_eq!(price["substitution"]["scope"], "practice");
    let sample = json!({"plan_ids":[p["id"],y["id"]],"sample":{"code":"FIX","service_date":date_at(0),"tooth":"2","billed_cents":20000}});
    let cmp = call(&a, &t, "/api/payers/terms/compare", sample.clone(), 200).await;
    assert_eq!(cmp["plans"][0]["shared_substitutions"]["id"], first["id"]);
    assert_eq!(cmp["plans"][1]["shared_substitutions"], Value::Null);
    assert_eq!(cmp["plans"][1]["sample"]["substitution"], Value::Null);
    assert!(!cmp.to_string().contains("Office policy"));
    input["previous_id"] = first["id"].clone();
    input["plan_ids"] = json!([p["id"], y["id"]]);
    let second = call(
        &a,
        &t,
        SAVE,
        practice_rules(&a, &t, &input, "second").await,
        200,
    )
    .await;
    assert_eq!(second["affected"], json!([y["id"]]));
    assert_eq!(second["impact"][0]["status"], "unchanged");
    assert_eq!(second["impact"][1]["gap_count"], 1);
    assert_eq!(balance(&a, &t, &e).await["digest"], updated["digest"]);
    assert_eq!(call(&a, &t, PREVIEW, q.clone(), 200).await, r);
    let current = selection(&p, json!([rule("all", None)]));
    let view = call(&a, &t, CHECK, current.clone(), 200).await;
    assert_eq!(view["sample"]["current"]["allowed_cents"], 10500);
    assert_eq!(view["sample"]["proposed"]["allowed_cents"], 18000);
    let v = publish(&a, &t, &current).await;
    assert_eq!(v["shared_id"], first["id"]);
    let shown = call(&a, &t, "/api/payers/terms/compare", sample.clone(), 200).await;
    assert_eq!(shown["plans"][0]["sample"]["allowed_cents"], 18000);
    assert_eq!(shown["plans"][0]["sample"]["substitution"]["scope"], "plan");
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    let mut retire = selection(&p, json!([]));
    retire["previous_id"] = v["id"].clone();
    publish(&a, &t, &retire).await;
    assert_eq!(
        call(&a, &t, "/api/payers/terms/compare", sample.clone(), 200).await["plans"][0]["sample"]
            ["allowed_cents"],
        10500
    );
    input["previous_id"] = second["id"].clone();
    input["plan_ids"] = json!([y["id"]]);
    let third = call(
        &a,
        &t,
        SAVE,
        practice_rules(&a, &t, &input, "third").await,
        200,
    )
    .await;
    assert_eq!(third["affected"], json!([p["id"]]));
    assert_eq!(third["impact"][0]["status"], "remove");
    let changed = call(&a, &t, "/api/payers/terms/compare", sample, 200).await;
    assert_eq!(changed["plans"][0]["sample"]["allowed_cents"], 18000);
    assert_eq!(changed["plans"][0]["shared_substitutions"], Value::Null);
    assert_eq!(
        changed["plans"][1]["sample"]["substitution"]["outcome"],
        "missing"
    );
    let c = db.lock().unwrap();
    let check = insurance_verification::snapshot(&c, "eligibility", e["id"].as_i64().unwrap())
        .ok()
        .unwrap();
    assert_eq!(check["plan"]["shared_substitution_id"], third["id"]);
}
#[tokio::test]
async fn shared_substitutions_recheck_plan_prices_local_rules_and_scope_on_publication() {
    let (a, t, _) = demo_with_admin().await;
    let (p, _) = plan(&a, &t).await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let trainee = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    let mut d = json!({"scope":"practice","previous_id":null,"plan_ids":[p["id"]],"rules":[rule("molar",Some("LOW"))]});
    let v = practice_rules(&a, &t, &d, "initial").await;
    call(&a, &desk, CHECK, d.clone(), 403).await;
    call(&a, &trainee, SAVE, v.clone(), 403).await;
    let medical = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Other","plan_name":"Medical","is_medical":true}),
        201,
    )
    .await;
    for ids in [
        Value::Null,
        json!([medical["id"]]),
        json!([p["id"], p["id"]]),
        json!([1]),
        json!(["x"]),
        json!([-1]),
        json!(vec![7; 501]),
    ] {
        let mut invalid = d.clone();
        invalid["plan_ids"] = ids;
        call(&a, &t, CHECK, invalid, 422).await;
    }
    let mut invalid = d.clone();
    invalid["plan_id"] = p["id"].clone();
    call(&a, &t, CHECK, invalid, 422).await;
    let p = schedule(&a, &t, &p).await;
    call(&a, &t, SAVE, v, 409).await;
    let v = practice_rules(&a, &t, &d, "race").await;
    publish(&a, &t, &selection(&p, json!([rule("all", None)]))).await;
    call(&a, &t, SAVE, v, 409).await;
    let event = call(
        &a,
        &t,
        SAVE,
        practice_rules(&a, &t, &d, "active").await,
        200,
    )
    .await;
    call(&a, &t, CHECK, d.clone(), 409).await;
    d["previous_id"] = event["id"].clone();
    d["rules"] = json!([]);
    call(&a, &t, CHECK, d.clone(), 422).await;
    d["plan_ids"] = json!([]);
    let retired = call(&a, &t, SAVE, practice_rules(&a, &t, &d, "off").await, 200).await;
    assert_eq!(retired["edition"], 2);
    assert_eq!(retired["affected"], json!([p["id"]]));
    assert_eq!(retired["rules"], json!([]));
    let s = state(&a, &t).await;
    assert_eq!(s["claims"], json!([]));
    assert_eq!(s["ledger"], json!([]));
    assert!(state(&a, &desk).await[K].as_array().unwrap().is_empty());
}
