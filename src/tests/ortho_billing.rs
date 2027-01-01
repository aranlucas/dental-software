use super::ortho::{call, date_at, start};
use super::*;

const VIEW: &str = "/api/ortho-billing/1";
pub(super) const PREVIEW: &str = "/api/ortho-billing/preview";
pub(super) const RECORD: &str = "/api/ortho-billing/record";

pub(super) fn terms() -> Value {
    json!({"start":"2028-01-01","end":"2028-12-31","total_cents":550003,"placement_cents":0,"removal_cents":50001,"visits":3,"primary_cents":150000,"secondary_cents":75000,"down_cents":50000,"payments":6,"first_due":"2028-01-31","frequency":"monthly"})
}
pub(super) fn action(c: &Value, prev: &Value, name: &str, payload: Value) -> Value {
    let version = prev["id"].as_i64().unwrap_or(0);
    json!({"patient_id":1,"case_id":c["case_id"],"plan_id":c["id"],"version":version,"action":name,"payload":payload,"reason":"Example review"})
}
pub(super) async fn preview(a: &Router, t: &str, mut q: Value) -> Value {
    let result = call(a, t, PREVIEW, q.clone(), 200).await;
    q["token"] = result["token"].clone();
    q["request_id"] = json!(format!(
        "orthodontic-review-{}-{}",
        q["action"], q["version"]
    ));
    q["confirm"] = json!(true);
    q
}
pub(super) async fn post(a: &Router, t: &str, q: Value) -> Value {
    call(a, t, RECORD, preview(a, t, q).await, 200).await
}
pub(super) async fn schedule(a: &Router, t: &str, c: &Value) -> Value {
    post(a, t, action(c, &Value::Null, "schedule", terms())).await
}
pub(super) fn link(c: &Value, prev: &Value) -> Value {
    action(c, prev, "link", json!({"key":"visit-1","procedure_id":3}))
}
async fn state(a: &Router, t: &str) -> Value {
    call(a, t, "/api/state", Value::Null, 200).await
}
async fn view(a: &Router, t: &str) -> Value {
    call(a, t, VIEW, Value::Null, 200).await["cases"][0].clone()
}
pub(super) async fn complete(a: &Router, t: &str) -> Value {
    call(a, t, "/api/procedures/3/complete", json!({}), 200).await;
    state(a, t).await["ledger"][0].clone()
}
fn plan(c: &Value, prev: &Value, charge: &Value) -> Value {
    action(
        c,
        prev,
        "payment_plan",
        json!({"charge_ids":[charge["id"]],"first_due_date":date_at(1),"frequency":"monthly","installment_count":3,"down_payment_cents":1000}),
    )
}

