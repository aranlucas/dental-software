use super::migration::{api, import_family, state};
use super::*;
use chrono::Duration;
const PREVIEW: &str = "balances/preview";
const APPLY: &str = "balances/apply";
fn day(n: i64) -> NaiveDate {
    Local::now().date_naive() - Duration::days(n)
}
fn data() -> Value {
    json!({"operation":"opening","source":"demo system","cutover":day(0),"source_total_cents":13500,
 "rows":[{"external_id":"P01","line_id":"inv01","aging_date":day(5),"amount_cents":4500},
 {"external_id":"p01","line_id":"inv02","aging_date":day(98),"amount_cents":10000},
 {"external_id":"kid01","line_id":"cred1","aging_date":day(1),"amount_cents":-1000}]})
}
async fn call(app: &Router, t: &str, path: &str, v: Value, code: u16) -> Value {
    let (s, out) =
        authenticated_request(app, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, code, "{path} {out}");
    out
}
async fn get(app: &Router, t: &str, path: &str) -> Value {
    call(app, t, path, Value::Null, 200).await
}
async fn review(app: &Router, t: &str, v: Value, key: &str) -> Value {
    let q = api(app, t, PREVIEW, v.clone(), 200).await;
    json!({"plan":v,"digest":q["digest"],"confirm":true,"request_id":format!("opening-test-reference-{key}")})
}
async fn post(app: &Router, t: &str, v: Value, key: &str) -> Value {
    let body = review(app, t, v, key).await;
    let result = api(app, t, APPLY, body.clone(), 200).await;
    assert_eq!(result, api(app, t, APPLY, body, 200).await);
    result
}
fn correction(line: &Value, n: i64) -> Value {
    json!({"operation":"correction","ledger_id":line["ledger_id"],"corrected_cents":n,"reason":"Source reconciliation"})
}
async fn account(app: &Router, t: &str, id: &Value, n: i64) -> Value {
    get(
        app,
        t,
        &format!("/api/patients/{id}/account?as_of={}", day(n)),
    )
    .await
}
#[tokio::test]
async fn balances_cutover_ages_signed_lines_and_offsets_equity_without_production_or_cash() {
    let (app, t, _) = demo_with_admin().await;
    import_family(&app, &t).await;
    let q = api(&app, &t, PREVIEW, data(), 200).await;
    assert_eq!(q["review"]["debit_cents"], 14500);
    assert_eq!(q["review"]["credit_cents"], 1000);
    assert_eq!(state(&app, &t).await["ledger"], json!([]));
    let run = post(&app, &t, data(), "batch").await;
    api(&app, &t, PREVIEW, data(), 409).await;
    let head = &run["items"][0]["patient_id"];
    let child = &run["items"][2]["patient_id"];
    let a = account(&app, &t, head, 0).await;
    assert_eq!(a["balance_cents"], 14500);
    assert_eq!(a["net_aging"]["current_cents"], 4500);
    assert_eq!(a["net_aging"]["days_91_plus_cents"], 10000);
    assert_eq!(account(&app, &t, head, 1).await["balance_cents"], 0);
    assert_eq!(
        account(&app, &t, child, 0).await["excess_credit_cents"],
        1000
    );
    let family = get(&app, &t, &format!("/api/patients/{head}/family")).await;
    assert_eq!(family["balance_cents"], 13500);
    let production = get(
        &app,
        &t,
        &format!(
            "/api/reports/production?date_from={}&date_to={}",
            day(0),
            day(0)
        ),
    )
    .await;
    for k in [
        "net_production_cents",
        "net_collections_cents",
        "adjustment_cents",
    ] {
        assert_eq!(production["summary"][k], 0)
    }
    assert_eq!(production["summary"]["opening_balance_cents"], 13500);
    assert_eq!(production["summary"]["account_change_cents"], 13500);
    let snap = get(&app, &t, &format!("/api/books/day?day={}", day(0))).await;
    assert_eq!(snap["opening_balance_cents"], 13500);
    assert_eq!(snap["unbanked_cents"], 0);
    assert_eq!(snap["net_collections_cents"], 0);
    let report = get(
        &app,
        &t,
        &format!("/api/books/period?from={}&to={}", day(0), day(0)),
    )
    .await;
    let balance = |code: &str| {
        report["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["code"] == code)
            .unwrap()["closing_cents"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(balance("1200"), 13500);
    assert_eq!(balance("3000"), -13500);
    assert_eq!(report["net_cents"], 0);
    assert_eq!(balance("1100"), 0);
    let checkout=call(&app,&t,"/api/cashier/checkout/preview",json!({"guarantor_id":head,"method":"cash","amount_cents":1000,"paid_by":"Fictional parent","received_on":day(0),"request_id":"test-oldest-credit-1","splits":[{"patient_id":head,"mode":"oldest","amount_cents":1000}]}),200).await;
    assert_eq!(
        checkout["splits"][0]["allocations"][0]["charge_id"],
        run["items"][1]["ledger_id"]
    );
}
#[tokio::test]
async fn balances_link_debit_and_credit_adjustments_and_preserve_the_original_entries() {
    let (app, t, _) = demo_with_admin().await;
    import_family(&app, &t).await;
    let run = post(&app, &t, data(), "batch").await;
    let orig = state(&app, &t).await["ledger"].clone();
    let expense = &run["items"][1];
    let credit = &run["items"][2];
    post(&app, &t, correction(expense, 12000), "raise").await;
    let correction_a = post(&app, &t, correction(expense, 1500), "lower").await;
    assert_eq!(correction_a["previous_cents"], 12000);
    assert_eq!(correction_a["delta_cents"], -10500);
    assert_eq!(correction_a["allocation_ids"].as_array().unwrap().len(), 2);
    let a = account(&app, &t, &expense["patient_id"], 0).await;
    assert_eq!(a["net_aging"]["days_91_plus_cents"], 1500);
    assert_eq!(a["unallocated_credits"], json!([]));
    let credit_a = post(&app, &t, correction(credit, 0), "credit").await;
    assert_eq!(credit_a["delta_cents"], 1000);
    assert_eq!(credit_a["after_cents"], 0);
    assert_eq!(
        account(&app, &t, &credit["patient_id"], 0).await["unallocated_credits"],
        json!([])
    );
    call(
        &app,
        &t,
        &format!("/api/allocations/{}/reverse", credit_a["allocation_ids"][0]),
        json!({"reason":"test"}),
        409,
    )
    .await;
    let state = state(&app, &t).await;
    assert_eq!(
        &state["ledger"].as_array().unwrap()[..3],
        orig.as_array().unwrap().as_slice()
    );
    assert_eq!(state["opening_corrections"].as_array().unwrap().len(), 3);
    let snap = get(&app, &t, &format!("/api/books/day?day={}", day(0))).await;
    assert_eq!(snap["opening_balance_cents"], 6000);
    assert_eq!(snap["adjustments_cents"], 0);
    let prod = get(
        &app,
        &t,
        &format!(
            "/api/reports/production?date_from={}&date_to={}",
            day(0),
            day(0)
        ),
    )
    .await;
    assert_eq!(prod["summary"]["account_change_cents"], 6000);
    assert_eq!(prod["summary"]["net_production_cents"], 0);
}
#[tokio::test]
async fn balances_protect_reconciliation_and_block_generic_entries_and_closed_dates() {
    let (app, t, _) = demo_with_admin().await;
    import_family(&app, &t).await;
    let mut v = data();
    v["source_total_cents"] = json!(13501);
    api(&app, &t, PREVIEW, v, 409).await;
    let mut v = data();
    v["cutover"] = json!(day(2));
    api(&app, &t, PREVIEW, v, 422).await;
    let mut v = data();
    v["rows"][1]["line_id"] = json!("INV01");
    api(&app, &t, PREVIEW, v, 422).await;
    let mut v = data();
    v["rows"][1]["external_id"] = json!("other");
    api(&app, &t, PREVIEW, v, 422).await;
    let body = review(&app, &t, data(), "stale").await;
    let mut invalid = body.clone();
    invalid["digest"] = json!("wrong");
    api(&app, &t, APPLY, invalid, 409).await;
    for mut extra in [
        json!({"kind":" opening "}),
        json!({"kind":"adjustment","opening_adjustment_id":1}),
        json!({"kind":"charge","aging_date":day(1)}),
    ] {
        extra["amount_cents"] = json!(500);
        extra["patient_id"] = json!(1);
        extra["description"] = json!("Manual post");
        call(&app, &t, "/api/ledger", extra, 422).await;
    }
    let billing = demo_staff(&app, &t, "billing").await;
    api(&app, &billing, PREVIEW, data(), 403).await;
    api(&app, &billing, APPLY, body.clone(), 403).await;
    let snapshot = get(&app, &t, &format!("/api/books/day?day={}", day(0))).await;
    call(&app,&t,"/api/books/close",json!({"day":day(0),"request_id":"closeout-reference-001","last_id":null,"snapshot":snapshot,"counted_cents":0,"confirm":true}),201).await;
    api(&app, &t, APPLY, body, 409).await;
    assert_eq!(state(&app, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn balances_do_not_consume_allocated_funds_and_recheck_account_at_posting() {
    let (app, t, _) = demo_with_admin().await;
    import_family(&app, &t).await;
    let run = post(&app, &t, data(), "batch").await;
    let line = &run["items"][0];
    let stale = review(&app, &t, correction(line, 2500), "stale").await;
    let payment=call(&app,&t,"/api/ledger",json!({"patient_id":line["patient_id"],"kind":"payment","amount_cents":2000,"description":"Cash"}),201).await;
    call(&app,&t,"/api/allocations/create",json!({"patient_id":line["patient_id"],"charge_id":line["ledger_id"],"credit_id":payment["id"],"amount_cents":2000}),201).await;
    api(&app, &t, APPLY, stale, 409).await;
    api(&app, &t, PREVIEW, correction(line, 1000), 409).await;
    let changed = post(&app, &t, correction(line, 2000), "valid").await;
    assert_eq!(changed["after_cents"], 10000);
    let final_state = state(&app, &t).await;
    assert_eq!(
        final_state["opening_corrections"].as_array().unwrap().len(),
        1
    );
}
#[tokio::test]
async fn balances_can_move_an_opening_credit_only_once_inside_the_family() {
    let (app, t, _) = demo_with_admin().await;
    import_family(&app, &t).await;
    let batch = post(&app, &t, data(), "batch").await;
    let credit = &batch["items"][2];
    let head = &batch["items"][0]["patient_id"];
    let mut action = json!({"guarantor_id":head,"from_id":credit["patient_id"],"to_id":head,"credit_id":credit["ledger_id"],
 "amount_cents":1000,"reason":"Apply to household","request_id":"opening-transfer-demo-0001","confirm":true});
    call(&app, &t, "/api/cashier/transfer", action.clone(), 201).await;
    action["request_id"] = json!("opening-transfer-demo-0002");
    call(&app, &t, "/api/cashier/transfer", action, 409).await;
    api(&app, &t, PREVIEW, correction(credit, 0), 409).await;
    assert_eq!(account(&app, &t, head, 0).await["balance_cents"], 13500);
    assert_eq!(
        account(&app, &t, &credit["patient_id"], 0).await["balance_cents"],
        0
    );
}
