use super::*;

fn same_batch(l: &Value, item: i64, number: &str) -> bool {
    l["item_id"] == item && matches_key(l, "batch", number)
}
pub(super) fn last_hold(c: &Connection, item: i64, batch: &str) -> ApiResult<Option<Value>> {
    Ok(list(c, "supply_holds")?
        .into_iter()
        .rfind(|h| same_batch(h, item, batch)))
}
/// Each receipt or transfer keeps its own balance and original unit cost.
/// The manufacturer lot number joins matching batches across locations.
pub(super) fn add_lot(
    c: &Connection,
    item: &Value,
    line: &Value,
    unit_cost: i64,
    receipt: Option<i64>,
    source: Option<i64>,
) -> ApiResult<Value> {
    let id = integer(item, "id")?;
    let batch = short(line, "batch")?;
    let expiry = optional(line, "expiry")?;
    if item["track_expiry"] == true && expiry.is_empty() {
        return Err(bad("This item requires an expiration date"));
    }
    if !expiry.is_empty() {
        canonical_day(expiry)?;
    }
    for existing in list(c, "supply_lots")?
        .iter()
        .filter(|l| same_batch(l, id, batch))
    {
        if existing["expiry"] != expiry {
            return Err(conflict(
                "The same item and lot must share one expiration date",
            ));
        }
    }
    let quantity = count(line, "quantity", false)?;
    let location = short(line, "location")?;
    workflow::create(
        c,
        "supply_lots",
        json!({"item_id":id,"sku":item["sku"],"name":item["name"],"unit":item["unit"],
        "quantity":quantity,"original_quantity":quantity,"batch":batch,"location":location,"expiry":expiry,"unit_cents":unit_cost,
        "receipt_id":receipt,"transferred_from":source}),
    )
}
pub(super) fn movement(lot: &Value, kind: &str, prior: i64, quantity: i64) -> Value {
    json!({"item_id":lot["item_id"],"lot_id":lot["id"],"batch":lot["batch"],"name":lot["name"],"unit":lot["unit"],
        "kind":kind,"location":lot["location"],"quantity_before":prior,"quantity_after":quantity,"change":quantity-prior,"unit_cents":lot["unit_cents"]})
}
pub(super) fn receive(c: &Connection, lot: &Value) -> ApiResult<()> {
    let mut moved = movement(lot, "receipt", 0, integer(lot, "quantity")?);
    moved["receipt_id"] = lot["receipt_id"].clone();
    sites::movement(c, moved)?;
    Ok(())
}
pub(super) async fn opening(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "item_id",
            "quantity",
            "batch",
            "expiry",
            "location",
            "note",
            "unit_cents",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "supply_moves", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let item = active_record(&tx, "supply_items", integer(&v, "item_id")?)?;
    let unit_cost = cashier::positive(&v, "unit_cents")?;
    let lot = add_lot(&tx, &item, &v, unit_cost, None, None)?;
    let mut moved = movement(&lot, "opening", 0, integer(&lot, "quantity")?);
    moved["note"] = json!(text(&v, "note")?);
    moved["request"] = v;
    let out = sites::movement(&tx, moved)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}