#[tokio::test]
async fn ortho_billing_schedule_estimates_preserve_every_cent_across_month_end_and_updates() {
    let (a, t, _) = demo_with_admin().await;
    let c = start(&a, &t).await;
    let bill = demo_staff(&a, &t, "billing").await;
    let q = action(&c, &Value::Null, "schedule", terms());
    let before = preview(&a, &bill, q.clone()).await;
    let s = state(&a, &bill).await;
    assert_eq!(s["ortho_billing_events"], json!([]));
    let saved = call(&a, &bill, RECORD, before.clone(), 200).await;
    assert_eq!(call(&a, &bill, RECORD, before, 200).await, saved);
    call(&a, &bill, PREVIEW, q, 409).await;
    let estimate = &saved["schedule"];
    assert_eq!(estimate["patient_cents"], 325003);
    assert_eq!(estimate["stages"][0]["title"], "Transfer");
    assert_eq!(estimate["stages"][1]["amount_cents"], 166668);
    assert_eq!(estimate["stages"][3]["amount_cents"], 166667);
    assert_eq!(estimate["payments"][2]["due_date"], "2028-02-29");
    assert_eq!(estimate["payments"][3]["due_date"], "2028-03-31");
    for (k, total) in [("payments", 325003), ("stages", 550003)] {
        let sum = estimate[k]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["amount_cents"].as_i64().unwrap())
            .sum::<i64>();
        assert_eq!(sum, total);
    }
    let mut update = terms();
    update["payments"] = json!(0);
    update["down_cents"] = json!(325003);
    let next = post(&a, &bill, action(&c, &saved, "schedule", update)).await;
    assert_eq!(
        view(&a, &t).await["schedule"]["payments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(next["previous_id"], saved["id"]);
    let s = state(&a, &t).await;
    assert_eq!(s["ortho_billing_events"][0], saved);
    assert_eq!(s["payment_plans"], json!([]));
    assert_eq!(s["ledger"], json!([]));
}

#[tokio::test]
async fn ortho_billing_withholds_chart_details_checks_ownership_and_accounts_permissions() {
    let (a, t, _) = demo_with_admin().await;
    let bill = super::permissions::setup(&a, &t, "billing", json!(["accounts"])).await;
    let c = start(&a, &t).await;
    let q = action(&c, &Value::Null, "schedule", terms());
    let first = call(&a, &bill, VIEW, Value::Null, 200).await;
    assert_eq!(first["cases"][0]["case"]["is_transfer"], true);
    for s in [
        "Fictional exercise",
        "Example office",
        "Demo fixed",
        "goals",
        "notes",
        "clinical",
        "appliance",
        "transfer_from",
    ] {
        assert!(!first.to_string().contains(s), "{s}");
    }
    assert_eq!(first["available"].as_array().unwrap().len(), 1);
    let reviewed = preview(&a, &bill, q.clone()).await;
    call(&a, &bill, RECORD, reviewed, 403).await;
    let mut other = q.clone();
    other["patient_id"] = json!(4);
    call(&a, &t, PREVIEW, other, 422).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let token = demo_staff(&a, &t, role).await;
        call(
            &a,
            &token,
            VIEW,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &token, PREVIEW, q.clone(), 403).await;
        call(&a, &token, RECORD, q.clone(), 403).await;
    }
    assert_eq!(state(&a, &t).await["ortho_billing_events"], json!([]));
}

#[tokio::test]
async fn ortho_billing_rejects_conflicting_or_invalid_estimates_and_orphaned_service_links() {
    let (a, t, _) = demo_with_admin().await;
    let c = start(&a, &t).await;
    for (field, val) in [
        ("primary_cents", json!(480000)),
        ("total_cents", json!(0)),
        ("removal_cents", json!(600001)),
        ("placement_cents", json!(2)),
        ("visits", json!(0)),
        ("visits", json!(241)),
        ("payments", json!(0)),
        ("down_cents", json!(400000)),
        ("end", json!("2027-12-01")),
        ("first_due", json!("2027-02-01")),
    ] {
        let mut input = terms();
        input[field] = val;
        call(
            &a,
            &t,
            PREVIEW,
            action(&c, &Value::Null, "schedule", input),
            422,
        )
        .await;
    }
    let s = schedule(&a, &t, &c).await;
    let mut q = link(&c, &s);
    q["payload"]["key"] = json!("start");
    call(&a, &t, PREVIEW, q.clone(), 422).await;
    q["payload"]["key"] = json!("visit-3");
    q["payload"]["procedure_id"] = json!(6);
    call(&a, &t, PREVIEW, q.clone(), 422).await;
    q["payload"]["procedure_id"] = json!(3);
    let linked = post(&a, &t, q).await;
    call(&a, &t, PREVIEW, link(&c, &linked), 409).await;
    let mut reduced = terms();
    reduced["visits"] = json!(2);
    call(
        &a,
        &t,
        PREVIEW,
        action(&c, &linked, "schedule", reduced),
        409,
    )
    .await;
    let closed = post(&a, &t, action(&c, &linked, "close", json!({}))).await;
    call(&a, &t, PREVIEW, link(&c, &closed), 409).await;
    let reopened = post(&a, &t, action(&c, &closed, "reopen", json!({}))).await;
    post(
        &a,
        &t,
        action(&c, &reopened, "release", linked_payload("visit-3")),
    )
    .await;
    assert_eq!(view(&a, &t).await["production"]["totals"]["linked"], 0);
}
fn linked_payload(key: &str) -> Value {
    json!({"key":key,"procedure_id":3})
}

