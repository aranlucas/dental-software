use super::*;
const VENDOR: &str = "/api/supplies/suppliers";
const ITEM: &str = "/api/supplies/items";
const ORDER: &str = "/api/supplies/orders";
const OPENING: &str = "/api/supplies/opening";
const HOLD: &str = "/api/supplies/holds";
const MOVE: &str = "/api/supplies/move";
const USE: &str = "/api/supplies/use";
const BILL: &str = "/api/supplies/invoices";
async fn call(app: &Router, path: &str, input: Value, status: u16) -> Value {
    let (s, v) = request(
        app,
        if input.is_null() { "GET" } else { "POST" },
        path,
        input,
    )
    .await;
    assert_eq!(s, status, "{path} {v}");
    v
}
async fn create(app: &Router, path: &str, v: Value) -> Value {
    call(app, path, v, 201).await
}
async fn state(app: &Router) -> Value {
    call(app, "/api/state", Value::Null, 200).await
}
fn today() -> NaiveDate {
    Local::now().date_naive()
}
fn item_fields(vendor: i64) -> Value {
    json!({"name":"Box of gloves","sku":"G-1","barcode":"009900","supplier_id":vendor,"supplier_sku":"A11","unit":"box","category":"PPE",
        "unit_cents":900,"reorder":2,"target":10,"location":"Store","active":true,"track_expiry":true})
}
async fn catalog(app: &Router) -> (i64, i64) {
    let vendor = create(
        app,
        VENDOR,
        json!({"name":"Fictional supplier","active":true}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let id = create(app, ITEM, item_fields(vendor)).await["id"]
        .as_i64()
        .unwrap();
    (vendor, id)
}
fn order(vendor: i64, id: i64) -> Value {
    json!({"reference":"PO-001","request_id":"order-request-001","supplier_id":vendor,"expected":today(),"destination":"Front desk",
        "items":[{"item_id":id,"quantity":6,"unit_cents":1000,"revision":1}]})
}
async fn ordered(app: &Router, vendor: i64, id: i64) -> i64 {
    let draft = create(app, ORDER, order(vendor, id)).await;
    let oid = draft["id"].as_i64().unwrap();
    let placed = call(
        app,
        &format!("{ORDER}/{oid}/status"),
        json!({"revision":1,"status":"ordered","note":"Manual order","confirm":true}),
        200,
    )
    .await;
    assert_eq!(placed["total_cents"], 6000);
    oid
}
fn packing(item: i64) -> Value {
    json!({"request_id":"shipping-note-001","reference":"Slip A1","revision":2,"lines":[{"item_id":item,"quantity":4,"batch":"A","expiry":"2099-01-01","location":"Supply closet"}],"confirm":true})
}
#[tokio::test]
async fn an_invalid_delivery_rolls_back_every_lot_and_over_receipt_rejects_the_batch() {
    let app = test_app();
    let (vendor, item) = catalog(&app).await;
    let id = ordered(&app, vendor, item).await;
    let endpoint = format!("{ORDER}/{id}/receive");
    let initial = state(&app).await;
    let mut attempt = packing(item);
    let mut invalid = attempt["lines"][0].clone();
    invalid["quantity"] = json!(2);
    invalid["expiry"] = json!("2098-01-01");
    attempt["lines"].as_array_mut().unwrap().push(invalid);
    call(&app, &endpoint, attempt.clone(), 409).await;
    assert_eq!(initial, state(&app).await);
    attempt["lines"][1]["batch"] = json!("B");
    attempt["lines"][1]["quantity"] = json!(3);
    call(&app, &endpoint, attempt, 409).await;
    assert_eq!(initial, state(&app).await);
    let one = create(&app, &endpoint, packing(item)).await;
    assert_eq!(call(&app, &endpoint, packing(item), 200).await, one);
    assert_eq!(one["total_cents"], 4000);
    assert_eq!(state(&app).await["supply_orders"][0]["status"], "partial");
    let mut next = packing(item);
    next["request_id"] = json!("shipping-note-002");
    next["lines"][0]["quantity"] = json!(2);
    next["reference"] = json!("Slip B2");
    call(&app, &endpoint, next.clone(), 409).await;
    next["revision"] = json!(3);
    create(&app, &endpoint, next).await;
    let s = state(&app).await;
    assert_eq!(s["supply_orders"][0]["status"], "received");
    assert_eq!(s["supply_orders"][0]["lines"][0]["received"], 6);
    assert_eq!(s["supply_lots"].as_array().unwrap().len(), 2);
    assert_eq!(s["supply_moves"].as_array().unwrap().len(), 2);
    assert_eq!(s["ledger"], json!([]));
}
fn opening(item: i64) -> Value {
    json!({"item_id":item,"request_id":"opening-stock-001","unit_cents":850,"quantity":12,"batch":"G1","expiry":"2099-01-01","location":"Storage","note":"Counted"})
}
#[tokio::test]
async fn consumption_checks_expiry_patient_ownership_holds_at_all_locations_and_revisions() {
    let app = test_app();
    let (_, item) = catalog(&app).await;
    let p = patient(&app, "Alex").await;
    let q = patient(&app, "Jamie").await;
    let proc = create(
        &app,
        "/api/procedures",
        json!({"patient_id":q,"description":"Sample","code":"TEST","fee_cents":100}),
    )
    .await;
    let opened = create(&app, OPENING, opening(item)).await;
    let lot = &opened["lot_id"];
    let mut shift = json!({"lot_id":lot,"kind":"transfer","location":"Chair one","quantity":13,"note":"Move to room","revision":1,"request_id":"transfer-stock-01"});
    call(&app, MOVE, shift.clone(), 409).await;
    shift["quantity"] = json!(5);
    let dest = create(&app, MOVE, shift).await;
    assert_eq!(dest["quantity_after"], 7);
    let second = &dest["destination_lot_id"];
    let mut hold = json!({"lot_id":lot,"held":true,"reason":"Check packaging","request_id":"stock-hold-00001"});
    let held = create(&app, HOLD, hold.clone()).await;
    let mut consume = json!({"lot_id":second,"revision":1,"patient_id":p,"quantity":1,"request_id":"use-stock-000001"});
    call(&app, USE, consume.clone(), 409).await;
    hold["held"] = json!(false);
    hold["request_id"] = json!("release-stock-0001");
    call(&app, HOLD, hold.clone(), 409).await;
    hold["last_id"] = held["id"].clone();
    create(&app, HOLD, hold).await;
    consume["procedure_id"] = proc["id"].clone();
    call(&app, USE, consume.clone(), 422).await;
    consume["patient_id"] = json!(q);
    let result = create(&app, USE, consume.clone()).await;
    assert_eq!(result["quantity_after"], 4);
    assert_eq!(call(&app, USE, consume.clone(), 200).await, result);
    consume["request_id"] = json!("use-stock-000002");
    call(&app, USE, consume.clone(), 409).await;
    let mut old = opening(item);
    old["batch"] = json!("Old");
    old["request_id"] = json!("old-stock-0000001");
    old["expiry"] = json!("2019-01-01");
    consume["lot_id"] = create(&app, OPENING, old).await["lot_id"].clone();
    call(&app, USE, consume, 409).await;
    let s = state(&app).await;
    assert_eq!(s["supply_lots"][0]["quantity"], 7);
    assert_eq!(s["supply_lots"][1]["quantity"], 4);
    assert_eq!(s["supply_lots"][1]["unit_cents"], 850);
    assert_eq!(s["procedures"][0], proc);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn catalog_rejects_duplicate_barcodes_and_keeps_frozen_order_costs() {
    let app = test_app();
    let (vendor, item) = catalog(&app).await;
    let mut data = item_fields(vendor);
    data["sku"] = json!("B-2");
    call(&app, ITEM, data, 409).await;
    let oid = ordered(&app, vendor, item).await;
    let mut edit = item_fields(vendor);
    edit["id"] = json!(item);
    edit["revision"] = json!(1);
    edit["unit_cents"] = json!(1800);
    call(&app, ITEM, edit.clone(), 200).await;
    call(&app, ITEM, edit.clone(), 409).await;
    edit["revision"] = json!(2);
    edit["active"] = json!(false);
    call(&app, ITEM, edit, 409).await;
    let receipt = create(&app, &format!("{ORDER}/{oid}/receive"), packing(item)).await;
    assert_eq!(receipt["total_cents"], 4000);
    let status = call(
        &app,
        &format!("{ORDER}/{oid}/status"),
        json!({"revision":3,"status":"closed","confirm":true,"note":"Backorder cancelled"}),
        200,
    )
    .await;
    assert_eq!(status["status"], "closed");
    assert_eq!(status["lines"][0]["received"], 4);
    let s = state(&app).await;
    assert_eq!(
        s["supply_items"][0]["events"][0]["prior"]["unit_cents"],
        900
    );
}
async fn period(app: &Router) -> Value {
    call(
        app,
        &format!("/api/books/period?from={}&to={}", today(), today()),
        Value::Null,
        200,
    )
    .await
}
#[tokio::test]
async fn matching_packing_slips_and_reversing_payables_preserves_the_patient_subledger() {
    let app = test_app();
    let (vendor, item) = catalog(&app).await;
    let oid = ordered(&app, vendor, item).await;
    let receipt = create(&app, &format!("{ORDER}/{oid}/receive"), packing(item)).await;
    let mut bill = json!({"supplier_id":vendor,"request_id":"invoice-stock-001","reference":"Vendor 100","receipt_ids":[receipt["id"]],
        "day":today(),"due":today(),"charges_cents":200,"total_cents":4201,"confirm":true});
    let initial = state(&app).await;
    call(&app, BILL, bill.clone(), 409).await;
    assert_eq!(state(&app).await, initial);
    bill["total_cents"] = json!(4200);
    let invoice = create(&app, BILL, bill.clone()).await;
    assert_eq!(period(&app).await["expense_cents"], 4200);
    assert_eq!(period(&app).await["liabilities_cents"], 4200);
    let path = format!("/api/books/journal/{}/reverse", invoice["journal_id"]);
    call(&app,&path,json!({"request_id":"separate-reverse-1","day":today(),"reference":"Wrong reversal","memo":"Should fail"}),409).await;
    bill["request_id"] = json!("invoice-stock-002");
    bill["reference"] = json!("Vendor 101");
    call(&app, BILL, bill.clone(), 409).await;
    let endpoint = format!("{BILL}/{}/settle", invoice["id"]);
    let mut amount = json!({"request_id":"payment-stock-001","revision":1,"kind":"payment","day":today(),"reference":"Check A","amount_cents":2000,
        "bank":"1200","note":"Partial","confirm":true});
    let old = state(&app).await;
    call(&app, &endpoint, amount.clone(), 422).await;
    assert_eq!(old, state(&app).await);
    amount["bank"] = json!("1000");
    let payment = create(&app, &endpoint, amount).await;
    let view = period(&app).await;
    assert_eq!(view["liabilities_cents"], 2200);
    assert_eq!(view["assets_cents"], -2000);
    let mut cancel = json!({"request_id":"void-stock-00001","revision":2,"kind":"void","day":today(),"reference":"Void INV","amount_cents":4200,"note":"Error","confirm":true});
    call(&app, &endpoint, cancel.clone(), 409).await;
    create(&app,&endpoint,json!({"request_id":"reverse-stock-001","revision":2,"kind":"reverse","payment_id":payment["id"],"day":today(),"reference":"Check return","amount_cents":2000,"note":"Correction","confirm":true})).await;
    cancel["revision"] = json!(3);
    create(&app, &endpoint, cancel).await;
    assert_eq!(period(&app).await["expense_cents"], 0);
    assert_eq!(period(&app).await["liabilities_cents"], 0);
    create(&app, BILL, bill).await;
    let s = state(&app).await;
    assert_eq!(s["ledger"], json!([]));
    assert_eq!(s["journal_entries"].as_array().unwrap().len(), 5);
    assert_eq!(s["supply_lots"][0]["quantity"], 4);
}
#[tokio::test]
async fn clinicians_can_log_use_and_place_holds_but_cannot_release_or_pay() {
    let (app, admin, _) = demo_with_admin().await;
    let vendor = authenticated_request(
        &app,
        &admin,
        "POST",
        VENDOR,
        json!({"name":"Sample","active":true}),
    )
    .await
    .1;
    let item = authenticated_request(
        &app,
        &admin,
        "POST",
        ITEM,
        item_fields(vendor["id"].as_i64().unwrap()),
    )
    .await
    .1;
    let record = authenticated_request(
        &app,
        &admin,
        "POST",
        OPENING,
        opening(item["id"].as_i64().unwrap()),
    )
    .await
    .1;
    let clin = demo_staff(&app, &admin, "clinician").await;
    let use_one = json!({"request_id":"issue-by-clinician","lot_id":record["lot_id"],"revision":1,"quantity":1,"patient_id":1});
    assert_eq!(
        authenticated_request(&app, &clin, "POST", USE, use_one.clone())
            .await
            .0,
        201
    );
    let hold = json!({"lot_id":record["lot_id"],"held":true,"reason":"Review","request_id":"hold-by-clinician"});
    let (status, held) = authenticated_request(&app, &clin, "POST", HOLD, hold).await;
    assert_eq!(status, 201);
    let release = json!({"lot_id":record["lot_id"],"held":false,"reason":"Release","request_id":"release-clinician","last_id":held["id"]});
    for (path, request) in [
        (HOLD, release),
        (BILL, json!({})),
        (MOVE, json!({})),
        (ITEM, json!({})),
    ] {
        assert_eq!(
            authenticated_request(&app, &clin, "POST", path, request)
                .await
                .0,
            403
        );
    }
    for role in ["billing", "receptionist", "read_only"] {
        let t = demo_staff(&app, &admin, role).await;
        assert_eq!(
            authenticated_request(&app, &t, "POST", USE, use_one.clone())
                .await
                .0,
            403
        );
        let s = authenticated_request(&app, &t, "GET", "/api/state", Value::Null)
            .await
            .1;
        if role != "read_only" {
            assert_eq!(s["supply_moves"], json!([]));
            assert_eq!(s["supply_holds"], json!([]));
        }
    }
}