pub(super) async fn consume(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "lot_id",
            "revision",
            "quantity",
            "patient_id",
            "appointment_id",
            "procedure_id",
            "note",
        ],
    )?;
    v["kind"] = json!("use");
    apply_move(db, v)
}
pub(super) async fn change(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "lot_id",
            "revision",
            "quantity",
            "kind",
            "location",
            "note",
        ],
    )?;
    choice(&v, "kind", &["count", "transfer", "waste", "return"])?;
    apply_move(db, v)
}
fn apply_move(db: Db, v: Value) -> Created {
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "supply_moves", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let out = move_stock(&tx, v)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// Use the same patient, lot and stock checks inside the registering transaction.
pub(crate) fn issue_device(tx: &Connection, v: Value) -> ApiResult<Value> {
    if v["kind"] != "use" || v["quantity"] != 1 || v["patient_id"].as_i64().is_none() {
        return Err(bad("Issue one unit to the selected patient"));
    }
    if cashier::previous(tx, "supply_moves", &v)?.is_some() {
        return Err(conflict("Stock issue was already recorded"));
    }
    move_stock(tx, v)
}
pub(super) fn move_stock(tx: &Connection, v: Value) -> ApiResult<Value> {
    let lot_id = integer(&v, "lot_id")?;
    let mut lot = record(tx, "supply_lots", lot_id)?;
    check_revision(&lot, &v)?;
    let before = integer(&lot, "quantity")?;
    let kind = text(&v, "kind")?;
    let amount = count(&v, "quantity", kind == "count")?;
    let after = if kind == "count" {
        amount
    } else {
        before - amount
    };
    if after < 0 || after == before {
        return Err(conflict(
            "Check the available quantity and enter a different physical count",
        ));
    }
    let id = integer(&lot, "item_id")?;
    let item = active_record(tx, "supply_items", id)?;
    let mut moved = movement(&lot, kind, before, after);
    moved["note"] = json!(if kind == "use" {
        optional(&v, "note")?
    } else {
        text(&v, "note")?
    });
    if kind == "count" && v["count_id"].is_i64() {
        moved["count_id"] = v["count_id"].clone();
    }
    moved["request"] = v.clone();
    if kind == "use" {
        let expiry = optional(&lot, "expiry")?;
        if !expiry.is_empty() && canonical_day(expiry)? < Local::now().date_naive() {
            return Err(conflict("An expired lot cannot be issued"));
        }
        if last_hold(tx, id, text(&lot, "batch")?)?.is_some_and(|h| h["held"] == true) {
            return Err(conflict("The selected lot is on hold"));
        }
        if !v["patient_id"].is_null() {
            reference(tx, &v, "patient_id", "patients")?;
        }
        for (field, kind) in [
            ("procedure_id", "procedures"),
            ("appointment_id", "appointments"),
        ] {
            if let Some(link) = workflow::linked(tx, &v, field, kind)? {
                if link["status"] == "cancelled" || link["status"] == "declined" {
                    return Err(bad("Choose a current procedure or visit"));
                }
                moved[field] = link["id"].clone();
            }
        }
        moved["patient_id"] = v["patient_id"].clone();
    } else if kind == "dispatch" {
        moved["destination"] = v["destination"].clone();
        moved["transfer_id"] = v["transfer_id"].clone();
    } else if kind == "transfer" {
        let dest = short(&v, "location")?;
        if matches_key(&lot, "location", dest) {
            return Err(bad("Choose a different destination"));
        }
        if let (Some(from), Some(to)) = (
            sites::location(tx, text(&lot, "location")?)?,
            sites::location(tx, dest)?,
        ) && from["site_id"] != to["site_id"]
        {
            return Err(conflict(
                "Use Office transfers to dispatch stock to a different office.",
            ));
        }
        let line =
            json!({"quantity":amount,"batch":lot["batch"],"expiry":lot["expiry"],"location":dest});
        let added = add_lot(
            tx,
            &item,
            &line,
            integer(&lot, "unit_cents")?,
            lot["receipt_id"].as_i64(),
            Some(lot_id),
        )?;
        moved["destination"] = json!(dest);
        moved["destination_lot_id"] = added["id"].clone();
    }
    lot["quantity"] = json!(after);
    lot["revision"] = json!(integer(&lot, "revision")? + 1);
    save(tx, "supply_lots", lot_id, &lot)?;
    audit(tx, kind, "supply_lots", lot_id)?;
    sites::movement(tx, moved)
}

pub(super) async fn hold(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["request_id", "lot_id", "last_id", "held", "reason"])?;
    let held = v["held"]
        .as_bool()
        .ok_or_else(|| bad("Choose a hold or release"))?;
    if !held && auth::current_actor().is_some_and(|a| a.role != "admin") {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only an administrator can release a held lot".into(),
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "supply_holds", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let lot = record(&tx, "supply_lots", integer(&v, "lot_id")?)?;
    if !held && notices::blocked(&tx, &lot)? {
        return Err(conflict(
            "Close all open product notices for this lot before releasing its hold",
        ));
    }
    let prior = last_hold(&tx, integer(&lot, "item_id")?, text(&lot, "batch")?)?;
    if prior.as_ref().map(|p| &p["id"]).unwrap_or(&Value::Null) != &v["last_id"]
        || prior.is_some_and(|p| p["held"] == true) == held
    {
        return Err(conflict(
            "This lot's hold status changed. Refresh and review the lot.",
        ));
    }
    let out = workflow::create(
        &tx,
        "supply_holds",
        json!({"request":v,"item_id":lot["item_id"],"batch":lot["batch"],
        "held":held,"reason":text(&v,"reason")?,"previous_id":v["last_id"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
