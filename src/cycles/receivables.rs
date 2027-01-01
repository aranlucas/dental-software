//! Receivables are read-only. Receipt amounts are net of linked refunds.
//! A promise compares patient receipts on this chart only, without inferring
//! that a payment was intended for the promise or closing a staff task.
use super::*;
use register::add;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/receivables.js",
            asset(
                "text/javascript",
                include_str!("../../static/receivables.js"),
            ),
        )
        .route(
            "/ar-model.js",
            asset("text/javascript", include_str!("../../static/ar-model.js")),
        )
        .route(
            "/receivables.css",
            asset("text/css", include_str!("../../static/receivables.css")),
        )
        .route("/api/cycles/receivables", get(index))
}
fn recorded(e: &Value) -> ApiResult<NaiveDate> {
    clinical_history::clinical_day(text(e, "created_at")?)
        .ok_or_else(|| bad("Missing collection date."))
}
pub(super) fn receipts(account: &Value) -> ApiResult<Vec<(NaiveDate, i64, i64)>> {
    let lines = account["ledger"]
        .as_array()
        .ok_or_else(|| bad("Review account history."))?;
    let mut refunds = BTreeMap::new();
    for e in lines
        .iter()
        .filter(|r| r["kind"] == "refund" && r["claim_id"].is_null())
    {
        if let Some(id) = e["refund_payment_id"].as_i64() {
            let prior = refunds.entry(id).or_insert(0);
            *prior = add(*prior, integer(e, "amount_cents")?)?;
        }
    }
    let mut items = Vec::new();
    for e in lines
        .iter()
        .filter(|r| r["kind"] == "payment" && r["claim_id"].is_null())
    {
        let id = integer(e, "id")?;
        let net = -integer(e, "amount_cents")? - refunds.get(&id).copied().unwrap_or(0);
        if net > 0 {
            items.push((accounts::ledger_day(e)?, id, net));
        }
    }
    items.sort();
    Ok(items)
}
fn promise(event: &Value, all: &[(NaiveDate, i64, i64)], today: NaiveDate) -> ApiResult<Value> {
    let first = recorded(event)?;
    let key = integer(event, "id")?;
    let due = date(event, "due_date")?;
    let amount = integer(event, "promise_cents")?;
    let mut total = 0;
    let mut on_time = 0;
    let mut reached = None;
    for &(d, id, n) in all {
        if id <= key || d < first || d > today {
            continue;
        }
        total = add(total, n)?;
        if d <= due {
            on_time = total;
        }
        if total >= amount && reached.is_none() {
            reached = Some(d);
        }
    }
    let status = if on_time >= amount {
        "met"
    } else if total >= amount {
        "late"
    } else if today > due {
        "missed"
    } else if due == today {
        "today"
    } else if total > 0 {
        "partial"
    } else {
        "pending"
    };
    Ok(
        json!({"id":key,"made":first,"due":due,"amount_cents":amount,"since_cents":total,"by_due_cents":on_time,"remaining_cents":(amount-total).max(0),"reached":reached,"status":status}),
    )
}
pub(super) fn rows(c: &Connection, today: NaiveDate) -> ApiResult<Vec<Value>> {
    let book = Book::load(c, today)?;
    let mut collection: BTreeMap<i64, Vec<Value>> = BTreeMap::new();
    for row in list(c, "collection_events")? {
        collection
            .entry(integer(&row, "patient_id")?)
            .or_default()
            .push(row);
    }
    let tracker = followup::Tracker::load(c, &collection)?;
    let mut last_visit = BTreeMap::new();
    let mut next_visit = BTreeMap::new();
    for v in list(c, "appointments")? {
        let when = timestamp(&v, "start")?.date();
        let pid = integer(&v, "patient_id")?;
        if v["status"] == "completed" && when <= today {
            let day = last_visit.entry(pid).or_insert(when);
            *day = when.max(*day);
        } else if v["status"] == "scheduled" && when >= today {
            let day = next_visit.entry(pid).or_insert(when);
            *day = when.min(*day);
        }
    }
    let mut result = Vec::new();
    for &head in book.members.keys() {
        let family = book.row(head)?;
        let evidence = book.evidence(&family)?;
        let mut individuals = Vec::new();
        for info in family["members"].as_array().into_iter().flatten() {
            let id = integer(info, "patient_id")?;
            let p = &book.patients[&id];
            let account = &book.accounts[&id];
            let activity = collection.remove(&id).unwrap_or_default();
            let last = activity.last().unwrap_or(&Value::Null);
            let paid = receipts(account)?;
            let latest = paid
                .last()
                .map(|(d, id, n)| json!({"date":d,"entry_id":id,"amount_cents":n}));
            let current = activity
                .iter()
                .rev()
                .find(|e| matches!(e["status"].as_str(), Some("promised" | "resolved")));
            let promise = current
                .filter(|e| e["status"] == "promised")
                .map(|e| promise(e, &paid, today))
                .transpose()?;
            let last_contact = activity
                .iter()
                .rev()
                .find(|e| matches!(e["status"].as_str(), Some("promised" | "contacted")))
                .map(recorded)
                .transpose()?;
            let aging = &account["net_aging"];
            let linked = tracker.work(id);
            let current = linked.first();
            let assignable = info["status"] == "active"
                && info["hold"] != true
                && family["status"] != "hold"
                && integer(info, "net_due_cents")? > 0
                && current.is_none_or(|t| t["status"] != "open");
            let mut row = json!({"patient_id":id,"name":info["name"],"status":info["status"],"provider":p["primary_provider"],
        "balance_cents":info["balance_cents"],"net_due_cents":info["net_due_cents"],"excess_credit_cents":info["excess_credit_cents"],
        "open_claim":info["open_claim"],"payment_plan":info["payment_plan"],"hold":info["hold"],"portion":info["portion"],
        "last":info["last"],"aging":[aging["current_cents"],aging["days_31_60_cents"],aging["days_61_90_cents"],aging["days_91_plus_cents"]],
        "last_contact":last_contact,"last_receipt":latest,"last_visit":last_visit.get(&id),"next_visit":next_visit.get(&id),
        "event_id":last["id"],"outcome":last["status"],"follow_up":last["due_date"],"task":current,"linked_tasks":linked,"assignable":assignable,"promise":promise});
            row["digest"] = json!(sha256_hex(
                &json!([
                    today,
                    head,
                    family["identity"],
                    family["preference_id"],
                    family["site_id"],
                    evidence,
                    family["status"],
                    row
                ])
                .to_string()
            ));
            individuals.push(row);
        }
        let guarantor = &book.patients[&head];
        result.push(json!({"patient_id":head,"name":family["name"],"provider":guarantor["primary_provider"],"site_id":family["site_id"],
      "billing_type":family["settings"]["billing_type"],"stage":family["status"],"members":individuals}));
    }
    Ok(result)
}
async fn index(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let today = Local::now().date_naive();
    Ok(Json(json!({"today":today,"families":rows(&c,today)?})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receivables_distinguish_a_late_payment_and_ignore_earlier_same_day_or_backdated_entries() {
        let day = |n| NaiveDate::from_ymd_opt(2027, 1, n).unwrap();
        let event =
            json!({"id":10,"created_at":"2027-01-02","promise_cents":7500,"due_date":day(5)});
        let inputs = [
            (day(1), 18, 1500),
            (day(2), 5, 2500),
            (day(3), 22, 1700),
            (day(9), 24, 5800),
        ];
        let amount = |n| promise(&event, &inputs, day(n)).ok().unwrap();
        assert_eq!(amount(2)["since_cents"], 0);
        assert_eq!(amount(3)["status"], "partial");
        assert_eq!(amount(5)["status"], "today");
        assert_eq!(amount(6)["status"], "missed");
        assert_eq!(amount(6)["remaining_cents"], 5800);
        assert_eq!(amount(9)["status"], "late");
        assert_eq!(amount(9)["by_due_cents"], 1700);
    }
    #[test]
    fn receivables_exclude_transfers_payer_money_and_fully_returned_receipts() {
        let rows = json!({"ledger":[
     {"kind":"payment","service_date":"2027-01-01","id":1,"amount_cents":-2000},
     {"kind":"payment","service_date":"2027-01-03","id":2,"amount_cents":-1500},
     {"kind":"payment","service_date":"2027-01-04","id":3,"amount_cents":-3000,"claim_id":15},
     {"kind":"adjustment","service_date":"2027-01-05","id":4,"amount_cents":-500,"transfer_id":"demo"},
     {"kind":"refund","service_date":"2027-01-06","id":5,"amount_cents":1500,"refund_payment_id":2},
     {"kind":"refund","service_date":"2027-01-06","id":6,"amount_cents":100,"refund_payment_id":1}]});
        let payments = receipts(&rows).ok().unwrap();
        assert_eq!(payments.len(), 1);
        assert_eq!(payments[0].2, 1900);
    }
}
