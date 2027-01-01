use super::*;
/// Construct the checkout split for exactly one due installment. A line can
/// include posted interest for that period only. Never allocate to a later
/// period's interest ahead of an outstanding down payment.
fn distribution(d: &Value, number: i64, amount: i64) -> ApiResult<Vec<Value>> {
    let line = d["schedule"]
        .as_array()
        .and_then(|a| a.iter().find(|e| e["number"] == number))
        .ok_or_else(|| conflict("Review the payment schedule."))?;
    let mut left = amount;
    let mut items = vec![];
    if let Some(fee) = line["interest_remaining_cents"].as_i64().filter(|f| *f > 0) {
        items.push(json!({"charge_id":line["interest_ledger_id"],"amount_cents":fee}));
        left -= fee;
    }
    for charge in d["charges"]
        .as_array()
        .ok_or_else(|| bad("Review linked charges."))?
        .iter()
        .filter(|c| c["finance_plan_id"].is_null())
    {
        let part = left.min(integer(charge, "remaining_cents")?);
        if part <= 0 {
            continue;
        }
        items.push(json!({"charge_id":charge["id"],"amount_cents":part}));
        left -= part;
    }
    if left != 0 {
        return Err(conflict(
            "Review the outstanding charges before recording this payment.",
        ));
    }
    Ok(items)
}
pub(super) struct Prepared {
    pub(super) review: Value,
    pub(super) checkout: Option<(Value, Value)>,
}
pub(super) fn prepare(c: &Connection, ctx: &Context, input: &Value) -> ApiResult<Prepared> {
    object(
        input,
        &[
            "plan_id",
            "patient_id",
            "digest",
            "outcome",
            "reason",
            "reference",
            "amount_cents",
            "received_on",
        ],
    )?;
    let (row, d) = checked(c, input, ctx)?;
    if row["state"] != "ready" {
        return Err(conflict("Review the plan before recording the result."));
    }
    let id = integer(&row, "plan_id")?;
    let m =
        current(&ctx.mandates, id).ok_or_else(|| conflict("Review the outside authorization."))?;
    let reference = reference_code(input, "reference")?;
    if ctx.results.iter().any(|r| r["reference"] == reference)
        || list(c, "family_receipts")?.iter().any(|r| {
            r["review"]["reference"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(&reference))
        })
    {
        return Err(conflict(
            "An outside payment or attempt already uses that reference.",
        ));
    }
    let received = workflow::past_day(input, "received_on")?;
    let signed = chrono::DateTime::parse_from_rfc3339(text(m, "created_at")?)
        .map_err(|_| bad("Missing authorization date."))?
        .with_timezone(&Local)
        .date_naive();
    if received < date(&row, "due")? || received < signed || received > date(m, "through")? {
        return Err(bad(
            "Use the date of the confirmed outside result, within the authorization and on or after the due date.",
        ));
    }
    let amount = cashier::positive(input, "amount_cents")?;
    if row["amount_cents"] != amount {
        return Err(conflict(
            "Enter exactly the due amount for this installment.",
        ));
    }
    let ok = match text(input, "outcome")? {
        "paid" if input["reason"].is_null() => true,
        "declined" => {
            choice(
                input,
                "reason",
                &[
                    "declined",
                    "insufficient",
                    "expired",
                    "unavailable",
                    "other",
                ],
            )?;
            false
        }
        _ => return Err(bad("Choose the confirmed outside outcome.")),
    };
    let checkout = if ok {
        let allocations = distribution(&d, integer(&row, "number")?, amount)?;
        let request = json!({"request_id":format!("installment-{id}-{}",sha256_hex(&reference)),
          "guarantor_id":row["guarantor_id"],"paid_by":row["guarantor"],"method":m["method"],"amount_cents":amount,"received_on":received,
          "reference":reference,"splits":[{"patient_id":row["patient_id"],"amount_cents":amount,"mode":"manual","allocations":allocations}]});
        if cashier::previous(c, "family_receipts", &request)?.is_some() {
            return Err(conflict("Review the prior receipt."));
        }
        let review = cashier::quote(c, &request)?;
        Some((request, review))
    } else {
        None
    };
    let review = json!({"patient_id":row["patient_id"],"patient_name":row["patient_name"],"guarantor_id":row["guarantor_id"],"guarantor":row["guarantor"],"plan_id":id,"mandate_id":m["id"],
        "number":row["number"],"due_date":row["due"],"method":m["method"],"reference":reference,"received_on":received,"status":input["outcome"],"reason":input["reason"],
        "previous_id":row["last_id"],"amount_cents":amount,"posted_cents":if ok{amount}else{0},"remaining_cents":integer(&row,"remaining_cents")?-if ok{amount}else{0},
        "allocations":checkout.as_ref().map(|(q,_)|&q["splits"][0]["allocations"])});
    Ok(Prepared { review, checkout })
}
pub(super) fn commit(
    c: &Connection,
    mut p: Prepared,
    request_id: &str,
    fp: &str,
) -> ApiResult<Value> {
    if let Some((request, review)) = p.checkout {
        let key = text(&request, "request_id")?;
        if list(c, "payment_plan_payments")?
            .iter()
            .any(|old| old["request_id"] == key)
        {
            return Err(conflict("Review the previously recorded installment."));
        }
        let receipt = cashier::record_reviewed(c, &request, &review)?;
        let entry = &receipt["entries"][0];
        let mut application = json!({"patient_id":p.review["patient_id"],"plan_id":p.review["plan_id"],"payment_id":entry["payment_id"],"request_id":key,
          "amount_cents":p.review["amount_cents"],"allocation_ids":entry["allocation_ids"],"family_receipt_id":receipt["id"]});
        payment_plans::actor_fields(&mut application);
        let payment = insert(c, "payment_plan_payments", application)?;
        p.review["payment_id"] = entry["payment_id"].clone();
        p.review["family_receipt_id"] = receipt["id"].clone();
        p.review["application_id"] = payment["id"].clone();
    }
    p.review["request_id"] = json!(request_id);
    p.review["fingerprint"] = json!(fp);
    create(c, ENTRY, p.review)
}
pub(super) async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let p = prepare(&c, &Context::load(&c)?, &v)?;
    audit(
        &c,
        "review_outside_result",
        "payment_plans",
        integer(&v, "plan_id")?,
    )?;
    Ok(Json(
        json!({"digest":sha256_hex(&p.review.to_string()),"review":p.review}),
    ))
}
pub(super) async fn record_result(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["selection", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, ENTRY, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let p = prepare(&tx, &Context::load(&tx)?, &v["selection"])?;
    if text(&v, "digest")? != sha256_hex(&p.review.to_string()) {
        return Err(conflict("Recheck the outside payment details."));
    }
    let saved = commit(&tx, p, text(&v, "request_id")?, &fp)?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(super) async fn resolve(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "plan_id",
            "digest",
            "resolution",
            "request_id",
            "confirm",
        ],
    )?;
    choice(
        &v,
        "resolution",
        &["updated", "other_method", "canceled", "contacted"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, ENTRY, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let ctx = Context::load(&tx)?;
    let (row, _) = checked(&tx, &v, &ctx)?;
    if row["pending"] != true {
        return Err(conflict("Review the latest declined result."));
    }
    let prior = current(&ctx.results, integer(&row, "plan_id")?)
        .ok_or_else(|| conflict("No open decline."))?;
    // Canceling the outside arrangement also retires any current authority.
    // A switch to another method needs a deliberate resume before reconciliation.
    if let Some(m) = current(&ctx.mandates, integer(&row, "plan_id")?) {
        let change = match text(&v, "resolution")? {
            "canceled" if m["status"] != "revoked" => Some(("revoke", "revoked")),
            "other_method" if m["status"] == "active" => Some(("pause", "paused")),
            _ => None,
        };
        if let Some((action, status)) = change {
            let mut next = json!({"patient_id":row["patient_id"],"plan_id":row["plan_id"],"previous_id":m["id"],"decline_id":prior["id"],"action":action,"status":status});
            copy_authorization(m, &mut next);
            create(&tx, ENROLL, next)?;
        }
    }
    let result = create(
        &tx,
        ENTRY,
        json!({"patient_id":row["patient_id"],"plan_id":row["plan_id"],"mandate_id":prior["mandate_id"],"number":prior["number"],"status":"resolved","resolution":v["resolution"],"previous_id":prior["id"],"posted_cents":0,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
