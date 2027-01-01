use super::implants::state;
use super::member_benefits::{join, service};
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::*;
const PREVIEW: &str = "/api/memberships/estimate";
const CASE: &str = "/api/care/cases";
fn request_prices() -> Value {
    json!({"patient_id":1,"lines":[{"phase":1,"procedure_id":3,"fee_cents":8500}],"visits":[{"phase":1,"day":date_at(1),"site_id":null}]})
}
fn proposal(q: &Value) -> Value {
    json!({"patient_id":1,"name":"Member pricing","follow_up":date_at(7),"options":[{"name":"Review A","membership":{"visits":q["visits"],"digest":q["digest"]},"lines":request_prices()["lines"]}]})
}
fn target(c: &Value, method: &str) -> String {
    format!("/api/care/cases/{}/{method}", c["id"])
}
fn accept(c: &Value) -> Value {
    json!({"patient_id":1,"revision":c["revision"],"status":"accepted","attest":true,"option_index":0,"signer":"Alex Rivera"})
}
fn pass(c: &Value) -> Value {
    json!({"patient_id":1,"case_id":c["id"],"case_revision":c["revision"],"form_ids":[],"show_balance":false})
}
#[tokio::test]
async fn member_pricing_present_only_the_selected_estimate_and_hold_a_changed_option() {
    let (a, t, _) = demo_with_admin().await;
    join(&a, &t).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let s = state(&a, &clinician).await;
    assert_eq!(s["case_memberships"][0]["patient_id"], 1);
    assert!(s["case_memberships"][0].get("price_cents").is_none());
    assert_eq!(s["membership_signups"], json!([]));
    let q = call(&a, &clinician, PREVIEW, request_prices(), 200).await;
    assert_eq!(q["patient_cents"], 0);
    assert_eq!(q["savings_cents"], 8500);
    let mut proposed = proposal(&q);
    let mut other = proposed["options"][0].clone();
    other["name"] = json!("Alternative");
    proposed["options"].as_array_mut().unwrap().push(other);
    let case = call(&a, &clinician, CASE, proposed, 201).await;
    assert_eq!(case["options"][1]["membership"]["savings_cents"], 8500);
    let paper = call(
        &a,
        &clinician,
        &target(&case, "handout"),
        json!({"patient_id":1,"revision":1}),
        200,
    )
    .await;
    assert_eq!(paper["options"][0]["lines"][0]["savings_cents"], 8500);
    assert_eq!(paper["options"][0]["patient_cents"], 0);
    assert!(!paper.to_string().contains("term_id") && !paper.to_string().contains("digest"));
    let (u, v) = open(&a, &t, pass(&case)).await;
    let o = &v["treatment"]["options"][0];
    assert_eq!(o["membership"]["savings_cents"], 8500);
    assert_eq!(o["membership"]["lines"][0]["net_cents"], 0);
    for k in [
        "digest",
        "term_id",
        "procedure_id",
        "provider",
        "identity",
        "fee_schedule",
        "decision",
        "recorded_by",
        "household",
        "reference",
        "price_cents",
        "usage",
    ] {
        assert!(!o.to_string().contains(k), "{k}")
    }
    assert_eq!(state(&a, &t).await["membership_uses"], json!([]));
    service(&a, &clinician, 1, "REVIEW", 8500).await;
    service(&a, &clinician, 1, "DEMO-EXAM", 8500).await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["treatment"].is_null());
    call(&a, &t, ISSUE, pass(&case), 409).await;
    call(
        &a,
        &clinician,
        &target(&case, "decision"),
        accept(&case),
        409,
    )
    .await;
    assert_eq!(
        state(&a, &clinician).await["stale_membership_quotes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let fresh = call(&a, &clinician, PREVIEW, request_prices(), 200).await;
    assert_eq!(fresh["patient_cents"], 8500);
    let mut change = json!({"patient_id":1,"revision":1,"option_index":0,"membership":{"visits":fresh["visits"],"digest":fresh["digest"]},"note":"Benefits used","confirm":true});
    let partial = call(
        &a,
        &clinician,
        &target(&case, "estimate"),
        change.clone(),
        200,
    )
    .await;
    call(
        &a,
        &clinician,
        &target(&partial, "decision"),
        accept(&partial),
        409,
    )
    .await;
    change["revision"] = json!(2);
    change["option_index"] = json!(1);
    change["membership"] = Value::Null;
    let revised = call(&a, &clinician, &target(&case, "estimate"), change, 200).await;
    assert!(revised["options"][1].get("membership").is_none());
    assert_eq!(
        revised["events"][0]["before"]["membership"]["patient_cents"],
        0
    );
    assert_eq!(
        revised["events"][0]["after"]["membership"]["patient_cents"],
        8500
    );
    let accepted = call(
        &a,
        &clinician,
        &target(&case, "decision"),
        accept(&revised),
        200,
    )
    .await;
    call(&a, &clinician, "/api/procedures/3/complete", json!({}), 200).await;
    assert_eq!(accepted["options"][0]["membership"]["patient_cents"], 8500);
    assert_eq!(
        state(&a, &t).await["membership_uses"][2]["discount_cents"],
        0
    );
}
#[tokio::test]
async fn member_pricing_refuses_account_mixing_wrong_patient_or_dates_and_changed_input() {
    let (a, t, _) = demo_with_admin().await;
    join(&a, &t).await;
    let q = request_prices();
    for role in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, PREVIEW, q.clone(), 403).await;
    }
    for (k, val, status) in [
        ("phase", json!(2), 422),
        ("fee_cents", json!(1200), 409),
        ("procedure_id", json!(6), 422),
    ] {
        let mut bad = q.clone();
        bad["lines"][0][k] = val;
        call(&a, &t, PREVIEW, bad, status).await;
    }
    let mut old_date = q.clone();
    old_date["visits"][0]["day"] = date_at(-1);
    call(&a, &t, PREVIEW, old_date, 409).await;
    let price = call(&a, &t, PREVIEW, q, 200).await;
    for (k, v) in [
        ("insurance_cents", json!(0)),
        ("estimate", json!({"id":7,"revision":1})),
    ] {
        let mut bad = proposal(&price);
        bad["options"][0][k] = v;
        call(&a, &t, CASE, bad, 422).await;
    }
    let mut changed = proposal(&price);
    changed["options"][0]["membership"]["visits"][0]["day"] = date_at(3);
    call(&a, &t, CASE, changed, 409).await;
    let mut bad = proposal(&price);
    bad["options"][0]["membership"]["patient_cents"] = json!(2500);
    call(&a, &t, CASE, bad, 422).await;
    assert_eq!(state(&a, &t).await["treatment_cases"], json!([]));
}
#[tokio::test]
async fn member_pricing_reuses_the_group_limit_in_phase_order_and_handles_uncovered_days() {
    let (a, t, _) = demo_with_admin().await;
    join(&a, &t).await;
    let mut q = request_prices();
    for (phase, amount) in [(1, 3000), (2, 2000), (3, 4000)] {
        let p=call(&a,&t,"/api/procedures",json!({"patient_id":1,"tooth":"12","code":"REVIEW","description":"Care","fee_cents":amount}),201).await;
        q["lines"]
            .as_array_mut()
            .unwrap()
            .push(json!({"phase":phase,"fee_cents":amount,"procedure_id":p["id"]}));
    }
    q["visits"].as_array_mut().unwrap().extend([
        json!({"phase":2,"day":date_at(4)}),
        json!({"phase":3,"day":date_at(400)}),
    ]);
    let v = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(v["savings_cents"], 11500);
    assert_eq!(v["patient_cents"], 6000);
    assert_eq!(v["lines"][2]["line"]["source"], "frequency");
    assert_eq!(v["lines"][3]["line"]["source"], "no_term");
    q["visits"][1]["day"] = date_at(0);
    call(&a, &t, PREVIEW, q, 409).await;
    let mut c = proposal(&v);
    c["options"][0]["lines"]=json!(v["lines"].as_array().unwrap().iter().rev().map(|l|json!({"procedure_id":l["procedure_id"],"phase":l["phase"],"fee_cents":l["line"]["fee_cents"]})).collect::<Vec<_>>());
    // A stable sort by phase retains the order within a phase. Reversing the
    // first two treatments still changes the statement presented to the patient.
    call(&a, &t, CASE, c, 409).await;
}
#[tokio::test]
async fn member_pricing_checks_each_service_site_and_future_coverage_before_sharing() {
    use super::memberships::{PUBLISH, publish, terms};
    let (a, t, _) = demo_with_admin().await;
    let site=call(&a,&t,"/api/office/sites",json!({"code":"NW","name":"Office NW","active":true,"address":"123 Demo Way","hours":"Weekdays","directions":"West entrance","phone":"555-0111"}),201).await;
    let mut d = terms();
    d["site_ids"] = json!([site["id"]]);
    let p = call(&a, &t, PUBLISH, publish(d, &Value::Null, "one-office"), 200).await;
    super::member_benefits::activate(&a, &t, &super::member_offers::selection(&p)).await;
    let mut request = request_prices();
    let empty = call(&a, &t, PREVIEW, request.clone(), 200).await;
    assert_eq!(empty["lines"][0]["line"]["source"], "location");
    request["visits"][0]["site_id"] = site["id"].clone();
    let correct = call(&a, &t, PREVIEW, request.clone(), 200).await;
    assert_eq!(correct["savings_cents"], 8500);
    assert_eq!(correct["schedule"][0]["office"], "Office NW");
    let present = call(&a, &t, CASE, proposal(&correct), 201).await;
    let (u, v) = open(&a, &t, pass(&present)).await;
    let patient = &v["treatment"]["options"][0]["membership"];
    assert_eq!(patient["phases"][0]["office"], "Office NW");
    assert!(!patient.to_string().contains("555-0111"));
    let plan = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Dental","plan_name":"Test PPO"}),
        201,
    )
    .await;
    call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"EX-P","effective_date":date_at(1)}),201).await;
    call(&a, &t, PREVIEW, request, 409).await;
    let mut decision = accept(&present);
    decision["id"] = present["id"].clone();
    decision["action"] = json!("decision");
    decision.as_object_mut().unwrap().remove("patient_id");
    act(&a, &u, decision, 409).await;
    assert!(act(&a, &u, json!({"action":"refresh"}), 200).await["treatment"].is_null());
}
