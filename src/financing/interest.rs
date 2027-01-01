//! Review scheduled interest by period. All money moves through standard
//! adjustment entries. Forgiveness of a posting creates a matching credit
//! allocated to the original posting and never edits the charge in place.
use super::*;
use std::collections::BTreeMap;
pub(crate) const EVENT: &str = "plan_interest_events";
pub(super) fn routes() -> Router<Db> {
    Router::new().route("/api/financing/interest", post(resolve))
}

fn context(
    h: &payment_plans::History,
    plan: &Value,
) -> ApiResult<(Vec<Value>, BTreeMap<i64, Value>)> {
    let mut events = vec![];
    let mut last = BTreeMap::new();
    for event in h.interest(integer(plan, "id")?).iter().cloned() {
        last.insert(integer(&event, "number")?, event.clone());
        events.push(event);
    }
    Ok((events, last))
}
fn capped_fee(plan: &Value, base: i64, cap: i64) -> ApiResult<i64> {
    let divisor = integer(&plan["financing"], "periods_per_year")? * 10_000;
    let bps = integer(plan, "interest_rate_bps")?;
    if !(1..=52 * 10_000).contains(&divisor)
        || !(0..=5000).contains(&bps)
        || !(0..=100_000_000).contains(&base)
    {
        return Err(conflict("Review the payment schedule."));
    }
    Ok(((base * bps + divisor / 2) / divisor).min(cap))
}
/// Returned due amounts, receipts, reports and payoff include posted interest
/// only. A projection is neither a charge nor an allocation target.
pub(crate) fn project(
    c: &Connection,
    h: &payment_plans::History,
    mut d: Value,
) -> ApiResult<Value> {
    if !d["plan"]["financing"].is_object() {
        return Ok(d);
    }
    let plan = &d["plan"];
    let (events, last) = context(h, plan)?;
    let today = date(&d, "as_of")?;
    let remaining = integer(&d, "remaining_cents")?;
    let down = d["schedule"]
        .as_array()
        .and_then(|a| a.first())
        .filter(|r| r["kind"] == "down_payment")
        .and_then(|r| r["remaining_cents"].as_i64())
        .unwrap_or(0);
    let mut schedule = vec![];
    let mut charges = vec![];
    let mut billed = 0;
    let mut paid = 0;
    let mut due = 0;
    let mut overdue = 0;
    let mut pending = 0;
    let mut estimate = 0;
    for mut row in d["schedule"]
        .as_array()
        .ok_or_else(|| bad("Missing agreed schedule."))?
        .iter()
        .cloned()
    {
        let number = integer(&row, "number")?;
        let cap = integer(&row, "scheduled_interest_cents")?;
        let eligible = date(&row, "due_date")? <= today;
        let basis = integer(&row, "opening_cents")?.min((remaining - down).max(0));
        let fee = capped_fee(plan, basis, cap)?;
        row["interest_basis_cents"] = json!(basis);
        row["principal_cents"] = row["amount_cents"].clone();
        row["principal_paid_cents"] = row["paid_cents"].clone();
        row["principal_remaining_cents"] = row["remaining_cents"].clone();
        let mut posted = 0;
        let mut applied = 0;
        let status = if let Some(event) = last.get(&number) {
            row["interest_event_id"] = event["id"].clone();
            row["interest_basis_cents"] = event["basis_cents"].clone();
            if event["status"] == "posted" {
                let id = integer(event, "ledger_id")?;
                let mut entry = on_patient(c, integer(plan, "patient_id")?, "ledger", id)?;
                posted = integer(&entry, "amount_cents")?;
                if entry["finance_plan_id"] != plan["id"]
                    || entry["finance_period"] != number
                    || posted <= 0
                    || posted > cap
                    || event["amount_cents"] != posted
                {
                    return Err(conflict("Review the linked interest adjustment."));
                }
                applied = h.used(id);
                if applied > posted {
                    return Err(conflict("Review the interest allocations."));
                }
                let open = posted - applied;
                row["interest_ledger_id"] = json!(id);
                entry["planned_cents"] = json!(posted);
                entry["baseline_allocated_cents"] = json!(0);
                entry["current_allocated_cents"] = json!(applied);
                entry["paid_since_create_cents"] = json!(applied);
                entry["remaining_cents"] = json!(open);
                entry["outside_plan_cents"] = json!(0);
                charges.push(entry);
                billed += posted;
                paid += applied;
                due += open;
                if open > 0 && date(&row, "due_date")? < today {
                    row["overdue"] = json!(true);
                    overdue += open;
                }
            }
            text(event, "status")?
        } else if cap == 0 {
            "none"
        } else if fee == 0 {
            "no_balance"
        } else if eligible {
            pending += fee;
            row["review_cents"] = json!(fee);
            "review"
        } else {
            estimate += fee;
            row["projected_cents"] = json!(fee);
            "future"
        };
        row["interest_status"] = json!(status);
        row["interest_cents"] = json!(posted);
        row["interest_paid_cents"] = json!(applied);
        row["interest_remaining_cents"] = json!(posted - applied);
        row["amount_cents"] = json!(integer(&row, "principal_cents")? + posted);
        row["paid_cents"] = json!(integer(&row, "principal_paid_cents")? + applied);
        row["remaining_cents"] =
            json!(integer(&row, "principal_remaining_cents")? + posted - applied);
        schedule.push(row);
    }
    charges.extend(
        d["charges"]
            .as_array()
            .ok_or_else(|| bad("Review the linked charges."))?
            .iter()
            .cloned(),
    );
    d["schedule"] = json!(schedule);
    d["charges"] = json!(charges);
    d["principal_paid_cents"] = d["paid_cents"].clone();
    d["principal_remaining_cents"] = json!(remaining);
    d["paid_cents"] = json!(integer(&d, "paid_cents")? + paid);
    d["remaining_cents"] = json!(remaining + due);
    d["due_cents"] = json!(integer(&d, "due_cents")? + due);
    d["overdue_cents"] = json!(integer(&d, "overdue_cents")? + overdue);
    d["source_outstanding_cents"] = json!(integer(&d, "source_outstanding_cents")? + due);
    d["interest_cents"] = json!(billed);
    d["interest_paid_cents"] = json!(paid);
    d["interest_remaining_cents"] = json!(due);
    d["interest_for_review_cents"] = json!(pending);
    d["future_interest_cap_cents"] = json!(estimate);
    d["interest_events"] = json!(events);
    d["review_digest"] = json!(sha256_hex(&d.to_string()));
    Ok(d)
}
async fn resolve(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "plan_id",
            "patient_id",
            "number",
            "action",
            "reason",
            "digest",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(result) = replay {
        return Ok(Json(result));
    }
    let id = integer(&v, "plan_id")?;
    let pid = integer(&v, "patient_id")?;
    let plan = on_patient(&tx, pid, "payment_plans", id)?;
    if plan["status"] != "active" || !plan["financing"].is_object() {
        return Err(conflict("Review an active signed payment plan."));
    }
    let d = payment_plans::details(&tx, id)?;
    if text(&v, "digest")? != text(&d, "review_digest")? {
        return Err(conflict(
            "Payments or terms changed. Refresh before reviewing this installment.",
        ));
    }
    let number = integer(&v, "number")?;
    let row = d["schedule"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|r| r["number"] == number && r["kind"] == "installment")
        })
        .ok_or_else(|| bad("Select an installment."))?;
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Use a reason of up to 500 characters."));
    }
    let status = match text(&v, "action")? {
        "post" if row["interest_status"] == "review" => "posted",
        "waive" if row["interest_status"] == "review" => "waived",
        "reverse" if row["interest_status"] == "posted" => "reversed",
        _ => {
            return Err(conflict(
                "This action is unavailable for the selected period.",
            ));
        }
    };
    let value = match status {
        "posted" => integer(row, "review_cents")?,
        "reversed" => -integer(row, "interest_cents")?,
        _ => 0,
    };
    let mut event = json!({"patient_id":pid,"plan_id":id,"number":number,"due_date":row["due_date"],
    "status":status,"reason":reason,"amount_cents":value,"basis_cents":row["interest_basis_cents"],
    "review_cents":row["review_cents"],"previous_id":row["interest_event_id"],"request_id":v["request_id"],"fingerprint":fp});
    auth::permissions::guard(&tx, EVENT, None, &event)?;
    if value != 0 {
        if value < 0 && integer(row, "interest_paid_cents")? > 0 {
            return Err(conflict(
                "Reverse the payment allocations on this interest charge before correcting it.",
            ));
        }
        let label = if value > 0 {
            "Interest"
        } else {
            "Interest reversal"
        };
        let adjustment = insert(
            &tx,
            "ledger",
            json!({"kind":"adjustment","patient_id":pid,"amount_cents":value,"finance_plan_id":id,"finance_period":number,
       "finance_reversal_id":row["interest_ledger_id"],"description":format!("{label} · Payment plan #{id} · Installment {number}")}),
        )?;
        event["ledger_id"] = adjustment["id"].clone();
        if value < 0 {
            let allocation = insert(
                &tx,
                "allocations",
                json!({"patient_id":pid,"credit_id":adjustment["id"],"charge_id":row["interest_ledger_id"],"amount_cents":-value,
       "status":"active","system_kind":"plan_interest","effective_date":Local::now().date_naive()}),
            )?;
            event["allocation_id"] = allocation["id"].clone();
        }
    }
    let saved = create(&tx, EVENT, event)?;
    audit(&tx, status, "payment_plans", id)?;
    tx.commit()?;
    Ok(Json(saved))
}
