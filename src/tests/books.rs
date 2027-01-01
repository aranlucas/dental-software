use super::*;
async fn call(app: &Router, path: &str, v: Value, status: u16) -> Value {
    let (s, r) = request(app, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, status, "{path}: {r}");
    r
}
async fn get(app: &Router, path: &str) -> Value {
    call(app, path, Value::Null, 200).await
}
async fn create(app: &Router, path: &str, v: Value) -> Value {
    call(app, path, v, 201).await
}
fn today() -> NaiveDate {
    Local::now().date_naive()
}
async fn period(app: &Router) -> Value {
    get(
        app,
        &format!("/api/books/period?from=2020-01-01&to={}", today()),
    )
    .await
}
async fn day(app: &Router) -> Value {
    get(app, &format!("/api/books/day?day={}", today())).await
}
async fn entry(app: &Router, p: i64, kind: &str, n: i64) -> Value {
    let mut v = json!({"patient_id":p,"kind":kind,"description":"Fictional","amount_cents":n});
    if kind == "payment" {
        v["payment_method"] = json!("cash");
    }
    create(app, "/api/ledger", v).await
}
fn deposit(ids: Value, total: i64) -> Value {
    json!({"request_id":"Deposit-0000000101","reference":"Bag 1","bank":"1000","day":today(),"ledger_ids":ids,"expected_cents":total,"confirm":true})
}
fn balance(s: &Value, code: &str) -> i64 {
    s["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code"] == code)
        .unwrap()["closing_cents"]
        .as_i64()
        .unwrap()
}
const DEPOSITS: &str = "/api/books/deposits";
const RECON: &str = "/api/books/reconcile";
const CLOSE: &str = "/api/books/close";
const JOURNAL: &str = "/api/books/journal";
fn journal(debit: &str, credit: &str, n: i64) -> Value {
    json!({"request_id":"Journal-2027-0001","reference":"Office costs","day":today(),"memo":"Example","lines":[{"account":debit,"amount_cents":n},{"account":credit,"amount_cents":-n}]})
}

