//! Reviewed self-pay concessions on specific treatment options. Approval
//! follows the chosen option. Accounting entries wait for service completion.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, signed_attempt};
mod settlement;
pub(crate) use settlement::{completed, guard_service};
pub(crate) const APPROVAL: &str = "procedure_discounts";
pub(crate) const POSTING: &str = "discount_applications";
pub(crate) const CORRECTION: &str = "discount_corrections";
pub(crate) const RECORDS: &[&str] = &[APPROVAL, POSTING, CORRECTION];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/discounts.js",
            asset("text/javascript", include_str!("../static/discounts.js")),
        )
        .route(
            "/discounts.css",
            asset("text/css", include_str!("../static/discounts.css")),
        )
        .route("/api/discounts/correct", post(settlement::correct))
}

fn eligible(c: &Connection, pid: i64, day: NaiveDate) -> ApiResult<bool> {
    Ok(!memberships::agreements::insured(c, pid, day, day)?
        && memberships::benefits::current(c, pid, day)?.is_none())
}
pub(crate) fn fresh(c: &Connection, pid: i64, option: &Value) -> ApiResult<bool> {
    if option.get("discount").is_none() {
        return Ok(true);
    }
    eligible(c, pid, Local::now().date_naive())
}
pub(crate) fn resolve(c: &Connection, pid: i64, q: &Value, o: &Value) -> ApiResult<Value> {
    object(q, &["lines", "discount_cents"])?;
    if !eligible(c, pid, Local::now().date_naive())? {
        return Err(conflict(
            "Choose a self-pay patient without current insurance or membership before offering a case discount.",
        ));
    }
    let rows = q["lines"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 100)
        .ok_or_else(|| bad("Choose 1–100 services for the discount."))?;
    let mut selected = BTreeMap::new();
    for raw in rows {
        object(raw, &["procedure_id", "percent_bps", "amount_cents"])?;
        let id = integer(raw, "procedure_id")?;
        if selected.insert(id, raw).is_some() {
            return Err(bad("Choose each service once."));
        }
    }
    let mut lines = Vec::new();
    let mut saved = 0;
    for row in o["lines"]
        .as_array()
        .ok_or_else(|| bad("Review the treatment option."))?
    {
        let id = integer(row, "procedure_id")?;
        let fee = integer(row, "fee_cents")?;
        let mut item = json!({"procedure_id":id,"fee_cents":fee});
        let amount = if let Some(raw) = selected.remove(&id) {
            let n = match (raw.get("percent_bps"), raw.get("amount_cents")) {
                (Some(_), None) => {
                    let rate = integer(raw, "percent_bps")?;
                    if !(1..=10000).contains(&rate) {
                        return Err(bad("Use 0.01% to 100% for a percentage discount."));
                    }
                    item["percent_bps"] = json!(rate);
                    (fee * rate + 5000) / 10000
                }
                (None, Some(_)) => integer(raw, "amount_cents")?,
                _ => {
                    return Err(bad(
                        "Use either a percentage or a dollar amount on each selected service.",
                    ));
                }
            };
            if !(1..=fee).contains(&n) {
                return Err(bad(
                    "Each discount must save at least one cent and stay within the original fee.",
                ));
            }
            n
        } else {
            0
        };
        item["discount_cents"] = json!(amount);
        item["net_cents"] = json!(fee - amount);
        saved += amount;
        lines.push(item);
    }
    if !selected.is_empty() {
        return Err(bad("The discounted procedures must belong to this option."));
    }
    if saved != integer(q, "discount_cents")? {
        return Err(conflict(
            "Check the total discount against the current option fees.",
        ));
    }
    Ok(
        json!({"lines":lines,"discount_cents":saved,"patient_cents":integer(o,"total_cents")?-saved}),
    )
}
pub(crate) fn patient_copy(q: &Value) -> Value {
    let rows = q["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| json!({"net_cents":r["net_cents"],"discount_cents":r["discount_cents"]}))
        .collect::<Vec<_>>();
    json!({"lines":rows,"discount_cents":q["discount_cents"],"patient_cents":q["patient_cents"]})
}
pub(crate) fn approved(c: &Connection, case: &Value) -> ApiResult<()> {
    let Some(i) = case["selected_option"].as_u64() else {
        return Ok(());
    };
    let o = &case["options"][i as usize];
    let Some(q) = o.get("discount") else {
        return Ok(());
    };
    let pid = integer(case, "patient_id")?;
    let open = unresolved(c)?;
    for row in q["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing discount details."))?
    {
        let amount = integer(row, "discount_cents")?;
        if amount == 0 {
            continue;
        }
        let id = integer(row, "procedure_id")?;
        let p = on_patient(c, pid, "procedures", id)?;
        if open.contains_key(&id) || p["status"] != "accepted" || p["fee_cents"] != row["fee_cents"]
        {
            return Err(conflict(
                "Review prior discounts and accepted fees for this procedure.",
            ));
        }
        create(
            c,
            APPROVAL,
            json!({"patient_id":pid,"case_id":case["id"],"case_revision":case["revision"],"option_index":i,
             "procedure_id":id,"code":p["code"],"fee_cents":p["fee_cents"],"percent_bps":row["percent_bps"],
             "discount_cents":amount,"net_cents":row["net_cents"]}),
        )?;
    }
    Ok(())
}
fn unresolved(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let corrected = list(c, CORRECTION)?
        .iter()
        .map(|row| integer(row, "approval_id"))
        .collect::<ApiResult<BTreeSet<_>>>()?;
    let mut open = BTreeMap::new();
    for d in list(c, APPROVAL)? {
        if !corrected.contains(&integer(&d, "id")?) {
            open.insert(integer(&d, "procedure_id")?, d);
        }
    }
    Ok(open)
}
pub(crate) fn has_discount(c: &Connection, lines: &[Value]) -> ApiResult<bool> {
    let active = unresolved(c)?;
    Ok(lines.iter().any(|row| {
        row["procedure_id"]
            .as_i64()
            .is_some_and(|id| active.contains_key(&id))
    }))
}
pub(crate) fn updates(c: &Connection) -> ApiResult<Value> {
    // Clinical readers see the disposition without billing reasons or IDs.
    let mut statuses = BTreeMap::new();
    for v in list(c, POSTING)? {
        statuses.insert(integer(&v, "approval_id")?, json!("applied"));
    }
    for v in list(c, CORRECTION)? {
        statuses.insert(integer(&v, "approval_id")?, v["status"].clone());
    }
    let mut rows = Vec::new();
    for d in list(c, APPROVAL)? {
        let status = statuses
            .get(&integer(&d, "id")?)
            .cloned()
            .unwrap_or_else(|| json!("approved"));
        rows.push(json!({"case_id":d["case_id"],"procedure_id":d["procedure_id"],"status":status}));
    }
    Ok(json!(rows))
}
