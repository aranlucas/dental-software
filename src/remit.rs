//! Review and post a fictional payer remittance. Preview exercises the same
//! transaction, including receipt, outcome and allocation checks, then rolls
//! back. Only a second explicit confirmation of the same review commits it.
use super::*;
use std::collections::BTreeSet;
use workflow::object;

pub(super) struct Review {
    pub(super) summary: Value,
    links: Vec<Value>,
}
fn allocate(
    c: &Connection,
    pid: i64,
    charge: &Value,
    credit: &Value,
    amount: i64,
) -> ApiResult<Value> {
    if amount == 0 {
        return Ok(Value::Null);
    }
    let item = insert(
        c,
        "allocations",
        json!({"patient_id":pid,"credit_id":credit,"charge_id":charge,
        "amount_cents":amount,"status":"active","effective_date":Local::now().date_naive()}),
    )?;
    Ok(item["id"].clone())
}

pub(super) fn stage(c: &Connection, request: &Value) -> ApiResult<Review> {
    object(
        request,
        &[
            "reference",
            "received_on",
            "method",
            "deposit_cents",
            "post_writeoffs",
            "claims",
        ],
    )?;
    let reference = text(request, "reference")?;
    if reference.len() > 150 {
        return Err(bad("Use a payer reference up to 150 bytes"));
    }
    let received = workflow::past_day(request, "received_on")?;
    choice(request, "method", &["check", "eft", "other"])?;
    let method = text(request, "method")?;
    let deposit = integer(request, "deposit_cents")?;
    let post_writeoffs = request["post_writeoffs"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to post write-offs"))?;
    let claims = request["claims"]
        .as_array()
        .filter(|r| (1..=50).contains(&r.len()))
        .ok_or_else(|| bad("Include 1–50 claim responses"))?;
    let mut carrier = String::new();
    let mut total_paid = 0;
    let mut total_writeoffs = 0;
    let mut total_allocated = 0;
    let mut seen = BTreeSet::new();
    let mut procedures = BTreeSet::new();
    let mut reviews = vec![];
    let mut links = vec![];
    let mut count = 0;
    for response in claims {
        object(response, &["claim_id", "lines"])?;
        let id = integer(response, "claim_id")?;
        if !seen.insert(id) {
            return Err(bad("Each claim must appear only once"));
        }
        let mut claim = record(c, "claims", id)?;
        if claim["status"] != "submitted" {
            return Err(conflict(
                "All claims must still be submitted. Use the individual claim for supplemental receipts.",
            ));
        }
        let payer = text(&claim["plan_snapshot"], "carrier")?;
        if carrier.is_empty() {
            carrier = payer.to_owned();
        }
        if carrier != payer {
            return Err(bad("All claims must be from the same carrier"));
        }
        if date(&claim, "service_date")? > received {
            return Err(bad("The receipt predates a claim service date"));
        }
        let pid = integer(&claim, "patient_id")?;
        let patient = record(c, "patients", pid)?;
        let lines = response["lines"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 100)
            .ok_or_else(|| bad("Enter the breakdown for each procedure"))?;
        count += lines.len();
        if count > 500 {
            return Err(bad("Use up to 500 procedure lines in a remittance"));
        }
        let mut paid = 0;
        let mut writeoffs = 0;
        for line in lines {
            let procedure = integer(line, "procedure_id")?;
            if !procedures.insert(procedure) {
                return Err(bad("Report each procedure once in this remittance"));
            }
            for k in ["payment_cents", "writeoff_cents", "deductible_cents"] {
                if !(0..=100_000_000).contains(&integer(line, k)?) {
                    return Err(bad("Review the amounts on each procedure"));
                }
            }
            paid += integer(line, "payment_cents")?;
            writeoffs += integer(line, "writeoff_cents")?;
        }
        let account = accounts::summary(c, pid, Local::now().date_naive())?;
        let charges = account["outstanding_charges"]
            .as_array()
            .ok_or_else(|| bad("Account is unavailable"))?;
        if paid > 0 {
            claim = finance::apply_receipt(
                c,
                id,
                paid,
                Some((reference, &received.to_string(), method)),
            )?;
        }
        // The shared response handler validates all lines, per-service caps,
        // payer totals and any previously recorded outcome.
        let q=serde_json::from_value(json!({"expected":claim,"revision":0,"lines":lines,"note":format!("Remittance {reference}")})).map_err(|_|bad("Use the remittance template and include all line amounts"))?;
        let outcome = claim_outcomes::apply(c, id, q, post_writeoffs && writeoffs > 0)?;
        let mut line_reviews = vec![];
        let mut allocations = vec![];
        let mut adjustments = vec![];
        for line in lines {
            let proc_id = integer(line, "procedure_id")?;
            let payment = integer(line, "payment_cents")?;
            let adjustment = if post_writeoffs {
                integer(line, "writeoff_cents")?
            } else {
                0
            };
            let charge = charges
                .iter()
                .find(|ch| ch["procedure_id"] == proc_id && ch["kind"] == "charge");
            let open = charge
                .map(|ch| integer(ch, "outstanding_cents"))
                .transpose()?
                .unwrap_or(0);
            let charge_id = charge.map(|ch| &ch["id"]).unwrap_or(&Value::Null);
            if adjustment > open {
                return Err(conflict(
                    "A write-off would exceed the open charge. Review prior allocations or record the breakdown without adjustments.",
                ));
            }
            if adjustment > 0 {
                let item = insert(
                    c,
                    "ledger",
                    json!({"patient_id":pid,"kind":"adjustment","amount_cents":-adjustment,"claim_id":id,"outcome_id":outcome["id"],
                  "writeoff_procedure_id":proc_id,"service_date":received,"remittance_reference":reference,
                  "description":format!("Reported write-off · claim #{id} · procedure #{proc_id}")}),
                )?;
                adjustments.push(item["id"].clone());
                allocations.push(allocate(c, pid, charge_id, &item["id"], adjustment)?);
            }
            let allocated = payment.min(open - adjustment);
            if allocated > 0 {
                allocations.push(allocate(
                    c,
                    pid,
                    charge_id,
                    &claim["payment_id"],
                    allocated,
                )?);
            }
            total_allocated += allocated;
            let service = claim["lines"]
                .as_array()
                .and_then(|a| a.iter().find(|l| l["procedure_id"] == proc_id))
                .ok_or_else(|| bad("Service unavailable"))?;
            line_reviews.push(json!({"procedure_id":proc_id,"code":service["code"],"fee_cents":service["fee_cents"],"charge_id":charge_id,
                "open_cents":open,"allocated_cents":allocated,"payment_cents":payment,"reported_writeoff_cents":line["writeoff_cents"],
                "adjustment_cents":adjustment,"deductible_cents":line["deductible_cents"]}));
        }
        total_paid += paid;
        total_writeoffs += writeoffs;
        reviews.push(json!({"claim_id":id,"patient_id":pid,"name":patient["name"],"service_date":claim["service_date"],
            "total_cents":claim["total_cents"],"paid_cents":paid,"lines":line_reviews,"balance_before_cents":account["balance_cents"],
            "balance_after_cents":integer(&account,"balance_cents")?-paid-if post_writeoffs{writeoffs}else{0}}));
        links.push(json!({"claim_id":id,"payment_id":claim["payment_id"],"outcome_id":outcome["id"],"allocation_ids":allocations,"adjustment_ids":adjustments}));
    }
    if total_paid != deposit {
        return Err(bad(
            "Payment breakdown must equal the deposit control total",
        ));
    }
    for prior in list(c, "remittances")? {
        if text(&prior, "carrier")?.eq_ignore_ascii_case(&carrier)
            && text(&prior, "reference")?.eq_ignore_ascii_case(reference)
        {
            return Err(conflict("This payer reference has already been posted"));
        }
    }
    let summary = json!({"carrier":carrier,"reference":reference,"received_on":received,"method":method,"deposit_cents":deposit,
        "reported_writeoff_cents":total_writeoffs,"adjustment_cents":if post_writeoffs{total_writeoffs}else{0},
        "allocated_cents":total_allocated,"unallocated_cents":total_paid-total_allocated,"claims":reviews});
    Ok(Review { summary, links })
}
pub(super) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let review = stage(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(review.summary))
}
pub(super) async fn post_batch(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> revenue::Created {
    origin(&headers)?;
    object(&v, &["request", "review", "confirm"])?;
    if v["confirm"] != true || !v["review"].is_object() {
        return Err(bad("Review and confirm the remittance first"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    for prior in list(&tx, "remittances")? {
        if prior["request"] == v["request"] && prior["review"] == v["review"] {
            return Ok((StatusCode::OK, Json(prior)));
        }
    }
    let staged = stage(&tx, &v["request"])?;
    if staged.summary != v["review"] {
        return Err(conflict(
            "The review is out of date. Preview the remittance again.",
        ));
    }
    let result = persist(&tx, &v["request"], staged, None)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
pub(super) fn persist(
    c: &Connection,
    request: &Value,
    staged: Review,
    advice_id: Option<i64>,
) -> ApiResult<Value> {
    let summary = staged.summary;
    workflow::create(
        c,
        "remittances",
        json!({"carrier":summary["carrier"],"reference":summary["reference"],
        "deposit_cents":summary["deposit_cents"],"received_on":summary["received_on"],"request":request,"review":summary,
        "links":staged.links,"status":"posted","advice_id":advice_id}),
    )
}
