//! A request never reserves a lot. Dispatch moves units out of the source
//! balance once. Each unit can then be received, returned or written off.
//! Only physical arrivals create a new lot. No supplier or patient posting.
use super::*;
use workflow::{create, signed_attempt, transition};

pub(super) const TRANSFER: &str = "supply_transfers";
pub(super) const ACTION: &str = "supply_transfer_actions";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/site-transfers.js",
            asset(
                "text/javascript",
                include_str!("../../static/site-transfers.js"),
            ),
        )
        .route(
            "/site-transfers.css",
            asset("text/css", include_str!("../../static/site-transfers.css")),
        )
        .route("/api/supplies/transfers", post(request))
        .route("/api/supplies/transfers/action", post(change))
}

pub(super) fn open(row: &Value) -> bool {
    matches!(
        row["status"].as_str(),
        Some("requested" | "transit" | "partial")
    )
}
pub(super) fn check_location(c: &Connection, name: &str) -> ApiResult<()> {
    if list(c, TRANSFER)?.iter().any(|r| {
        open(r)
            && ["source", "destination"]
                .iter()
                .any(|k| matches_key(&r[*k], "location", name))
    }) {
        return Err(conflict(
            "Finish or withdraw the open stock transfers for this location first.",
        ));
    }
    Ok(())
}
pub(super) fn check_item(c: &Connection, id: i64) -> ApiResult<()> {
    if list(c, TRANSFER)?
        .iter()
        .any(|r| r["item_id"] == id && open(r))
    {
        return Err(conflict(
            "Finish or withdraw this supply's transfers before archiving it.",
        ));
    }
    Ok(())
}
fn place(c: &Connection, name: &str, assignment: &Value) -> ApiResult<Value> {
    let bin = sites::location(c, name)?
        .ok_or_else(|| conflict("Choose two assigned stock locations."))?;
    if bin["id"] != *assignment {
        return Err(conflict(
            "A storage assignment changed. Check both offices.",
        ));
    }
    let site = active_record(c, "office_sites", integer(&bin, "site_id")?)?;
    Ok(
        json!({"site_id":site["id"],"site_name":site["name"],"location":bin["location"],"assignment_id":bin["id"]}),
    )
}
fn blocked(c: &Connection, lot: &Value) -> ApiResult<bool> {
    let expires = optional(lot, "expiry")?;
    Ok(
        !expires.is_empty() && canonical_day(expires)? < Local::now().date_naive()
            || stock::last_hold(c, integer(lot, "item_id")?, text(lot, "batch")?)?
                .is_some_and(|h| h["held"] == true),
    )
}
fn available(c: &Connection, lot: &Value, qty: i64) -> ApiResult<()> {
    if blocked(c, lot)? || integer(lot, "quantity")? < qty {
        return Err(conflict(
            "The lot is on hold, expired or no longer has enough units.",
        ));
    }
    Ok(())
}
async fn request(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "request_id",
            "confirm",
            "lot_id",
            "revision",
            "quantity",
            "source_id",
            "destination",
            "destination_id",
            "due",
            "reason",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, TRANSFER, &v)?;
    if let Some(r) = replay {
        return Ok((StatusCode::OK, Json(r)));
    }
    let lot = record(&tx, "supply_lots", integer(&v, "lot_id")?)?;
    let item = active_record(&tx, "supply_items", integer(&lot, "item_id")?)?;
    check_revision(&lot, &v)?;
    let qty = count(&v, "quantity", false)?;
    available(&tx, &lot, qty)?;
    let from = place(&tx, text(&lot, "location")?, &v["source_id"])?;
    let to = place(&tx, short(&v, "destination")?, &v["destination_id"])?;
    if from["site_id"] == to["site_id"] {
        return Err(bad(
            "Select a destination at another office. Use Move stock for the same office.",
        ));
    }
    let due = canonical_day(text(&v, "due")?)?;
    if !(0..=365).contains(&(due - Local::now().date_naive()).num_days()) {
        return Err(bad(
            "Choose a due date from today through the next 365 days.",
        ));
    }
    let expires = optional(&lot, "expiry")?;
    if !expires.is_empty() && canonical_day(expires)? < due {
        return Err(bad("The lot expires before this transfer is due."));
    }
    if list(&tx, TRANSFER)?.iter().any(|r| {
        open(r) && r["lot_id"] == lot["id"] && r["destination"]["site_id"] == to["site_id"]
    }) {
        return Err(conflict(
            "There is an open transfer for this lot to the same office.",
        ));
    }
    let row = create(
        &tx,
        TRANSFER,
        json!({"item_id":item["id"],"name":item["name"],"sku":item["sku"],"unit":lot["unit"],"unit_cents":lot["unit_cents"],
        "lot_id":lot["id"],"lot_revision":lot["revision"],"batch":lot["batch"],"expiry":expires,"receipt_id":lot["receipt_id"],"source":from,"destination":to,
        "quantity":qty,"due":due,"reason":text(&v,"reason")?,"status":"requested","events":[],"pending":0,"received":0,"returned":0,"lost":0,
        "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(row)))
}
fn authorize(row: &Value, action: &str) -> ApiResult<()> {
    let actor = auth::actor_snapshot().ok_or_else(|| bad("Sign in again."))?;
    if actor["role"] == "admin"
        || actor["role"] == "clinician"
            && (action == "receive"
                || action == "withdraw" && row["recorded_by"]["id"] == actor["id"])
    {
        return Ok(());
    }
    Err(ApiError(StatusCode::FORBIDDEN,"Only an administrator can approve or reconcile a transfer. A clinician can receive a delivery or withdraw their own request.".into()))
}
fn dispatch(tx: &Connection, row: &mut Value, lot: &Value, v: &Value) -> ApiResult<Value> {
    let reference = short(v, "reference")?;
    if list(tx, TRANSFER)?
        .iter()
        .any(|r| matches_key(r, "reference", reference))
    {
        return Err(conflict("That dispatch reference has already been used."));
    }
    if lot["revision"] != v["lot_revision"] {
        return Err(conflict(
            "The source balance changed. Check the remaining units before dispatch.",
        ));
    }
    let qty = integer(row, "quantity")?;
    available(tx, lot, qty)?;
    let movement = stock::move_stock(
        tx,
        json!({"kind":"dispatch","lot_id":lot["id"],"revision":lot["revision"],"quantity":qty,"transfer_id":row["id"],
       "note":text(v,"reason")?,"destination":row["destination"]["location"]}),
    )?;
    row["pending"] = json!(qty);
    row["reference"] = json!(reference);
    row["dispatch_id"] = movement["id"].clone();
    row["dispatched_at"] = movement["created_at"].clone();
    Ok(movement)
}
fn arrive(
    tx: &Connection,
    row: &Value,
    source: &Value,
    v: &Value,
    returned: bool,
) -> ApiResult<Value> {
    let quarantine = blocked(tx, source)?;
    if v["unavailable"] != quarantine {
        return Err(conflict(
            "The lot hold or expiration changed. Recheck whether these units must stay unavailable.",
        ));
    }
    let item = active_record(tx, "supply_items", integer(source, "item_id")?)?;
    let dest = &row[if returned { "source" } else { "destination" }];
    let qty = count(v, "quantity", false)?;
    let lot = stock::add_lot(
        tx,
        &item,
        &json!({"quantity":qty,"location":dest["location"],"batch":source["batch"],"expiry":source["expiry"]}),
        integer(source, "unit_cents")?,
        source["receipt_id"].as_i64(),
        Some(integer(source, "id")?),
    )?;
    let mut movement = stock::movement(
        &lot,
        if returned {
            "transfer_return"
        } else {
            "transfer_receipt"
        },
        0,
        qty,
    );
    movement["transfer_id"] = row["id"].clone();
    movement["source_lot_id"] = source["id"].clone();
    movement["receipt_id"] = source["receipt_id"].clone();
    movement["note"] = json!(text(v, "reason")?);
    movement["unavailable"] = json!(quarantine);
    sites::movement(tx, movement)
}
fn reconcile(
    tx: &Connection,
    row: &mut Value,
    lot: &Value,
    v: &Value,
    action: &str,
) -> ApiResult<(&'static str, Value)> {
    let units = count(v, "quantity", false)?;
    let pending = integer(row, "pending")? - units;
    if pending < 0 {
        return Err(conflict("This exceeds the units still in transit."));
    }
    let (field, movement) = match action {
        "receive" => ("received", arrive(tx, row, lot, v, false)?),
        "return" => ("returned", arrive(tx, row, lot, v, true)?),
        "loss" => ("lost", Value::Null),
        _ => return Err(bad("Choose how to reconcile the shipment.")),
    };
    row["pending"] = json!(pending);
    row[field] = json!(integer(row, field)? + units);
    let status = if pending > 0 {
        "partial"
    } else if row["received"] == row["quantity"] {
        "received"
    } else {
        "resolved"
    };
    Ok((status, movement))
}
async fn change(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    let action = text(&v, "action")?;
    let mut keys = vec![
        "action",
        "request_id",
        "confirm",
        "id",
        "revision",
        "reason",
    ];
    match action {
        "dispatch" => keys.extend(["lot_revision", "reference"]),
        "receive" | "return" => keys.extend(["quantity", "unavailable"]),
        "loss" => keys.push("quantity"),
        "withdraw" | "decline" => {}
        _ => return Err(bad("Choose a transfer action.")),
    }
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut r = record(&tx, TRANSFER, integer(&v, "id")?)?;
    authorize(&r, action)?;
    let (fp, replay) = signed_attempt(&tx, ACTION, &v)?;
    if let Some(record) = replay {
        return Ok((StatusCode::OK, Json(record)));
    }
    check_revision(&r, &v)?;
    let reason = text(&v, "reason")?;
    let requested = r["status"] == "requested";
    if !open(&r) || requested != matches!(action, "dispatch" | "withdraw" | "decline") {
        return Err(conflict(
            "The transfer is no longer in the right stage for this action.",
        ));
    }
    let lot = record(&tx, "supply_lots", integer(&r, "lot_id")?)?;
    for place_key in ["source", "destination"] {
        let at = &r[place_key];
        place(&tx, text(at, "location")?, &at["assignment_id"])?;
    }
    let (status, movement) = match action {
        "withdraw" => ("withdrawn", Value::Null),
        "decline" => ("declined", Value::Null),
        "dispatch" => ("transit", dispatch(&tx, &mut r, &lot, &v)?),
        _ => reconcile(&tx, &mut r, &lot, &v, action)?,
    };
    let quantity = if requested {
        &r["quantity"]
    } else {
        &v["quantity"]
    };
    let event = create(
        &tx,
        ACTION,
        json!({"transfer_id":r["id"],"status":status,"action":action,"quantity":quantity,"reference":r["reference"],"reason":reason,
        "movement_id":movement["id"],"lot_id":movement["lot_id"],"unavailable":movement["unavailable"],"pending":r["pending"],
        "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    transition(
        &tx,
        TRANSFER,
        &mut r,
        json!({"status":status,"action_id":event["id"],"note":reason}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(event)))
}