#[tokio::test]
async fn receipts_and_refunds_can_be_deposited_once_with_a_traceable_reversal() {
    let app = test_app();
    let p = patient(&app, "P").await;
    let charge = entry(&app, p, "charge", 8500).await;
    let paid = entry(&app, p, "payment", 9000).await;
    let refunded=create(&app,"/api/refunds/create",json!({"patient_id":p,"payment_id":paid["id"],"request_id":"refund-sample-001","reason":"Change","amount_cents":500})).await;
    let ids = json!([paid["id"], refunded["refund_ledger_id"]]);
    let before = get(&app, "/api/state").await;
    call(&app, DEPOSITS, deposit(json!([charge["id"]]), 8500), 422).await;
    call(&app, DEPOSITS, deposit(ids.clone(), 8501), 409).await;
    assert_eq!(get(&app, "/api/state").await, before);
    let request = deposit(ids.clone(), 8500);
    let slip = create(&app, DEPOSITS, request.clone()).await;
    assert_eq!(slip["methods"]["cash"], 8500);
    assert_eq!(call(&app, DEPOSITS, request.clone(), 200).await, slip);
    let mut new = request.clone();
    new["request_id"] = json!("Deposit-0000000102");
    new["reference"] = json!("Bag 2");
    call(&app, DEPOSITS, new.clone(), 409).await;
    let view = period(&app).await;
    assert_eq!(balance(&view, "1000"), 8500);
    assert_eq!(balance(&view, "1100"), 0);
    assert_eq!(balance(&view, "1200"), 0);
    assert_eq!(view["income_cents"], 8500);
    assert_eq!(view["total_debits_cents"], view["total_credits_cents"]);
    let endpoint = format!("{DEPOSITS}/{}/void", slip["id"]);
    call(
        &app,
        &endpoint,
        json!({"revision":1,"reason":"Wrong bank"}),
        200,
    )
    .await;
    call(&app, &endpoint, json!({"revision":1,"reason":"Again"}), 409).await;
    assert_eq!(balance(&period(&app).await, "1100"), 8500);
    create(&app, DEPOSITS, new).await;
    assert_eq!(get(&app, "/api/state").await["ledger"], before["ledger"]);
    assert_eq!(day(&app).await["cash_cents"], 8500);
}
#[tokio::test]
async fn only_balanced_journals_can_post_and_an_offsetting_entry_preserves_the_original() {
    let app = test_app();
    let (status, _) = request(&app, "POST", JOURNAL, journal("1200", "1000", 800)).await;
    assert_eq!(status, 422);
    let mut wrong = journal("5000", "1000", 800);
    wrong["lines"][1]["amount_cents"] = json!(-799);
    call(&app, JOURNAL, wrong, 422).await;
    let a = create(
        &app,
        "/api/books/accounts",
        json!({"code":"5050","name":"Instruments","category":"expense"}),
    )
    .await;
    assert_eq!(a["controlled"], false);
    let orig = create(&app, JOURNAL, journal("5050", "1000", 800)).await;
    let view = period(&app).await;
    assert_eq!(view["expense_cents"], 800);
    assert_eq!(view["net_cents"], -800);
    assert_eq!(view["assets_cents"], view["equity_cents"]);
    let path = format!("{JOURNAL}/{}/reverse", orig["id"]);
    let mut correction = json!({"reference":"Undo sample","request_id":"Correction-014532","day":today(),"memo":"Wrong amount"});
    let undo = create(&app, &path, correction.clone()).await;
    assert_eq!(undo["reversal_of"], orig["id"]);
    assert_eq!(period(&app).await["net_cents"], 0);
    correction["request_id"] = json!("Correction-014533");
    call(&app, &path, correction, 409).await;
    let s = get(&app, "/api/state").await;
    assert_eq!(s["journal_entries"][0], orig);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn reconcile_checks_each_cleared_item_and_carries_unmatched_items_forward() {
    let app = test_app();
    let p = patient(&app, "P").await;
    let pay = entry(&app, p, "payment", 8000).await;
    let slip = create(&app, DEPOSITS, deposit(json!([pay["id"]]), 8000)).await;
    create(&app, JOURNAL, journal("5100", "1000", 150)).await;
    let lines = period(&app).await["pending"]["1000"]["lines"].clone();
    assert_eq!(lines.as_array().unwrap().len(), 2);
    let mut recon = json!({"request_id":"Reconcile-bank-01","bank":"1000","end":today(),"reference":"Month A","opening_cents":0,"closing_cents":7850,
        "keys":[format!("deposit-{}",slip["id"])],"confirm":true});
    call(&app, RECON, recon.clone(), 409).await;
    recon["closing_cents"] = json!(8000);
    let saved = create(&app, RECON, recon.clone()).await;
    assert_eq!(call(&app, RECON, recon, 200).await, saved);
    assert_eq!(
        period(&app).await["pending"]["1000"]["lines"][0]["amount_cents"],
        -150
    );
    call(
        &app,
        &format!("{DEPOSITS}/{}/void", slip["id"]),
        json!({"revision":1,"reason":"Stale"}),
        409,
    )
    .await;
    let mut another = journal("5300", "1000", 1000);
    another["reference"] = json!("Different charge");
    another["request_id"] = json!("Reconcile-bank-02");
    call(&app, JOURNAL, another, 409).await;
}

#[tokio::test]
async fn closeout_flags_late_entries_and_keeps_each_version() {
    let app = test_app();
    let p = patient(&app, "P").await;
    entry(&app, p, "payment", 8500).await;
    let mut input = json!({"day":today(),"request_id":"Closeout-bank-001","snapshot":day(&app).await,"counted_cents":8400,"confirm":true});
    call(&app, CLOSE, input.clone(), 422).await;
    input["note"] = json!("Count verified with a difference");
    let first = create(&app, CLOSE, input.clone()).await;
    assert_eq!(first["variance_cents"], -100);
    input["request_id"] = json!("Closeout-bank-002");
    input["last_id"] = first["id"].clone();
    entry(&app, p, "charge", 1000).await;
    call(&app, CLOSE, input.clone(), 409).await;
    input["snapshot"] = day(&app).await;
    let second = create(&app, CLOSE, input.clone()).await;
    assert_eq!(second["sequence"], 2);
    assert_eq!(second["snapshot"]["closing_balance_cents"], -7500);
    assert_eq!(get(&app, "/api/state").await["day_closeouts"][0], first);
}
#[tokio::test]
async fn admin_controls_journal_and_reconciliation_while_finance_can_post_a_deposit() {
    let (app, admin, _) = demo_with_admin().await;
    for role in ["receptionist", "billing", "read_only", "clinician"] {
        let t = demo_staff(&app, &admin, role).await;
        let (s, _) = authenticated_request(
            &app,
            &t,
            "GET",
            &format!("/api/books/day?day={}", today()),
            json!(null),
        )
        .await;
        assert_eq!(
            s.as_u16(),
            if matches!(role, "billing" | "read_only") {
                200
            } else {
                403
            }
        );
        for path in [JOURNAL, RECON, DEPOSITS, CLOSE] {
            let (s, _) = authenticated_request(&app, &t, "POST", path, json!({})).await;
            assert_eq!(
                s.as_u16(),
                if role == "billing" && [DEPOSITS, CLOSE].contains(&path) {
                    422
                } else {
                    403
                }
            );
        }
    }
}
#[tokio::test]
async fn a_void_of_an_outstanding_item_preserves_prior_books_and_prevents_backdated_reuse() {
    let app = test_app();
    let p = patient(&app, "Example").await;
    let payment=create(&app,"/api/ledger",json!({"patient_id":p,"description":"Example","kind":"payment","amount_cents":500,"service_date":"2020-01-01"})).await;
    let mut q = deposit(json!([payment["id"]]), 500);
    q["day"] = json!("2020-01-01");
    let slip = create(&app, DEPOSITS, q.clone()).await;
    let closed = json!({"reference":"Old statement","request_id":"old-statement-id-1","bank":"1000","last_id":null,"end":"2020-01-01","keys":[],"opening_cents":0,"closing_cents":0,"confirm":true});
    create(&app, RECON, closed).await;
    call(
        &app,
        &format!("{DEPOSITS}/{}/void", slip["id"]),
        json!({"revision":1,"reason":"Incorrect slip"}),
        200,
    )
    .await;
    let historical = get(&app, "/api/books/period?from=2020-01-01&to=2020-01-01").await;
    assert_eq!(balance(&historical, "1000"), 500);
    assert_eq!(balance(&period(&app).await, "1000"), 0);
    q["day"] = json!("2020-01-02");
    q["reference"] = json!("New slip");
    q["request_id"] = json!("Reissue-0000000101");
    call(&app, DEPOSITS, q.clone(), 409).await;
    q["day"] = json!(today());
    create(&app, DEPOSITS, q).await;
    assert_eq!(balance(&period(&app).await, "1000"), 500);
}

#[tokio::test]
async fn a_family_receipt_is_banked_as_a_single_unit() {
    let app = test_app();
    let p = patient(&app, "Parent").await;
    let m = create(
        &app,
        "/api/patients",
        json!({"name":"Child","guarantor_id":p}),
    )
    .await;
    let q = json!({"request_id":"family-0000000101","guarantor_id":p,"paid_by":"Example","reference":"Sample","method":"check","received_on":today(),"amount_cents":500,
    "splits":[{"patient_id":p,"amount_cents":300,"mode":"unallocated"},{"patient_id":m["id"],"amount_cents":200,"mode":"unallocated"}]});
    let preview = call(&app, "/api/cashier/checkout/preview", q.clone(), 200).await;
    let receipt = create(
        &app,
        "/api/cashier/checkout",
        json!({"request":q,"review":preview,"confirm":true}),
    )
    .await;
    let a = &receipt["entries"][0]["payment_id"];
    let b = &receipt["entries"][1]["payment_id"];
    call(&app, DEPOSITS, deposit(json!([a]), 300), 422).await;
    let slip = create(&app, DEPOSITS, deposit(json!([a, b]), 500)).await;
    assert_eq!(slip["methods"]["check"], 500);
}
