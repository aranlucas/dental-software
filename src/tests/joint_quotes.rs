use super::benefits::{RECORD, balance, draft, usage};
use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open;
use super::projections::{PREVIEW, RELEASE, query, save};
use super::*;
const OPTIONS: &str = "/api/benefits/coordination";
const COPY: &str = "/api/benefits/copy";
async fn enrollment(a: &Router, t: &str, order: i64, rate: i64, medical: bool) -> (Value, Value) {
    let p=call(a,t,"/api/insurance_plans",json!({"carrier":format!("Carrier {order}"),"plan_name":format!("Private Plan {order}"),"annual_max_cents":100000,"deductible_cents":if order==1{1000}else{0},"coverage_percent":rate,"is_medical":medical}),201).await;
    let e=call(a,t,"/api/enrollments",json!({"priority":order,"patient_id":1,"plan_id":p["id"],"subscriber_name":"Alex Rivera","subscriber_id":format!("Private-{order}"),"relationship":"self","effective_date":"2020-01-01"}),201).await;
    (p, e)
}
async fn fixture(a: &Router, t: &str) -> [(Value, Value); 2] {
    [
        enrollment(a, t, 1, 40, false).await,
        enrollment(a, t, 2, 60, false).await,
    ]
}
async fn prices(a: &Router, t: &str, plan: &Value, n: i64, code: &str) -> Value {
    let schedule=call(a,t,"/api/insurance/fee-schedules",json!({"purpose":"allowed","name":format!("Dated price {n}"),"reason":"Example fee","fees":[{"code":code,"cents":n,"effective_from":"2020-01-01","effective_through":""}]}),200).await;
    let updated=call(a,t,"/api/insurance/fee-schedules/assign",json!({"plan_id":plan["id"],"expected":plan,"version_id":schedule["id"],"reason":"Fictional price"}),200).await["after"].clone();
    let selection = json!({"plan_id":plan["id"],"expected_plan":updated,"previous_id":null,"periods":[{"start":"2020-01-01","through":null,"include_substitutions":true,"include_exclusions":false,"include_zero_rate":false,"include_limits":false}]});
    let checked = call(
        a,
        t,
        "/api/benefits/contracts/check",
        selection.clone(),
        200,
    )
    .await;
    call(a,t,"/api/benefits/contracts/save",json!({"selection":selection,"digest":checked["digest"],"request_id":format!("unique-contract-{}",plan["id"]),"source":"Private contract","confirm":true}),200).await;
    updated
}
fn context(b: &Value) -> Value {
    json!({"patient_id":1,"service_date":b["service_date"],"enrollment_id":b["enrollment_id"],"digest":b["digest"]})
}
async fn select_terms(a: &Router, t: &str, e: &Value, method: &str, policy: &str) -> Value {
    let b = balance(a, t, e).await;
    let options = call(a, t, OPTIONS, context(&b), 200).await;
    assert!(!options.to_string().contains("Private-"));
    let plans=options["coverages"].as_array().unwrap().iter().enumerate().map(|(i,p)|json!({"enrollment_id":p["enrollment_id"],"digest":p["digest"],"rule":if i==0{"primary"}else{method}})).collect::<Vec<_>>();
    let mut q = query(&b, json!([3]), true);
    q["coordination"] = json!({"coverages":plans,"contract":policy});
    q
}
fn proposal(v: &Value) -> Value {
    json!({"patient_id":1,"name":"Combine benefits","follow_up":date_at(1),"options":[{"name":"Exam","estimate":{"id":v["id"],"source":"office","revision":1},"lines":[{"procedure_id":3,"fee_cents":8500,"phase":1}]}]})
}
fn grant(c: &Value) -> Value {
    json!({"patient_id":1,"form_ids":[],"show_balance":false,"case_id":c["id"],"case_revision":1})
}
fn copy(item: &Value) -> Value {
    json!({"patient_id":1,"projection_id":item["id"],"digest":item["report"]["digest"]})
}
#[tokio::test]
async fn joint_quotes_apply_one_reduction_include_every_plan_and_disclose_only_amounts_on_the_pass()
{
    let (a, t, _) = demo_with_admin().await;
    let [(p, e), (other, second)] = fixture(&a, &t).await;
    enrollment(&a, &t, 3, 100, true).await;
    prices(&a, &t, &p, 8000, "DEMO-EXAM").await;
    prices(&a, &t, &other, 7000, "DEMO-EXAM").await;
    let q = select_terms(&a, &t, &second, "maintenance", "lowest").await;
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(r["plans"].as_array().unwrap().len(), 2);
    assert_eq!(r["plans"][0]["enrollment_id"], e["id"]);
    assert_eq!(r["plans"][0]["totals"]["insurance_cents"], 2800);
    assert_eq!(r["plans"][1]["totals"]["insurance_cents"], 2520);
    assert_eq!(
        r["plans"][1]["lines"][0]["coordination"]["adjusted_allowed_cents"],
        4200
    );
    assert_eq!(
        r["totals"],
        json!({"fee_cents":8500,"insurance_cents":5320,"deductible_cents":1000,"patient_cents":1680,"reduction_cents":1500})
    );
    assert_eq!(r["lines"][0]["contract"]["position"], 2);
    for (policy, amount) in [("primary", 500), ("none", 0)] {
        let mut v = q.clone();
        v["coordination"]["contract"] = json!(policy);
        let cmp = call(&a, &t, PREVIEW, v.clone(), 200).await;
        assert_eq!(cmp["totals"]["reduction_cents"], amount);
        assert_eq!(cmp["totals"]["patient_cents"], 3180 - amount);
        call(&a, &t, RELEASE, save(&v, &r), 409).await;
    }
    let item = call(&a, &t, RELEASE, save(&q, &r), 200).await;
    assert_eq!(item, call(&a, &t, RELEASE, save(&q, &r), 200).await);
    let public = call(&a, &t, COPY, copy(&item), 200).await;
    assert_eq!(public["patient_cents"], 1680);
    assert_eq!(public["plans"][1]["benefit_cents"], 2520);
    for k in [
        "digest",
        "enrollment_id",
        "Private-",
        "rule",
        "subscriber",
        "procedure_id",
        "Private contract",
        "allowed_fee",
        "member_key",
    ] {
        assert!(!public.to_string().contains(k), "{k}");
    }
    let case = call(&a, &t, "/api/care/cases", proposal(&item), 201).await;
    let (session, pass) = open(&a, &t, grant(&case)).await;
    let option = &pass["treatment"]["options"][0];
    assert_eq!(option["insurance_cents"], 5320);
    assert_eq!(
        option["estimate"]["plans"],
        json!([{"benefit_cents":2800,"deductible_cents":1000},{"benefit_cents":2520,"deductible_cents":0}])
    );
    for word in [
        "carrier",
        "Carrier",
        "Private",
        "digest",
        "plan_id",
        "allowed_fee",
        "procedure_id",
    ] {
        assert!(!option.to_string().contains(word));
    }
    let accepted=act(&a,&session,json!({"action":"decision","id":case["id"],"revision":1,"status":"accepted","option_index":0,"signer":"Alex Rivera","attest":true}),200).await;
    assert_eq!(
        accepted["decision_receipts"][0]["selected"]["estimate"]["plans"],
        option["estimate"]["plans"]
    );
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn joint_quotes_follow_tertiary_balances_and_stop_released_presentations_after_secondary_activity()
 {
    let (a, t, _) = demo_with_admin().await;
    let [(_, e), (_, second)] = fixture(&a, &t).await;
    let (_, third) = enrollment(&a, &t, 4, 50, false).await;
    call(
        &a,
        &t,
        RECORD,
        usage(&balance(&a, &t, &third).await, 99900, 0),
        200,
    )
    .await;
    let q = select_terms(&a, &t, &e, "maintenance", "primary").await;
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(r["plans"][2]["totals"]["insurance_cents"], 100);
    assert_eq!(r["plans"][2]["remaining_cents"], 0);
    assert_eq!(r["totals"]["insurance_cents"], 6400);
    assert_eq!(r["totals"]["patient_cents"], 2100);
    let issued = call(&a, &t, RELEASE, save(&q, &r), 200).await;
    let case = call(&a, &t, "/api/care/cases", proposal(&issued), 201).await;
    let (session, pass) = open(&a, &t, grant(&case)).await;
    assert!(pass["treatment"].is_object());
    call(
        &a,
        &t,
        RECORD,
        usage(&balance(&a, &t, &second).await, 99999, 0),
        200,
    )
    .await;
    call(&a, &t, PREVIEW, q, 409).await;
    call(&a, &t, COPY, copy(&issued), 409).await;
    assert_eq!(state(&a, &t).await["case_estimates"], json!([]));
    assert!(act(&a, &session, json!({"action":"refresh"}), 200).await["treatment"].is_null());
    call(&a,&t,&format!("/api/care/cases/{}/decision",case["id"]),json!({"patient_id":1,"revision":1,"option_index":0,"attest":true,"status":"accepted","signer":"Alex Rivera"}),409).await;
}
#[tokio::test]
async fn joint_quotes_reject_skipped_changed_stale_and_improperly_authorized_inputs() {
    let (a, t, _) = demo_with_admin().await;
    let [(_, e), (_, second)] = fixture(&a, &t).await;
    let q = select_terms(&a, &t, &e, "standard", "none").await;
    let check = context(&q);
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    for (role, expected) in [
        ("clinician", 403),
        ("receptionist", 403),
        ("read_only", 200),
        ("billing", 200),
    ] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, OPTIONS, check.clone(), expected).await;
        call(&a, &u, PREVIEW, q.clone(), expected).await;
        if role != "billing" {
            call(&a, &u, RELEASE, save(&q, &r), 403).await;
        }
    }
    for (path, val, status) in [
        ("/coordination/coverages", json!([]), 409),
        ("/coordination/coverages/0/rule", json!("standard"), 422),
        (
            "/coordination/coverages/1/rule",
            json!("secondary_medicaid"),
            422,
        ),
        ("/coordination/coverages/1/digest", json!("other"), 409),
        (
            "/coordination/coverages/0/enrollment_id",
            second["id"].clone(),
            409,
        ),
        ("/coordination/contract", json!("both"), 422),
        ("/patient_id", json!(4), 409),
    ] {
        let mut v = q.clone();
        *v.pointer_mut(path).unwrap() = val;
        call(&a, &t, PREVIEW, v, status).await;
    }
    enrollment(&a, &t, 3, 20, false).await;
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    assert_eq!(state(&a, &t).await["office_projections"], json!([]));
}
#[tokio::test]
async fn joint_quotes_cap_reductions_at_the_balance_and_reject_missing_secondary_prices() {
    let (a, t, _) = demo_with_admin().await;
    let [(_, e), (other, _)] = fixture(&a, &t).await;
    prices(&a, &t, &other, 1000, "DEMO-EXAM").await;
    let q = select_terms(&a, &t, &e, "basic", "lowest").await;
    let r = call(&a, &t, PREVIEW, q, 200).await;
    assert_eq!(r["lines"][0]["contract"]["before_cap_cents"], 7500);
    assert_eq!(r["totals"]["insurance_cents"], 3000);
    assert_eq!(r["totals"]["reduction_cents"], 5500);
    assert_eq!(r["totals"]["patient_cents"], 0);
    let id = super::projections::item(&a, &t, "OTHER", 6000).await;
    let mut q = select_terms(&a, &t, &e, "standard", "lowest").await;
    q["procedure_ids"] = json!([id["id"]]);
    let warning = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(warning["review_needed"], true);
    assert_eq!(
        warning["plans"][1]["lines"][0]["contract"]["status"],
        "missing_fee"
    );
    call(&a, &t, RELEASE, save(&q, &warning), 409).await;
}
#[tokio::test]
async fn joint_quotes_recheck_other_payer_pending_reservations_for_release() {
    let (a, t, _) = demo_with_admin().await;
    let [(_, first), (_, second)] = fixture(&a, &t).await;
    draft(&a, &t, &first).await;
    let service = super::projections::item(&a, &t, "PLANNED", 20000).await;
    let mut q = select_terms(&a, &t, &second, "standard", "primary").await;
    q["procedure_ids"] = json!([service["id"]]);
    let held = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(held["review_needed"], true);
    assert_eq!(held["plans"][0]["review_needed"], true);
    call(&a, &t, RELEASE, save(&q, &held), 409).await;
    q["include_pending"] = json!(false);
    let ready = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(ready["review_needed"], false);
    call(&a, &t, RELEASE, save(&q, &ready), 200).await;
}
