use super::*;
async fn save(app: &Router, path: &str, v: Value) -> Value {
    let (s, out) = request(app, "POST", path, v).await;
    assert!(s.is_success(), "{path}: {s} {out}");
    out
}
async fn state(app: &Router) -> Value {
    request(app, "GET", "/api/state", json!(null)).await.1
}
async fn account(app: &Router, p: i64) -> Value {
    request(
        app,
        "GET",
        &format!("/api/patients/{p}/account"),
        json!(null),
    )
    .await
    .1
}
async fn entry(app: &Router, p: i64, amount: i64) -> Value {
    save(app,"/api/ledger",json!({"patient_id":p,"kind":if amount<0 {"payment"}else{"charge"},"amount_cents":amount,"description":"Example"})).await
}
async fn family(app: &Router) -> (i64, i64) {
    let p = patient(app, "Guarantor").await;
    let m = save(
        app,
        "/api/patients",
        json!({"name":"Dependent","guarantor_id":p}),
    )
    .await;
    (p, m["id"].as_i64().unwrap())
}
fn payment(head: i64, splits: Value, total: i64) -> Value {
    json!({"request_id":"Checkout-request-0001","guarantor_id":head,"paid_by":"Example","reference":"Paper-001","method":"check",
       "received_on":Local::now().date_naive(),"splits":splits,"amount_cents":total})
}
const CHECKOUT: &str = "/api/cashier/checkout";
const PREVIEW: &str = "/api/cashier/checkout/preview";
const TRANSFER: &str = "/api/cashier/transfer";
const RUNS: &str = "/api/cashier/statement-runs";
const EVENTS: &str = "/api/cashier/collections";
#[tokio::test]
async fn checkout_confirms_a_live_quote_and_posts_one_payment_per_family_member() {
    let app = test_app();
    let (p, m) = family(&app).await;
    let a = entry(&app, p, 4000).await;
    let b = entry(&app, p, 6000).await;
    let c = entry(&app, m, 2000).await;
    let before = state(&app).await;
    let q = payment(
        p,
        json!([{"patient_id":p,"amount_cents":7500,"mode":"oldest"},
       {"patient_id":m,"amount_cents":3000,"mode":"manual","allocations":[{"charge_id":c["id"],"amount_cents":1500}]}]),
        10500,
    );
    let quote = save(&app, PREVIEW, q.clone()).await;
    assert_eq!(quote["unallocated_cents"], 1500);
    assert_eq!(quote["splits"][0]["allocations"][0]["charge_id"], a["id"]);
    assert_eq!(quote["splits"][0]["allocations"][1]["charge_id"], b["id"]);
    assert_eq!(quote["splits"][0]["allocations"][1]["amount_cents"], 3500);
    assert_eq!(state(&app).await, before);
    let confirm = json!({"request":q,"review":quote,"confirm":true});
    let receipt = save(&app, CHECKOUT, confirm.clone()).await;
    assert_eq!(save(&app, CHECKOUT, confirm.clone()).await, receipt);
    let mut spoofed = confirm.clone();
    spoofed["request"]["paid_by"] = json!("Someone else");
    assert_eq!(request(&app, "POST", CHECKOUT, spoofed).await.0, 409);
    assert_eq!(account(&app, p).await["balance_cents"], 2500);
    assert_eq!(account(&app, m).await["balance_cents"], -1000);
    let s = state(&app).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 5);
    assert_eq!(s["ledger"][3]["payment_method"], "check");
    assert_eq!(s["allocations"].as_array().unwrap().len(), 3);
    assert_eq!(s["family_receipts"].as_array().unwrap().len(), 1);
    let mut duplicate = q.clone();
    duplicate["request_id"] = json!("Different-key-0001");
    assert_eq!(request(&app, "POST", PREVIEW, duplicate).await.0, 409);
}

#[tokio::test]
async fn checkout_rejects_unrelated_charges_new_balances_and_duplicate_splits_without_writes() {
    let app = test_app();
    let (p, m) = family(&app).await;
    let other = patient(&app, "Unrelated").await;
    let a = entry(&app, p, 5000).await;
    let before = state(&app).await;
    let q = payment(
        p,
        json!([{"patient_id":m,"amount_cents":1000,"mode":"oldest"}]),
        1000,
    );
    for splits in [
        json!([{"patient_id":other,"amount_cents":1000,"mode":"oldest"}]),
        json!([{"patient_id":p,"amount_cents":600,"mode":"oldest"},{"patient_id":p,"amount_cents":400,"mode":"unallocated"}]),
        json!([{"patient_id":p,"amount_cents":2000,"mode":"oldest"}]),
        json!([{"patient_id":m,"amount_cents":1000,"mode":"manual","allocations":[{"charge_id":a["id"],"amount_cents":1000}]}]),
    ] {
        assert!(
            request(&app, "POST", PREVIEW, payment(p, splits, 1000))
                .await
                .0
                .is_client_error()
        );
    }
    assert_eq!(state(&app).await, before);
    let review = save(&app, PREVIEW, q.clone()).await;
    entry(&app, m, 1100).await;
    let current = state(&app).await;
    assert_eq!(
        request(
            &app,
            "POST",
            CHECKOUT,
            json!({"request":q,"review":review,"confirm":true})
        )
        .await
        .0,
        409
    );
    assert_eq!(current, state(&app).await);
}

