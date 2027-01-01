use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open;
use super::*;
const CORRECT: &str = "/api/discounts/correct";
const PROPOSE: &str = "/api/care/cases";
const COMPLETE: &str = "/api/procedures/3/complete";
pub(super) fn proposal() -> Value {
    json!({"name":"Self-pay options","patient_id":1,"follow_up":date_at(14),"options":[
       {"name":"First option","notes":"Private reason","lines":[{"procedure_id":3,"fee_cents":8500,"phase":1}],
        "discount":{"lines":[{"procedure_id":3,"percent_bps":1250}],"discount_cents":1063}}]})
}
fn decision() -> Value {
    json!({"patient_id":1,"signer":"Alex Rivera","attest":true,"status":"accepted","revision":1,"option_index":0})
}
async fn accept(a: &Router, t: &str) -> Value {
    let c = call(a, t, PROPOSE, proposal(), 201).await;
    call(
        a,
        t,
        &format!("/api/care/cases/{}/decision", c["id"]),
        decision(),
        200,
    )
    .await;
    state(a, t).await["procedure_discounts"][0].clone()
}
fn fix(d: &Value, app: &Value) -> Value {
    json!({"patient_id":1,"approval_id":d["id"],"application_id":app["id"],"discount_cents":d["discount_cents"],"reason":"Changed coverage reviewed with patient","request_id":"case-correct-001-example","confirm":true})
}
async fn insure(a: &Router, t: &str) -> Value {
    let plan = call(
        a,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Demo carrier","plan_name":"New coverage"}),
        201,
    )
    .await;
    call(a,t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"TEST-PLAN","effective_date":date_at(0)}),201).await
}
#[tokio::test]
async fn discounts_chosen_alternative_only_round_half_up_show_prices_and_post_once() {
    let (a, t, _) = demo_with_admin().await;
    let mut p = proposal();
    let alt = call(
        &a,
        &t,
        "/api/procedures",
        json!({"patient_id":1,"description":"One more visit","code":"NEXT","fee_cents":4567}),
        201,
    )
    .await;
    p["options"].as_array_mut().unwrap().push(json!({"name":"Two options","lines":[{"procedure_id":alt["id"],"phase":2,"fee_cents":4567},{"procedure_id":3,"fee_cents":8500,"phase":1}],
 "discount":{"lines":[{"procedure_id":alt["id"],"amount_cents":123},{"procedure_id":3,"percent_bps":1000}],"discount_cents":973}}));
    let c = call(&a, &t, PROPOSE, p, 201).await;
    assert_eq!(c["options"][0]["discount"]["patient_cents"], 7437);
    assert_eq!(c["options"][1]["discount"]["patient_cents"], 12094);
    let (u,v)=open(&a,&t,json!({"patient_id":1,"form_ids":[],"show_balance":false,"case_id":c["id"],"case_revision":1})).await;
    assert_eq!(
        v["treatment"]["options"][1]["discount"]["lines"][0]["net_cents"],
        7650
    );
    for key in [
        "Private reason",
        "procedure_id",
        "percent_bps",
        "staff",
        "plan_id",
    ] {
        assert!(!v["treatment"].to_string().contains(key));
    }
    let view=act(&a,&u,json!({"action":"decision","signer":"Alex Rivera","attest":true,"option_index":1,"revision":1,"status":"accepted","id":c["id"]}),200).await;
    assert_eq!(
        view["decision_receipts"][0]["selected"]["discount"]["discount_cents"],
        973
    );
    let before = state(&a, &t).await;
    assert_eq!(before["ledger"], json!([]));
    assert_eq!(before["procedure_discounts"].as_array().unwrap().len(), 2);
    assert_eq!(before["procedure_discounts"][0]["discount_cents"], 850);
    let doc = call(
        &a,
        &t,
        &format!("/api/care/cases/{}/handout", c["id"]),
        json!({"patient_id":1,"revision":2}),
        200,
    )
    .await;
    assert_eq!(doc["options"][1]["lines"][1]["patient_cents"], 4444);
    for patch in [
        json!({"status":"planned"}),
        json!({"fee_cents":100}),
        json!({"tooth":"4"}),
        json!({"description":"Other service"}),
    ] {
        assert_eq!(
            authenticated_request(&a, &t, "PUT", "/api/procedures/3", patch)
                .await
                .0,
            409
        );
    }
    let clinician = demo_staff(&a, &t, "clinician").await;
    for _ in 0..2 {
        call(&a, &clinician, COMPLETE, json!({}), 200).await;
    }
    call(
        &a,
        &t,
        &format!("/api/procedures/{}/complete", alt["id"]),
        json!({}),
        200,
    )
    .await;
    let s = state(&a, &t).await;
    let amounts = s["ledger"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["amount_cents"].as_i64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(amounts, [8500, -850, 4567, -123]);
    assert_eq!(s["discount_applications"].as_array().unwrap().len(), 2);
    assert_eq!(s["allocations"][0]["amount_cents"], 850);
    assert_eq!(
        state(&a, &clinician).await["discount_applications"],
        json!([])
    );
}
#[tokio::test]
async fn discounts_reject_bad_selections_foreign_services_combined_benefits_and_unconfirmed_totals()
{
    let (a, t, _) = demo_with_admin().await;
    let mut p = proposal();
    let input = &mut p["options"][0]["discount"];
    let initial = input.clone();
    for lines in [
        json!([]),
        json!([{"procedure_id":6,"amount_cents":1063}]),
        json!([{"procedure_id":3,"percent_bps":0}]),
        json!([{"procedure_id":3,"percent_bps":10001}]),
        json!([{"procedure_id":3,"amount_cents":8501}]),
        json!([{"procedure_id":3,"amount_cents":1063,"percent_bps":1250}]),
        json!([{"procedure_id":3,"amount_cents":1063},{"procedure_id":3,"amount_cents":1}]),
        json!([{"procedure_id":3,"amount_cents":1,"net_cents":1}]),
    ] {
        let mut p = proposal();
        p["options"][0]["discount"]["lines"] = lines;
        call(&a, &t, PROPOSE, p, 422).await;
    }
    for (key, value) in [
        ("membership", json!({})),
        ("estimate", json!({})),
        ("insurance_cents", json!(0)),
    ] {
        let mut p = proposal();
        p["options"][0][key] = value;
        call(&a, &t, PROPOSE, p, 422).await;
    }
    let mut bad = initial;
    bad["discount_cents"] = json!(1062);
    p["options"][0]["discount"] = bad;
    call(&a, &t, PROPOSE, p, 409).await;
    assert_eq!(state(&a, &t).await["procedures"][0]["status"], "planned");
    super::member_benefits::join(&a, &t).await;
    call(&a, &t, PROPOSE, proposal(), 409).await;
}
#[tokio::test]
async fn discounts_hold_stale_coverage_before_decision_and_require_fresh_review() {
    let (a, t, _) = demo_with_admin().await;
    let c = call(&a, &t, PROPOSE, proposal(), 201).await;
    let (u,_)=open(&a,&t,json!({"patient_id":1,"form_ids":[],"show_balance":false,"case_id":c["id"],"case_revision":1})).await;
    insure(&a, &t).await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["treatment"].is_null());
    assert_eq!(
        state(&a, &t).await["stale_discount_cases"],
        json!([c["id"]])
    );
    let path = format!("/api/care/cases/{}/decision", c["id"]);
    call(&a, &t, &path, decision(), 409).await;
    let q = json!({"patient_id":1,"option_index":0,"revision":1,"insurance_cents":2000,"note":"Staff discussions","confirm":true});
    let next = call(
        &a,
        &t,
        &format!("/api/care/cases/{}/estimate", c["id"]),
        q,
        200,
    )
    .await;
    assert_eq!(
        next["events"][0]["before"]["discount"]["patient_cents"],
        7437
    );
    let mut decide = decision();
    decide["revision"] = json!(2);
    call(&a, &t, &path, decide, 200).await;
    assert_eq!(state(&a, &t).await["procedure_discounts"], json!([]));
}
#[tokio::test]
async fn discounts_withdraw_after_new_membership_and_rollback_completion_before_correction() {
    let (a, t, _) = demo_with_admin().await;
    let d = accept(&a, &t).await;
    super::member_benefits::join(&a, &t).await;
    let before = state(&a, &t).await;
    call(&a, &t, COMPLETE, json!({}), 409).await;
    let after = state(&a, &t).await;
    for k in [
        "ledger",
        "procedures",
        "allocations",
        "membership_uses",
        "discount_applications",
    ] {
        assert_eq!(before[k], after[k]);
    }
    let fixed = call(&a, &t, CORRECT, fix(&d, &Value::Null), 200).await;
    assert_eq!(fixed["status"], "withdrawn");
    assert!(fixed["adjustment_id"].is_null());
    call(&a, &t, COMPLETE, json!({}), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["membership_uses"][0]["discount_cents"], 8500);
    assert_eq!(s["discount_applications"], json!([]));
}
#[tokio::test]
async fn discounts_protected_ledger_reversal_preserves_original_rows_and_controls_claim_eligibility()
 {
    let (a, t, _) = demo_with_admin().await;
    let d = accept(&a, &t).await;
    call(&a, &t, COMPLETE, json!({}), 200).await;
    let before = state(&a, &t).await;
    let app = &before["discount_applications"][0];
    let v = fix(&d, app);
    let enrollment = insure(&a, &t).await;
    let claim = json!({"patient_id":1,"enrollment_id":enrollment["id"],"procedure_ids":[3]});
    call(&a, &t, "/api/claims/create", claim.clone(), 409).await;
    call(&a,&t,"/api/ledger",json!({"patient_id":1,"kind":"adjustment","description":"Unauthorized origin","case_discount_id":d["id"],"amount_cents":-1063}),422).await;
    call(
        &a,
        &t,
        &format!("/api/allocations/{}/reverse", app["allocation_id"]),
        json!({"reason":"Try direct reversal"}),
        409,
    )
    .await;
    for role in ["read_only", "receptionist", "clinician"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, CORRECT, v.clone(), 403).await;
    }
    let limited = super::permissions::setup(&a, &t, "billing", json!(["adjust"])).await;
    call(&a, &limited, CORRECT, v.clone(), 403).await;
    call(&a, &t, CORRECT, fix(&d, &Value::Null), 409).await;
    let mut other = v.clone();
    other["patient_id"] = json!(4);
    call(&a, &t, CORRECT, other, 422).await;
    let fixed = call(&a, &t, CORRECT, v.clone(), 200).await;
    assert_eq!(fixed, call(&a, &t, CORRECT, v.clone(), 200).await);
    let mut retry = v;
    retry["request_id"] = json!("second-correction-123456");
    call(&a, &t, CORRECT, retry, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(
        &s["ledger"].as_array().unwrap()[..2],
        before["ledger"].as_array().unwrap()
    );
    assert_eq!(s["procedures"], before["procedures"]);
    assert_eq!(s["ledger"][2]["amount_cents"], 1063);
    assert_eq!(s["allocations"][0]["status"], "reversed");
    assert_eq!(s["allocations"][1]["charge_id"], fixed["adjustment_id"]);
    assert_eq!(s["allocations"][1]["credit_id"], app["discount_id"]);
    call(&a, &t, "/api/claims/create", claim, 201).await;
}
#[tokio::test]
async fn discounts_reserve_net_amount_and_require_plan_closure_before_offset() {
    let (a, t, _) = demo_with_admin().await;
    let d = accept(&a, &t).await;
    call(&a, &t, COMPLETE, json!({}), 200).await;
    let before = state(&a, &t).await;
    let u = &before["discount_applications"][0];
    let p=call(&a,&t,"/api/payment-plans/create",json!({"patient_id":1,"charge_ids":[u["charge_id"]],"title":"Reserve net fee","frequency":"monthly","first_due_date":date_at(1),"installment_count":1}),201).await;
    assert_eq!(p["principal_cents"], 7437);
    call(&a, &t, CORRECT, fix(&d, u), 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after["ledger"], before["ledger"]);
    assert_eq!(after["allocations"], before["allocations"]);
    call(
        &a,
        &t,
        &format!("/api/payment-plans/{}/close", p["id"]),
        json!({"revision":1,"reason":"Close before correcting"}),
        200,
    )
    .await;
    let bill = demo_staff(&a, &t, "billing").await;
    call(&a, &bill, CORRECT, fix(&d, u), 200).await;
    let doctor = demo_staff(&a, &t, "clinician").await;
    let s = state(&a, &doctor).await;
    assert_eq!(s["case_discount_updates"][0]["status"], "reversed");
    assert!(!s["case_discount_updates"].to_string().contains("reason"));
    assert!(state(&a, &bill).await["case_discount_updates"].is_null());
}
