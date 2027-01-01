use super::*;
use accounts::{allocation_active, ledger_day};
use history::{History, indexed, key};

/// Select immutable service sources by the exact name on the work, then
/// attribute later movements back to that provider. Avoid patient names,
/// free text and medical details in the compensation record.
pub(super) struct Activity {
    pub(super) rows: Vec<Value>,
    pub(super) working: BTreeSet<NaiveDate>,
}
pub(super) fn collect(
    c: &Connection,
    name: &str,
    from: NaiveDate,
    through: NaiveDate,
) -> ApiResult<Activity> {
    let h = History::load(c, through)?;
    let mut charges = BTreeMap::<i64, Value>::new();
    let mut working = BTreeSet::new();
    let mut rows = Vec::new();
    let range = from..=through;
    for (&id, item) in &h.ledger {
        if item["provider"] != name || item["kind"] != "charge" || item["procedure_id"].is_null() {
            continue;
        }
        let proc = integer(item, "procedure_id")?;
        let service = h
            .services
            .get(&proc)
            .filter(|p| p["status"] == "completed" && p["patient_id"] == item["patient_id"])
            .ok_or_else(|| conflict("A provider charge is missing its completed procedure."))?;
        let day = ledger_day(item)?;
        let mut row = json!({"kind":"production","procedure_id":proc,"charge_id":id,"code":service["code"],"site":item["service_location"]["name"],"service_day":day,"day":day,"amount_cents":item["amount_cents"]});
        if range.contains(&day) {
            working.insert(day);
            rows.push(row.clone());
        }
        row.as_object_mut().unwrap().remove("amount_cents");
        charges.insert(id, row);
    }
    // Zero-fee procedures have no ledger row. They still count toward the
    // suggested working days even when excluded from production.
    for p in h
        .services
        .values()
        .filter(|p| p["status"] == "completed" && p["provider"] == name && p["fee_cents"] == 0)
    {
        let day = chrono::DateTime::parse_from_rfc3339(text(p, "completed_at")?)
            .map_err(|_| bad("Check the procedure completion date."))?
            .with_timezone(&Local)
            .date_naive();
        if range.contains(&day) {
            working.insert(day);
            rows.push(json!({"kind":"production","procedure_id":p["id"],"charge_id":null,"code":p["code"],"site":p["service_location"]["name"],"service_day":day,"day":day,"amount_cents":0}));
        }
    }
    for a in &h.allocations {
        let Some(service) = charges.get(&key(a, "charge_id")) else {
            continue;
        };
        let cid = integer(a, "credit_id")?;
        let credit = &h.ledger[&cid];
        let applied = integer(a, "amount_cents")?;
        let mut line = service.clone();
        let signed = if let Some(root) = h.roots.get(&cid) {
            line["receipt_id"] = json!(root);
            line["kind"] = json!(if h.ledger[root]["claim_id"].is_i64() {
                "insurance"
            } else {
                "patient"
            });
            applied
        } else if credit["kind"] == "adjustment"
            && !accounts::opening(credit)
            && credit["transfer_id"].is_null()
        {
            line["kind"] = json!("adjustment");
            line["adjustment_id"] = credit["id"].clone();
            -applied
        } else {
            continue;
        };
        line["allocation_id"] = a["id"].clone();
        let day = date(a, "effective_date")?;
        if range.contains(&day) {
            line["amount_cents"] = json!(signed);
            line["day"] = json!(day);
            rows.push(line.clone());
        }
        if !allocation_active(a, through)? {
            let reversal = date(a, "reversed_date")?;
            if range.contains(&reversal) {
                line["day"] = json!(reversal);
                line["amount_cents"] = json!(-signed);
                line["reversal"] = json!(true);
                rows.push(line);
            }
        }
    }
    lab_costs(c, name, from, through, &mut rows)?;
    rows.sort_by(|a, b| a["day"].as_str().cmp(&b["day"].as_str()));
    Ok(Activity { rows, working })
}
fn lab_costs(
    c: &Connection,
    name: &str,
    from: NaiveDate,
    through: NaiveDate,
    rows: &mut Vec<Value>,
) -> ApiResult<()> {
    let slips = indexed(c, "lab_slips")?;
    let mut voids = BTreeMap::new();
    for s in list(c, "supply_settlements")?
        .into_iter()
        .filter(|s| s["kind"] == "void")
    {
        voids.insert(integer(&s, "invoice_id")?, date(&s, "day")?);
    }
    let range = from..=through;
    for inv in list(c, "supply_invoices")?
        .into_iter()
        .filter(|i| i["category"] == "laboratory")
    {
        let id = integer(&inv, "id")?;
        let issue = date(&inv, "day")?;
        let void = voids.get(&id).copied();
        if !range.contains(&issue) && !void.is_some_and(|d| range.contains(&d)) {
            continue;
        }
        for part in inv["lab_items"].as_array().into_iter().flatten() {
            let slip = slips
                .get(&key(part, "slip_id"))
                .filter(|s| s["case_id"] == part["case_id"])
                .ok_or_else(|| {
                    conflict("A laboratory invoice line no longer matches its original slip.")
                })?;
            if slip["provider"] != name {
                continue;
            }
            let amount = integer(part, "billed_cents")?;
            let mut line = json!({"kind":"lab","invoice_id":id,"slip_id":slip["id"],"receipt_id":part["receipt_id"],"case_id":part["case_id"],"day":issue,"amount_cents":amount});
            if range.contains(&issue) {
                rows.push(line.clone());
            }
            if let Some(day) = void
                && range.contains(&day)
            {
                line["day"] = json!(day);
                line["reversal"] = json!(true);
                line["amount_cents"] = json!(-amount);
                rows.push(line);
            }
        }
    }
    Ok(())
}
