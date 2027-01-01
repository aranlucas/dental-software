use super::*;
use accounts::{allocation_active, ledger_day};
use history::{History, key};

#[derive(Default)]
struct Cash {
    opening: i64,
    patients: i64,
    insurance: i64,
    refunds: i64,
    returns: i64,
    applied: i64,
    released: i64,
    closing: i64,
}
impl Cash {
    fn statement(&self, from: NaiveDate, cutoff: NaiveDate) -> Value {
        let difference = self.opening + self.patients + self.insurance
            - self.refunds
            - self.returns
            - self.applied
            + self.released
            - self.closing;
        json!({"from":from,"through":cutoff,"opening_cents":self.opening,"patient_cents":self.patients,"insurance_cents":self.insurance,
    "refund_cents":self.refunds,"return_cents":self.returns,"applied_cents":self.applied,"released_cents":self.released,
    "closing_cents":self.closing,"difference_cents":difference})
    }
    fn posting(&mut self, line: &Value, from: NaiveDate) -> ApiResult<()> {
        if line["kind"] != "payment" && line["kind"] != "refund" {
            return Ok(());
        }
        let n = integer(line, "amount_cents")?;
        if ledger_day(line)? < from {
            self.opening -= n;
        } else if line["kind"] == "payment" {
            if line["claim_id"].is_i64() {
                self.insurance -= n;
            } else {
                self.patients -= n;
            }
        } else if line["refund_recipient_type"] == "payer" {
            self.returns += n;
        } else {
            self.refunds += n;
        }
        Ok(())
    }
    fn change(&mut self, from: NaiveDate, day: NaiveDate, n: i64) {
        if day < from {
            self.opening -= n;
        } else if n < 0 {
            self.released -= n;
        } else {
            self.applied += n;
        }
    }
}
pub(super) fn build(
    c: &Connection,
    from: NaiveDate,
    through: NaiveDate,
    cutoff: NaiveDate,
    basis: &str,
) -> ApiResult<Value> {
    let h = History::load(c, cutoff)?;
    let mut cash = Cash::default();
    let mut pool = Vec::new();
    let mut outstanding = Vec::new();
    for (&id, line) in &h.ledger {
        cash.posting(line, from)?;
        let over = h.available(id)?;
        if over == 0 {
            continue;
        }
        if h.roots.contains_key(&id) {
            let mut row = h.source(id)?;
            row["remaining_cents"] = json!(over);
            cash.closing += over;
            pool.push(row);
        } else if integer(line, "amount_cents")? > 0
            && line["transfer_id"].is_null()
            && line["kind"] != "refund"
        {
            let mut row = h.charge(line)?;
            row["open_cents"] = json!(over);
            row["amount_cents"] = line["amount_cents"].clone();
            row["age_days"] = json!(
                (cutoff
                    - if accounts::opening(line) {
                        date(line, "aging_date")?
                    } else {
                        ledger_day(line)?
                    })
                .num_days()
            );
            outstanding.push(row);
        }
    }
    let mut items = vec![];
    let mut applied = 0;
    let mut released = 0;
    for a in &h.allocations {
        let credit = key(a, "credit_id");
        let charge = &h.ledger[&key(a, "charge_id")];
        if !h.roots.contains_key(&credit)
            || charge["kind"] == "refund"
            || charge["transfer_id"].is_string()
        {
            continue;
        }
        let day = date(a, "effective_date")?;
        let amount = integer(a, "amount_cents")?;
        let mut events = vec![(day, amount)];
        let active = allocation_active(a, cutoff)?;
        if !active {
            events.push((date(a, "reversed_date")?, -amount));
        }
        for (dt, n) in &events {
            cash.change(from, *dt, *n);
        }
        let mut row = h.source(credit)?;
        let receipt = date(&row, "receipt_date")?;
        let service = ledger_day(charge)?;
        let picked = match basis {
            "allocation" => events
                .into_iter()
                .filter(|(dt, _)| (from..=through).contains(dt))
                .collect(),
            _ if !active => vec![],
            _ => {
                let compare = match basis {
                    "receipt" => Some(receipt),
                    "service" => Some(service),
                    "deposit" => h.deposited.get(&key(&row, "receipt_id")).copied(),
                    _ => None,
                };
                if compare.is_some_and(|d| (from..=through).contains(&d)) {
                    vec![(day, amount)]
                } else {
                    vec![]
                }
            }
        };
        if picked.is_empty() {
            continue;
        }
        row.as_object_mut()
            .unwrap()
            .extend(h.charge(charge)?.as_object().unwrap().clone());
        row["allocation_id"] = a["id"].clone();
        row["applied_date"] = json!(day);
        row["advance"] = json!(receipt < service);
        row["active_at_cutoff"] = json!(active);
        for (dt, n) in picked {
            if n < 0 {
                released -= n;
            } else {
                applied += n;
            }
            row["movement_date"] = json!(dt);
            row["amount_cents"] = json!(n);
            items.push(row.clone());
        }
    }
    Ok(
        json!({"from":from,"through":through,"as_of":h.through,"basis":basis,"items":items,"applied_cents":applied,"reversed_cents":released,
    "net_cents":applied-released,"pool":pool,"outstanding":outstanding,"cash":cash.statement(from,cutoff)}),
    )
}
