//! Match a laboratory's statement to effective receipt events. This projects
//! order and receipt numbers and financial information into payables, never the
//! chart identity, clinical instructions, tracking log or delivery notes.
use super::*;
const RECEIPTS: &str = "lab_tracking";
const INVOICES: &str = "supply_invoices";

fn matches(inv: &Value) -> impl Iterator<Item = i64> + '_ {
    inv["lab_items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["receipt_id"].as_i64())
}
pub(crate) fn require_unmatched(c: &Connection, id: i64) -> ApiResult<()> {
    if list(c, INVOICES)?
        .iter()
        .any(|inv| inv["status"] != "void" && matches(inv).any(|i| i == id))
    {
        return Err(conflict(
            "Void the matching laboratory invoice before reversing this receipt",
        ));
    }
    Ok(())
}
fn source(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "laboratory_id",
            "reference",
            "day",
            "due",
            "lines",
            "charges_cents",
            "total_cents",
            "note",
        ],
    )?;
    let lab = record(c, "laboratories", integer(v, "laboratory_id")?)?;
    let reference = short(v, "reference")?;
    let issued = past_day(v, "day")?;
    let due = canonical_day(text(v, "due")?)?;
    if due < issued {
        return Err(bad("Choose a due date on or after the invoice date"));
    }
    let mut used = BTreeSet::new();
    for prior in list(c, INVOICES)? {
        if prior["laboratory_id"] == lab["id"] && matches_key(&prior, "reference", reference) {
            return Err(conflict(
                "This invoice reference has already been used for that laboratory",
            ));
        }
        if prior["status"] != "void" {
            used.extend(matches(&prior));
        }
    }
    let all = list(c, RECEIPTS)?;
    used.extend(
        all.iter()
            .filter(|e| e["operation"] == "correct")
            .filter_map(|e| e["target_id"].as_i64()),
    );
    let mut items = Vec::new();
    let mut subtotal = 0;
    let mut quoted = 0;
    let charges = integer(v, "charges_cents")?;
    if !(0..=100_000_000).contains(&charges) {
        return Err(bad(
            "Enter a non-negative tax or freight amount up to $1,000,000",
        ));
    }
    for line in v["lines"]
        .as_array()
        .filter(|l| (1..=100).contains(&l.len()))
        .ok_or_else(|| bad("Choose between one and 100 receipts from one lab"))?
    {
        object(line, &["receipt_id", "billed_cents", "reason"])?;
        let id = integer(line, "receipt_id")?;
        if !used.insert(id) {
            return Err(conflict(
                "This receipt has been matched, corrected or selected more than once",
            ));
        }
        let receipt = record(c, RECEIPTS, id)?;
        if receipt["operation"] != "receive" || receipt["laboratory_id"] != lab["id"] {
            return Err(bad("Match only receipts from the selected laboratory"));
        }
        let slip = record(c, "lab_slips", integer(&receipt, "slip_id")?)?;
        let case = record(c, "lab_cases", integer(&receipt, "case_id")?)?;
        if slip["case_id"] != case["id"] || slip["laboratory_id"] != lab["id"] {
            return Err(conflict("Order and receipt do not match"));
        }
        let cycle = receipt["before"]["cycle"].as_i64().unwrap_or(1);
        // A return is never priced as another original order by default.
        let expected = if cycle > 1 {
            0
        } else {
            integer(&slip, "cost_cents")?
        };
        let actual = integer(line, "billed_cents")?;
        if !(0..=1_000_000_000_000).contains(&actual) {
            return Err(bad(
                "Choose a non-negative receipt amount within the invoice limit",
            ));
        }
        let exception =
            actual != expected || issued < date(&receipt, "day")? || case["status"] == "cancelled";
        let reason = if exception {
            text(line, "reason").map_err(|_| {
                bad("Explain every difference, cancelled case or invoice dated before receipt")
            })?
        } else {
            optional(line, "reason")?
        };
        quoted += expected;
        subtotal += actual;
        items.push(json!({"case_id":case["id"],"case_revision":case["revision"],"cancelled":case["status"]=="cancelled",
            "slip_id":slip["id"],"receipt_id":id,"received":receipt["day"],"cycle":cycle,
            "expected_cents":expected,"billed_cents":actual,"difference_cents":actual-expected,"reason":reason}));
    }
    let total = subtotal + charges;
    if total > 1_000_000_000_000 || integer(v, "total_cents")? != total {
        return Err(conflict(
            "Check the laboratory invoice total against your receipt amounts and extra charges",
        ));
    }
    let mut view = json!({"category":"laboratory","laboratory_id":lab["id"],"supplier_name":lab["name"],
        "reference":reference,"day":issued,"due":due,"lab_items":items,"receipt_ids":[],
        "estimated_cents":quoted,"difference_cents":subtotal-quoted,"charges_cents":charges,"total_cents":total,
        "paid_cents":0,"status":if total==0{"no_charge"}else{"open"},"note":optional(v,"note")?,"events":[]});
    view["digest"] = json!(sha256_hex(
        &json!([view, auth::actor_snapshot()]).to_string()
    ));
    Ok(view)
}
pub(super) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let view = source(&c, &v)?;
    audit(
        &c,
        "preview_lab_invoice",
        "laboratories",
        integer(&view, "laboratory_id")?,
    )?;
    Ok(Json(view))
}
pub(super) async fn invoice(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["request_id", "input", "digest", "confirm"])?;
    require_confirmation(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, INVOICES, &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let mut view = source(&tx, &v["input"])?;
    if view["digest"] != text(&v, "digest")? {
        return Err(conflict(
            "These case details changed. Review the match again.",
        ));
    }
    view.as_object_mut().unwrap().remove("digest");
    view["request"] = v;
    let mut saved = workflow::create(&tx, INVOICES, view)?;
    let amount = integer(&saved, "total_cents")?;
    let id = integer(&saved, "id")?;
    if amount > 0 {
        let doc = json!({"invoice_id":id,"reference":format!("Lab invoice #{id}"),"day":saved["day"],"memo":format!("{} · {}",text(&saved,"supplier_name")?,text(&saved,"reference")?)});
        saved["journal_id"] = json!(books::supply_post(&tx, &doc, ("5400", "2000"), amount)?);
        save(&tx, INVOICES, id, &saved)?;
    }
    audit(&tx, "match_laboratory_invoice", INVOICES, id)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(saved)))
}
