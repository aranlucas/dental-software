use super::*;

// An invoice matches whole packing slips from one supplier. The price basis is
// always the frozen order price. A single adjustment line records tax or freight.
pub(super) async fn invoice(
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
            "receipt_ids",
            "charges_cents",
            "total_cents",
            "day",
            "due",
            "note",
            "confirm",
        ],
    )?;
    require_confirmation(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "supply_invoices", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let vendor = record(&tx, "suppliers", integer(&v, "supplier_id")?)?;
    let reference = short(&v, "reference")?;
    let issued = past_day(&v, "day")?;
    let due = canonical_day(text(&v, "due")?)?;
    if due < issued {
        return Err(bad("Payment due date must be on or after the invoice date"));
    }
    let mut billed = BTreeSet::new();
    for prior in list(&tx, "supply_invoices")?
        .iter()
        .filter(|p| p["supplier_id"] == vendor["id"])
    {
        if matches_key(prior, "reference", reference) {
            return Err(conflict(
                "Invoice reference already recorded for this supplier",
            ));
        }
        if prior["status"] != "void" {
            for id in prior["receipt_ids"]
                .as_array()
                .ok_or_else(|| bad("Invoice missing packing slips"))?
            {
                billed.insert(
                    id.as_i64()
                        .ok_or_else(|| bad("Invalid packing slip reference"))?,
                );
            }
        }
    }
    let charges = integer(&v, "charges_cents")?;
    if !(0..=100_000_000).contains(&charges) {
        return Err(bad("Use non-negative tax and freight up to $1,000,000"));
    }
    let mut total = charges;
    for id in v["receipt_ids"]
        .as_array()
        .filter(|ids| (1..=100).contains(&ids.len()))
        .ok_or_else(|| bad("Choose at least one packing slip"))?
    {
        let id = id.as_i64().ok_or_else(|| bad("Invalid packing slip"))?;
        if !billed.insert(id) {
            return Err(conflict("A packing slip is duplicated or already billed"));
        }
        let receipt = record(&tx, "supply_receipts", id)?;
        if receipt["supplier_id"] != vendor["id"] {
            return Err(bad("Choose packing slips from one supplier"));
        }
        total += integer(&receipt, "total_cents")?;
    }
    if total > 1_000_000_000_000 || integer(&v, "total_cents")? != total {
        return Err(conflict(
            "Check the invoice total against these packing slips and additional charges",
        ));
    }
    let mut inv = workflow::create(
        &tx,
        "supply_invoices",
        json!({"request":v,"supplier_id":vendor["id"],"supplier_name":vendor["name"],
        "reference":reference,"day":issued,"due":due,"receipt_ids":v["receipt_ids"],"charges_cents":charges,"total_cents":total,"paid_cents":0,
        "status":"open","events":[],"note":optional(&v,"note")?}),
    )?;
    let id = integer(&inv, "id")?;
    let doc = json!({"invoice_id":id,"day":issued,"reference":format!("Supply invoice #{id}"),"memo":format!("{} · {reference}",text(&vendor,"name")?)});
    inv["journal_id"] = json!(books::supply_post(&tx, &doc, ("5000", "2000"), total)?);
    save(&tx, "supply_invoices", id, &inv)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(inv)))
}
pub(super) async fn settle(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "revision",
            "kind",
            "day",
            "reference",
            "amount_cents",
            "bank",
            "payment_id",
            "note",
            "confirm",
        ],
    )?;
    require_confirmation(&v)?;
    v["invoice_id"] = json!(id);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "supply_settlements", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let mut inv = record(&tx, "supply_invoices", id)?;
    check_revision(&inv, &v)?;
    let day = past_day(&v, "day")?;
    let reference = short(&v, "reference")?;
    let note = text(&v, "note")?;
    if inv["status"] == "void" || day < date(&inv, "day")? {
        return Err(conflict(
            "Choose an active invoice and a date on or after it was issued",
        ));
    }
    let prior = list(&tx, "supply_settlements")?;
    if prior.iter().any(|i| matches_key(i, "reference", reference)) {
        return Err(conflict("This settlement reference is in use"));
    }
    if let Some(last) = prior.iter().rfind(|s| s["invoice_id"] == id)
        && day < date(last, "day")?
    {
        return Err(bad(
            "Settlement date cannot predate the last action on this invoice",
        ));
    }
    let kind = text(&v, "kind")?;
    let lab = inv["category"] == "laboratory";
    let paid = integer(&inv, "paid_cents")?;
    let total = integer(&inv, "total_cents")?;
    let amount = integer(&v, "amount_cents")?;
    let (debit, credit, updated, bank) = match kind {
        "payment" => {
            let bank = text(&v, "bank")?;
            if !(1..=total - paid).contains(&amount) || !v["payment_id"].is_null() {
                return Err(bad("Enter a positive payment within the unpaid balance"));
            }
            (
                "2000".to_owned(),
                bank.to_owned(),
                paid + amount,
                Some(bank.to_owned()),
            )
        }
        "void" => {
            if paid != 0 || amount != total || !v["payment_id"].is_null() || !v["bank"].is_null() {
                return Err(conflict("Reverse payments before voiding the full invoice"));
            }
            (
                "2000".to_owned(),
                if lab { "5400" } else { "5000" }.to_owned(),
                0,
                None,
            )
        }
        "reverse" => {
            let payment = record(&tx, "supply_settlements", integer(&v, "payment_id")?)?;
            if payment["kind"] != "payment"
                || payment["invoice_id"] != id
                || payment["amount_cents"] != amount
                || !v["bank"].is_null()
                || prior.iter().any(|s| s["payment_id"] == payment["id"])
            {
                return Err(conflict("Choose an unreversed payment for this invoice"));
            }
            let bank = text(&payment, "bank")?;
            (
                bank.to_owned(),
                "2000".to_owned(),
                paid - amount,
                Some(bank.to_owned()),
            )
        }
        _ => return Err(bad("Choose payment, reversal or void")),
    };
    if kind != "void" && matches!(bank.as_deref(), Some("5000" | "5400" | "2000")) {
        return Err(bad("Choose a bank account"));
    }
    let mut event = workflow::create(
        &tx,
        "supply_settlements",
        json!({"invoice_id":id,"request":v,"kind":kind,"reference":reference,
        "amount_cents":amount,"day":day,"bank":bank,"payment_id":v["payment_id"],"note":note}),
    )?;
    let event_id = integer(&event, "id")?;
    let label = if lab { "Lab" } else { "Supply" };
    let doc = json!({"invoice_id":id,"reference":format!("{label} {kind} #{event_id}"),"day":day,"memo":format!("Invoice #{} · {reference}",id)});
    if amount > 0 {
        event["journal_id"] = json!(books::supply_post(&tx, &doc, (&debit, &credit), amount)?);
    }
    save(&tx, "supply_settlements", event_id, &event)?;
    inv["paid_cents"] = json!(updated);
    let status = if kind == "void" {
        "void"
    } else if updated == total {
        "paid"
    } else if updated == 0 {
        "open"
    } else {
        "partial"
    };
    workflow::transition(
        &tx,
        "supply_invoices",
        &mut inv,
        json!({"status":status,"note":note,"settlement_id":event_id}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(event)))
}