#[tokio::test]
async fn family_credit_moves_once_by_offsetting_adjustments_and_cannot_be_released_twice() {
    let app = test_app();
    let (p, m) = family(&app).await;
    let other = patient(&app, "Unrelated").await;
    let credit = entry(&app, p, -7000).await;
    entry(&app, m, 6500).await;
    let mut action = json!({"guarantor_id":p,"from_id":p,"to_id":other,"credit_id":credit["id"],"amount_cents":5000,"reason":"Family request","request_id":"Family-transfer-100","confirm":true});
    assert_eq!(request(&app, "POST", TRANSFER, action.clone()).await.0, 409);
    action["to_id"] = json!(m);
    let transfer = save(&app, TRANSFER, action.clone()).await;
    assert_eq!(save(&app, TRANSFER, action.clone()).await, transfer);
    action["request_id"] = json!("Family-transfer-101");
    assert_eq!(request(&app, "POST", TRANSFER, action).await.0, 409);
    assert_eq!(account(&app, p).await["balance_cents"], -2000);
    assert_eq!(account(&app, m).await["balance_cents"], 1500);
    assert_eq!(
        request(
            &app,
            "POST",
            &format!("/api/allocations/{}/reverse", transfer["allocation_id"]),
            json!({"reason":"Duplicate release"})
        )
        .await
        .0,
        409
    );
    let s = state(&app).await;
    assert_eq!(s["ledger"][0], credit);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 4);
    assert_eq!(s["ledger"][2]["amount_cents"], 5000);
    assert_eq!(s["ledger"][3]["amount_cents"], -5000);
}
#[tokio::test]
async fn a_hold_blocks_the_entire_run_and_promise_history_does_not_lift_it() {
    let app = test_app();
    let (p, m) = family(&app).await;
    let today = Local::now().date_naive();
    let a = entry(&app, p, 4300).await;
    let b = entry(&app, m, 2000).await;
    let mut batch = json!({"request_id":"Statement-group-100","reference":"January","confirm":true,"as_of":today,
        "items":[{"patient_id":p,"balance_cents":4300,"last_entry_id":a["id"]},{"patient_id":m,"balance_cents":2000,"last_entry_id":b["id"]}]});
    let mut activity = json!({"request_id":"Collections-group-2","patient_id":m,"status":"hold","note":"Review a question","expected_balance_cents":2000});
    let hold = save(&app, EVENTS, activity.clone()).await;
    activity["request_id"] = json!("Collections-group-3");
    activity["last_id"] = hold["id"].clone();
    activity["status"] = json!("promised");
    activity["promise_cents"] = json!(1400);
    activity["due_date"] = json!(today);
    let promise = save(&app, EVENTS, activity.clone()).await;
    assert_eq!(promise["hold"], true);
    assert!(promise["task_id"].is_number());
    let before = state(&app).await;
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/statements/create",
            json!({"patient_id":m})
        )
        .await
        .0,
        409
    );
    assert_eq!(request(&app, "POST", RUNS, batch.clone()).await.0, 409);
    assert_eq!(state(&app).await, before);
    let release=save(&app,EVENTS,json!({"request_id":"Collections-group-4","patient_id":m,"status":"released","note":"Question resolved","expected_balance_cents":2000,"last_id":promise["id"]})).await;
    batch["items"][1]["last_event_id"] = release["id"].clone();
    let run = save(&app, RUNS, batch.clone()).await;
    assert_eq!(save(&app, RUNS, batch.clone()).await, run);
    assert_eq!(run["total_cents"], 6300);
    let printed = save(
        &app,
        &format!("{RUNS}/{}/status", run["id"]),
        json!({"revision":1,"status":"printed","note":"Printed in office"}),
    )
    .await;
    assert_eq!(printed["revision"], 2);
    assert_eq!(
        request(
            &app,
            "POST",
            &format!("{RUNS}/{}/status", run["id"]),
            json!({"revision":1,"status":"delivered","note":"Stale"})
        )
        .await
        .0,
        409
    );
    let s = state(&app).await;
    assert_eq!(s["statements"].as_array().unwrap().len(), 2);
    assert_eq!(s["ledger"], before["ledger"]);
    entry(&app, p, -300).await;
    assert_eq!(state(&app).await["statements"], s["statements"]);
}