#[tokio::test]
async fn ortho_billing_revalidates_fees_and_ledger_balances_before_reserving_only_unpaid_principal()
{
    let (a, t, _) = demo_with_admin().await;
    let c = start(&a, &t).await;
    let s = schedule(&a, &t, &c).await;
    let pending = preview(&a, &t, link(&c, &s)).await;
    let charge = complete(&a, &t).await;
    call(&a, &t, RECORD, pending, 409).await;
    let link = post(&a, &t, link(&c, &s)).await;
    let prod = view(&a, &t).await["production"].clone();
    assert_eq!(prod["totals"]["amount_cents"], 8500);
    assert_eq!(prod["totals"]["completed"], 1);
    assert_eq!(prod["lines"][1]["variance_cents"], 8500 - 166668);
    let plan = plan(&c, &link, &charge);
    let old = preview(&a, &t, plan.clone()).await;
    let credit=call(&a,&t,"/api/ledger",json!({"patient_id":1,"kind":"payment","amount_cents":-1000,"description":"Example receipt"}),201).await;
    call(&a,&t,"/api/allocations/create",json!({"patient_id":1,"credit_id":credit["id"],"charge_id":charge["id"],"amount_cents":1000}),201).await;
    call(&a, &t, RECORD, old, 409).await;
    let preview = preview(&a, &t, plan.clone()).await;
    let posted = call(&a, &t, RECORD, preview.clone(), 200).await;
    assert_eq!(call(&a, &t, RECORD, preview, 200).await, posted);
    let detail = view(&a, &t).await;
    let totals = &detail["production"]["totals"];
    assert_eq!(totals["patient_cents"], 1000);
    assert_eq!(totals["outstanding_cents"], 7500);
    assert_eq!(
        detail["production"]["lines"][1]["service"]["charge"]["payment_plan_id"],
        posted["payment_plan_id"]
    );
    let mut duplicate = plan;
    duplicate["version"] = posted["id"].clone();
    call(&a, &t, PREVIEW, duplicate, 409).await;
    call(
        &a,
        &t,
        PREVIEW,
        action(&c, &posted, "release", linked_payload("visit-1")),
        409,
    )
    .await;
    let state = state(&a, &t).await;
    assert_eq!(state["payment_plans"].as_array().unwrap().len(), 1);
    assert_eq!(state["payment_plans"][0]["principal_cents"], 7500);
    assert_eq!(state["ledger"], json!([charge, credit]));
}
#[tokio::test]
async fn ortho_billing_blocks_cross_case_funding_and_rolls_back_reservations_on_audit_failure() {
    let (a, t, db) = demo_with_admin().await;
    let c = start(&a, &t).await;
    let s = schedule(&a, &t, &c).await;
    let charge = complete(&a, &t).await;
    call(&a, &t, PREVIEW, plan(&c, &s, &charge), 422).await;
    let linked = post(&a, &t, link(&c, &s)).await;
    let review = preview(&a, &t, plan(&c, &linked, &charge)).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_case_bill BEFORE INSERT ON audit WHEN NEW.action='record_ortho_billing' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, RECORD, review, 500).await;
    let s = state(&a, &t).await;
    assert_eq!(s["payment_plans"], json!([]));
    assert_eq!(s["ledger"], json!([charge]));
    assert_eq!(s["ortho_billing_events"].as_array().unwrap().len(), 2);
}
