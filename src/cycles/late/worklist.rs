use super::*;
pub(super) struct Desk {
    pub(super) book: Book,
    policies: BTreeMap<String, Value>,
    terms: BTreeMap<i64, Value>,
    prior: BTreeMap<i64, NaiveDate>,
    delivered: BTreeMap<i64, NaiveDate>,
}
fn price(p: &Value, base: i64) -> ApiResult<(i64, i64)> {
    if base == 0 || p.is_null() {
        return Ok((0, 0));
    }
    let raw = if p["method"] == "flat" {
        integer(p, "amount_cents")?
    } else {
        let n = i128::from(base) * i128::from(integer(p, "annual_bps")?);
        i64::try_from((n + 60_000) / 120_000).map_err(|_| bad("Review the balance and rate."))?
    };
    if raw == 0 || base < integer(p, "balance_min_cents")? || raw < integer(p, "skip_below_cents")?
    {
        return Ok((raw, 0));
    }
    let n = raw.max(integer(p, "minimum_cents")?);
    let max = integer(p, "maximum_cents")?;
    Ok((raw, if max > 0 { n.min(max) } else { n }))
}
impl Desk {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let book = Book::load(c, Local::now().date_naive())?;
        let mut terms = BTreeMap::new();
        for v in list(c, AGREEMENT)? {
            terms.insert(integer(&v, "patient_id")?, v);
        }
        let mut prior = BTreeMap::<i64, NaiveDate>::new();
        let void = list(c, VOID)?
            .into_iter()
            .map(|v| integer(&v, "charge_id"))
            .collect::<ApiResult<BTreeSet<_>>>()?;
        for fee in list(c, CHARGE)? {
            if void.contains(&integer(&fee, "id")?) {
                continue;
            }
            let day = date(&fee, "day")?;
            for id in fee["member_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
            {
                prior
                    .entry(id)
                    .and_modify(|d| *d = (*d).max(day))
                    .or_insert(day);
            }
        }
        let mut delivered = BTreeMap::<i64, NaiveDate>::new();
        let mut copies = BTreeMap::new();
        for v in list(c, COPY)? {
            copies.insert(integer(&v, "id")?, integer(&v, "preference_id")?);
        }
        for e in list(c, EVENT)?
            .into_iter()
            .filter(|e| e["status"] == "delivered")
        {
            if let Some(&pref) = copies.get(&integer(&e, "copy_id")?) {
                let day = chrono::DateTime::parse_from_rfc3339(text(&e, "created_at")?)
                    .map_err(|_| bad("Review the statement date."))?
                    .with_timezone(&Local)
                    .date_naive();
                delivered
                    .entry(pref)
                    .and_modify(|d| *d = (*d).max(day))
                    .or_insert(day);
            }
        }
        Ok(Self {
            book,
            policies: rules(c)?,
            terms,
            prior,
            delivered,
        })
    }
    pub(super) fn review(&self, head: i64) -> ApiResult<Value> {
        let b = &self.book;
        let row = b.row(head)?;
        let day = b.day;
        let ids = &b.members[&head];
        let billing = row["settings"]["billing_type"].as_str().unwrap_or("");
        let rule = self
            .policies
            .get(&normalized(billing))
            .unwrap_or(&Value::Null);
        let agreement = self.terms.get(&head).unwrap_or(&Value::Null);
        let p = &rule["policy"];
        let limit = p["age_days"].as_i64().unwrap_or(0);
        let mut details = vec![];
        let mut total = 0;
        for pid in ids {
            let a = &b.accounts[pid];
            let mut lines = vec![];
            let mut aged = 0;
            for line in a["outstanding_charges"].as_array().into_iter().flatten() {
                // No compounding, transfer cleanup or payment-plan interest.
                if !line["overdue_batch_id"].is_null()
                    || !line["finance_plan_id"].is_null()
                    || !line["transfer_id"].is_null()
                    || line["kind"] == "refund"
                {
                    continue;
                }
                let since = if accounts::opening(line) {
                    date(line, "aging_date")?
                } else {
                    accounts::ledger_day(line)?
                };
                let age = (day - since).num_days();
                if age <= limit || p.is_null() {
                    continue;
                }
                let remaining = integer(line, "outstanding_cents")?;
                aged = add(aged, remaining)?;
                lines.push(
                    json!({"ledger_id":line["id"],"day":since,"age":age,"open_cents":remaining}),
                );
            }
            let credits = a["unallocated_credits"]
                .as_array()
                .into_iter()
                .flatten()
                .try_fold(0, |sum, l| add(sum, integer(l, "unallocated_cents")?))?;
            let base = (aged - credits).max(0);
            total = add(total, base)?;
            details.push(json!({"patient_id":pid,"name":b.patients[pid]["name"],"aged_cents":aged,"credit_cents":credits,"base_cents":base,"lines":lines}));
        }
        let (raw, amount) = price(p, total)?;
        let latest = ids
            .iter()
            .filter_map(|pid| self.prior.get(pid))
            .max()
            .copied();
        let delivery = row["preference_id"]
            .as_i64()
            .and_then(|id| self.delivered.get(&id))
            .copied();
        let days = p["delivery_days"].as_i64().unwrap_or(0);
        let unconfirmed = !b.confirmed(&row);
        let can_enable = !unconfirmed && rule["enabled"] == true;
        let enabled = agreement["enabled"] == true;
        let authorized = enabled
            && can_enable
            && agreement["identity"] == row["identity"]
            && agreement["rule_id"] == rule["id"]
            && agreement["preference_id"] == row["preference_id"];
        let mut issues = Vec::new();
        if unconfirmed {
            issues.push("Confirm household billing preferences");
        }
        if rule["enabled"] != true {
            issues.push("No active rule for this billing type");
        }
        if can_enable && !authorized {
            issues.push(if enabled {
                "Reconfirm changed terms"
            } else {
                "Charges not enabled"
            });
        }
        if row["status"] == "hold" {
            issues.push("Statements on hold or household inactive");
        }
        let members = row["members"].as_array().unwrap();
        if members.iter().any(|m| m["open_claim"] == true) {
            issues.push("Open insurance claim");
        }
        if members.iter().any(|m| m["payment_plan"] == true) {
            issues.push("Active payment plan");
        }
        if integer(&row, "excess_credit_cents")? > 0 {
            issues.push("Resolve excess family credit first");
        }
        let cycle = row["cycle"].as_str().map(canonical_day).transpose()?;
        if cycle.is_none() {
            issues.push("Billing cycle has not started");
        }
        if days > 0 && delivery.is_none_or(|d| d > day || (day - d).num_days() > days) {
            issues.push("No recent family statement delivery on these preferences");
        }
        let posted = latest.is_some_and(|d| {
            cycle.is_some_and(|start| d >= start)
                || (d.year(), d.month()) == (day.year(), day.month())
        });
        if posted {
            issues.push("Charge already posted for this month or cycle");
        }
        if amount > 100_000_000 {
            issues.push("Reduce the charge or set a cap");
        }
        let status = if posted {
            "posted"
        } else if !authorized {
            "setup"
        } else if !issues.is_empty() {
            "hold"
        } else if amount == 0 {
            "below"
        } else {
            "ready"
        };
        if amount == 0 && !p.is_null() {
            issues.push(if total == 0 {
                "No eligible overdue balance"
            } else {
                "Below balance or charge minimum"
            });
        }
        let mut output = json!({"patient_id":head,"name":row["name"],"site_id":row["site_id"],"identity":row["identity"],"preference_id":row["preference_id"],
          "day":day,"billing_type":billing,"cycle":cycle,"delivered":delivery,"last_fee":latest,"agreement_id":agreement["id"],"rule_id":rule["id"],
          "enabled":enabled,"authorized":authorized,"can_enable":can_enable,"status":status,"issues":issues,"member_ids":ids,"members":details,
          "policy":p,"base_cents":total,"raw_cents":raw,"amount_cents":amount});
        output["digest"] = json!(sha256_hex(&json!([output, b.evidence(&row)?]).to_string()));
        Ok(output)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_fees_round_once_before_applying_skip_floor_and_cap() {
        let p = json!({"method":"annual","annual_bps":1200,"balance_min_cents":100,"skip_below_cents":3,"minimum_cents":10,"maximum_cents":20});
        for (base, raw, result) in [
            (1, 0, 0),
            (149, 1, 0),
            (249, 2, 0),
            (250, 3, 10),
            (1150, 12, 12),
            (2049, 20, 20),
            (3000, 30, 20),
        ] {
            assert_eq!(price(&p, base).ok(), Some((raw, result)));
        }
    }
}
