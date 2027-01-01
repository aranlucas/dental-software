use super::benefits::{CALENDAR, RECORD, balance, draft, enroll, plan, terms, usage};
use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open;
use super::*;
pub(super) const PREVIEW: &str = "/api/benefits/estimate";
pub(super) const RELEASE: &str = "/api/benefits/release";
const WITHDRAW: &str = "/api/benefits/withdraw";
pub(super) fn query(b: &Value, ids: Value, include: bool) -> Value {
    json!({"patient_id":b["patient_id"],"enrollment_id":b["enrollment_id"],"service_date":b["service_date"],"digest":b["digest"],"include_pending":include,"procedure_ids":ids})
}
pub(super) fn save(q: &Value, r: &Value) -> Value {
    json!({"query":q,"digest":r["digest"],"expires":date_at(0),"confirm":true,"request_id":"save-estimate-office-example-1"})
}
fn proposal(v: &Value) -> Value {
    json!({"patient_id":1,"name":"Review projected care","follow_up":date_at(1),"options":[{"name":"Exam","estimate":{"id":v["id"],"source":"office","revision":1},"lines":[{"procedure_id":3,"fee_cents":8500,"phase":1}]}]})
}
pub(super) async fn item(a: &Router, t: &str, code: &str, fee: i64) -> Value {
    call(a,t,"/api/procedures",json!({"patient_id":1,"code":code,"fee_cents":fee,"description":"Another appointment","tooth":"8","surfaces":"M"}),201).await
}
#[tokio::test]
async fn projections_use_effective_family_ceiling_in_selected_order_and_exclude_private_sources() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let f = enroll(&a, &t, &p, 4, "DEMO-123").await;
    call(&a, &t, CALENDAR, terms(&p), 200).await;
    call(
        &a,
        &t,
        RECORD,
        usage(&balance(&a, &t, &f).await, 130000, 10500),
        200,
    )
    .await;
    let b = balance(&a, &t, &e).await;
    let extra = item(&a, &t, "TEST", 10000).await;
    let q = query(&b, json!([3, extra["id"]]), true);
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(r["available_cents"], 10000);
    assert_eq!(r["unmet_cents"], 1500);
    assert_eq!(r["lines"][0]["insurance_cents"], 5600);
    assert_eq!(r["lines"][1]["insurance_cents"], 4400);
    assert_eq!(r["totals"]["patient_cents"], 8500);
    let other = query(&b, json!([extra["id"], 3]), true);
    let re = call(&a, &t, PREVIEW, other.clone(), 200).await;
    assert_eq!(re["lines"][0]["insurance_cents"], 6800);
    call(&a, &t, RELEASE, save(&other, &r), 409).await;
    let record = call(&a, &t, RELEASE, save(&q, &r), 200).await;
    assert_eq!(record, call(&a, &t, RELEASE, save(&q, &r), 200).await);
    let mut reverse = proposal(&record);
    reverse["options"][0]["lines"][0]["phase"] = json!(2);
    reverse["options"][0]["lines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"procedure_id":extra["id"],"phase":1,"fee_cents":10000}));
    call(&a, &t, "/api/care/cases", reverse, 409).await;
    let billing = demo_staff(&a, &t, "billing").await;
    assert_eq!(
        state(&a, &billing).await["current_projection_ids"],
        json!([record["id"]])
    );
    let preview = call(
        &a,
        &billing,
        "/api/benefits/copy",
        json!({"patient_id":1,"projection_id":record["id"],"digest":r["digest"]}),
        200,
    )
    .await;
    assert_eq!(preview["fee_cents"], 18500);
    for key in [
        "procedure_id",
        "enrollment_id",
        "digest",
        "allowed_fee",
        "revision",
        "DEMO-123",
        "family",
        "patient_id",
        "coinsurance",
        "Private",
    ] {
        assert!(!preview.to_string().contains(key));
    }
    call(&a, &t, "/api/care/cases", proposal(&record), 409).await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let s = state(&a, &doc).await;
    assert_eq!(s["office_projections"], json!([]));
    assert_eq!(s["case_estimates"][0]["source"], "office");
    for key in [
        "DEMO-123",
        "Jamie Chen",
        "Private outside reference",
        "annual_max_cents",
        "coverage_key",
        "enrollment_id",
        "digest",
    ] {
        assert!(!s["case_estimates"].to_string().contains(key));
    }
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn projections_show_pending_reservations_only_when_selected_and_hold_incomplete_releases() {
    let (a, t, _) = demo_with_admin().await;
    let (_, e) = plan(&a, &t).await;
    let claim = draft(&a, &t, &e).await;
    let extra = item(&a, &t, "CROWN", 200000).await;
    let b = balance(&a, &t, &e).await;
    let q = query(&b, json!([extra["id"]]), true);
    let r = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(r["review_needed"], true);
    call(&a, &t, RELEASE, save(&q, &r), 409).await;
    let mut order = usage(&b, 5000, 900);
    order["claim_id"] = claim["id"].clone();
    call(&a, &t, RECORD, order, 200).await;
    call(&a, &t, PREVIEW, q, 409).await;
    let b = balance(&a, &t, &e).await;
    for (pending, remaining, unmet) in [(true, 95000, 9100), (false, 100000, 10000)] {
        let q = query(&b, json!([extra["id"]]), pending);
        let r = call(&a, &t, PREVIEW, q, 200).await;
        assert_eq!(r["review_needed"], false);
        assert_eq!(r["totals"]["insurance_cents"], remaining);
        assert_eq!(r["totals"]["deductible_cents"], unmet);
    }
    call(&a, &t, PREVIEW, query(&b, json!([3]), false), 422).await;
}
pub(super) async fn issue(a: &Router, t: &str, e: &Value) -> Value {
    let q = query(&balance(a, t, e).await, json!([3]), true);
    let r = call(a, t, PREVIEW, q.clone(), 200).await;
    call(a, t, RELEASE, save(&q, &r), 200).await
}
fn grant(c: &Value) -> Value {
    json!({"patient_id":1,"form_ids":[],"show_balance":false,"case_id":c["id"],"case_revision":1})
}
fn withdraw(v: &Value) -> Value {
    json!({"patient_id":1,"projection_id":v["id"],"reason":"Review replacement terms","confirm":true,"request_id":"withdraw-office-quote-01"})
}
#[tokio::test]
async fn projections_stale_balances_disable_portal_and_repricing_preserves_original_history() {
    let (a, t, _) = demo_with_admin().await;
    let (_, e) = plan(&a, &t).await;
    call(
        &a,
        &t,
        RECORD,
        usage(&balance(&a, &t, &e).await, 0, 8000),
        200,
    )
    .await;
    let v = issue(&a, &t, &e).await;
    let c = call(&a, &t, "/api/care/cases", proposal(&v), 201).await;
    let (u, view) = open(&a, &t, grant(&c)).await;
    let option = &view["treatment"]["options"][0];
    assert_eq!(option["estimate"]["source"], "office");
    assert_eq!(option["insurance_cents"], 5200);
    for key in [
        "subscriber",
        "enrollment",
        "Private",
        "DEMO-123",
        "digest",
        "review_needed",
        "carrier",
    ] {
        assert!(!option.to_string().contains(key));
    }
    call(
        &a,
        &t,
        RECORD,
        usage(&balance(&a, &t, &e).await, 0, 5000),
        200,
    )
    .await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["treatment"].is_null());
    let path = format!("/api/care/cases/{}", c["id"]);
    call(&a,&t,&format!("{path}/decision"),json!({"patient_id":1,"revision":1,"option_index":0,"attest":true,"status":"accepted","signer":"Alex Rivera"}),409).await;
    let updated=call(&a,&t,&format!("{path}/estimate"),json!({"patient_id":1,"revision":1,"option_index":0,"note":"Prepare another projection","estimate":null,"confirm":true}),200).await;
    assert_eq!(
        updated["events"][0]["before"]["estimate"]["benefit_cents"],
        5200
    );
}
#[tokio::test]
async fn projections_withdrawal_preserves_frozen_decisions_and_restricts_financial_writes() {
    let (a, t, _) = demo_with_admin().await;
    let (_, e) = plan(&a, &t).await;
    let v = issue(&a, &t, &e).await;
    let c = call(&a, &t, "/api/care/cases", proposal(&v), 201).await;
    let (u, _) = open(&a, &t, grant(&c)).await;
    let after=act(&a,&u,json!({"action":"decision","id":c["id"],"revision":1,"status":"accepted","option_index":0,"signer":"Alex Rivera","attest":true}),200).await;
    assert_eq!(
        after["decision_receipts"][0]["selected"]["estimate"]["source"],
        "office"
    );
    for role in ["clinician", "receptionist", "read_only"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, WITHDRAW, withdraw(&v), 403).await;
        call(
            &a,
            &user,
            PREVIEW,
            v["query"].clone(),
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
    }
    let limited = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    call(&a, &limited, WITHDRAW, withdraw(&v), 403).await;
    let w = call(&a, &t, WITHDRAW, withdraw(&v), 200).await;
    assert_eq!(call(&a, &t, WITHDRAW, withdraw(&v), 200).await, w);
    assert_eq!(state(&a, &t).await["case_estimates"], json!([]));
    let doc = call(
        &a,
        &t,
        &format!("/api/care/cases/{}/handout", c["id"]),
        json!({"patient_id":1,"revision":2}),
        200,
    )
    .await;
    assert_eq!(doc["options"][0]["estimate"]["source"], "office");
    assert_eq!(doc["options"][0]["patient_cents"], 8500);
}
