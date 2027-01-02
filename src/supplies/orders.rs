use super::*;

pub(super) fn open(order: &Value) -> bool {
    matches!(
        order["status"].as_str(),
        Some("draft" | "ordered" | "partial")
    )
}
pub(super) async fn draft(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "supplier_id",
            "reference",
            "expected",
            "items",
            "note",
            "destination",
            "site_restock",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "supply_orders", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let restock = sites::check_order(&tx, &v)?;
    let supplier_id = integer(&v, "supplier_id")?;
    let supplier = active_record(&tx, "suppliers", supplier_id)?;
    let reference = short(&v, "reference")?;
    if list(&tx, "supply_orders")?
        .iter()
        .any(|o| matches_key(o, "reference", reference))
    {
        return Err(conflict("This purchase order reference is in use"));
    }
    let expected = canonical_day(text(&v, "expected")?)?;
    let mut ids = BTreeSet::new();
    let mut total = 0i64;
    let mut lines = vec![];
    for l in v["items"]
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(|| bad("Select 1–100 supplies"))?
    {
        object(
            l,
            &[
                "item_id",
                "revision",
                "quantity",
                "unit_cents",
                "supplier_sku",
            ],
        )?;
        let id = integer(l, "item_id")?;
        if !ids.insert(id) {
            return Err(bad("List each supply once on the order"));
        }
        let item = active_record(&tx, "supply_items", id)?;
        check_revision(&item, l)?;
        let price = cashier::positive(l, "unit_cents")?;
        let units = count(l, "quantity", false)?;
        total += price * units;
        if total > 1_000_000_000_000 {
            return Err(bad("Order exceeds the supported total"));
        }
        let sku = optional(l, "supplier_sku")?;
        if item["supplier_id"] != supplier_id && sku.is_empty() {
            return Err(bad("Enter the alternate supplier's product number"));
        }
        lines.push(json!({"item_id":id,"name":item["name"],"sku":item["sku"],"supplier_sku":sku,"unit":item["unit"],
            "quantity":units,"received":0,"unit_cents":price,"catalog_price_cents":item["unit_cents"]}));
    }
    let out = workflow::create(
        &tx,
        "supply_orders",
        json!({"request":v,"supplier_id":supplier_id,"site_restock":restock,
        "supplier":{"name":supplier["name"],"account":supplier["account"],"address":supplier["address"],"contact":supplier["contact"],"email":supplier["email"],"phone":supplier["phone"]},
        "destination":short(&v,"destination")?,"expected":expected,"reference":reference,"lines":lines,"total_cents":total,
        "status":"draft","events":[],"note":optional(&v,"note")?}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}

pub(super) async fn status(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&input, &["revision", "status", "note", "confirm"])?;
    require_confirmation(&input)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, "supply_orders", id)?;
    check_revision(&item, &input)?;
    let target = text(&input, "status")?;
    match (text(&item, "status")?, target) {
        ("draft", "ordered") => {
            active_record(&tx, "suppliers", integer(&item, "supplier_id")?)?;
            item["ordered_on"] = json!(Local::now().date_naive());
        }
        ("draft" | "ordered", "cancelled") | ("partial", "closed") => {}
        _ => return Err(conflict("This order cannot move to the selected status")),
    }
    workflow::transition(
        &tx,
        "supply_orders",
        &mut item,
        json!({"status":target,"note":text(&input,"note")?}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}

pub(super) async fn receive(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "revision",
            "request_id",
            "reference",
            "lines",
            "note",
            "confirm",
        ],
    )?;
    require_confirmation(&v)?;
    v["order_id"] = json!(id);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(previous) = cashier::previous(&tx, "supply_receipts", &v)? {
        return Ok((StatusCode::OK, Json(previous)));
    }
    let mut order = record(&tx, "supply_orders", id)?;
    check_revision(&order, &v)?;
    if !matches!(order["status"].as_str(), Some("ordered" | "partial")) {
        return Err(conflict(
            "Only placed orders with an open balance can receive stock",
        ));
    }
    let reference = short(&v, "reference")?;
    if list(&tx, "supply_receipts")?
        .iter()
        .any(|s| s["supplier_id"] == order["supplier_id"] && matches_key(s, "reference", reference))
    {
        return Err(conflict("Packing slip already received for this supplier"));
    }
    let lines = v["lines"]
        .as_array()
        .filter(|a| (1..=250).contains(&a.len()))
        .ok_or_else(|| bad("Choose the quantities being delivered"))?;
    let mut receipt = workflow::create(
        &tx,
        "supply_receipts",
        json!({"order_id":id,"supplier_id":order["supplier_id"],"request":v,
        "reference":reference,"received_on":Local::now().date_naive(),"note":optional(&v,"note")?}),
    )?;
    let receipt_id = integer(&receipt, "id")?;
    let office = order["site_restock"]["site_id"].as_i64();
    let pending = order["lines"]
        .as_array_mut()
        .ok_or_else(|| bad("Order has no items"))?;
    let mut received = vec![];
    let mut total = 0;
    for body in lines {
        object(
            body,
            &["item_id", "quantity", "batch", "expiry", "location"],
        )?;
        if let Some(id) = office
            && sites::location(&tx, short(body, "location")?)?.is_none_or(|p| p["site_id"] != id)
        {
            return Err(conflict(
                "Choose a storage location assigned to the office on this order.",
            ));
        }
        let item_id = integer(body, "item_id")?;
        let item = active_record(&tx, "supply_items", item_id)?;
        let line = pending
            .iter_mut()
            .find(|l| l["item_id"] == item_id)
            .ok_or_else(|| bad("The delivered item is outside this order"))?;
        let qty = count(body, "quantity", false)?;
        let new_qty = integer(line, "received")? + qty;
        if new_qty > integer(line, "quantity")? {
            return Err(conflict("Receipt exceeds units remaining on this order"));
        }
        line["received"] = json!(new_qty);
        let price = integer(line, "unit_cents")?;
        let lot = stock::add_lot(&tx, &item, body, price, Some(receipt_id), None)?;
        stock::receive(&tx, &lot)?;
        total += price * qty;
        received.push(json!({"item_id":item_id,"sku":line["sku"],"name":line["name"],"lot_id":lot["id"],"batch":lot["batch"],
        "quantity":qty,"unit_cents":price,"location":lot["location"],"expiry":lot["expiry"]}));
    }
    let status = if pending.iter().all(|l| l["quantity"] == l["received"]) {
        "received"
    } else {
        "partial"
    };
    receipt["lines"] = json!(received);
    receipt["total_cents"] = json!(total);
    save(&tx, "supply_receipts", receipt_id, &receipt)?;
    workflow::transition(
        &tx,
        "supply_orders",
        &mut order,
        json!({"status":status,"note":format!("Received packing slip {reference}"),"receipt_id":receipt_id}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
