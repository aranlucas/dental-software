//! Reconstruct the current view of the selected benefit year. Coverage
//! groups follow subscriber and plan identity, never a billing guarantor.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
pub(crate) struct History {
    calendars: Vec<Value>,
    substitutions: Vec<Value>,
    contracts: Vec<Value>,
    pub(super) enrollments: Vec<Value>,
    pub(super) categories: Vec<Value>,
    pub(super) category_usage: Vec<Value>,
    pub(super) splits: Vec<Value>,
    pub(super) claims: Vec<Value>,
    outside: Vec<Value>,
    pub(super) pending: Vec<Value>,
    pub(super) outcomes: BTreeMap<i64, Value>,
}
fn cleaned(s: &Value) -> String {
    s.as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}
pub(crate) fn coverage_key(e: &Value) -> String {
    sha256_hex(
        &json!([
            e["plan_id"],
            cleaned(&e["subscriber_id"]),
            cleaned(&e["subscriber_name"])
        ])
        .to_string(),
    )
}
fn overlaps(e: &Value, start: NaiveDate, end: NaiveDate) -> ApiResult<bool> {
    Ok(date(e, "effective_date")? <= end
        && (e["end_date"].as_str().unwrap_or_default().is_empty() || date(e, "end_date")? >= start))
}
#[derive(Default)]
struct Usage {
    external: i64,
    outside_met: i64,
    paid: i64,
    applied: i64,
    pending: i64,
    estimated: i64,
    missing_deductible: usize,
    missing_pending: usize,
}
impl Usage {
    fn add(&mut self, part: &Value) {
        let general = part["general_cents"]
            .as_i64()
            .or_else(|| part["used_cents"].as_i64())
            .unwrap_or_default();
        match part["kind"].as_str() {
            Some("outside") => {
                self.external += part["used_cents"].as_i64().unwrap_or(0);
                self.outside_met += part["deductible_cents"].as_i64().unwrap_or(0);
            }
            Some("pending") => {
                self.pending += general;
                self.estimated += part["deductible_cents"].as_i64().unwrap_or(0);
                if part["reserve_id"].is_null() {
                    self.missing_pending += 1;
                }
            }
            Some("received") => {
                self.paid += general;
                if let Some(d) = part["deductible_cents"].as_i64() {
                    self.applied += d;
                } else {
                    self.missing_deductible += 1;
                }
            }
            _ => {}
        }
    }
    fn total(&self, max: Option<i64>, deductible: Option<i64>) -> Value {
        let used = self.external + self.paid;
        let met = self.outside_met + self.applied;
        let remaining = |n: i64, used: i64| (n - used).max(0);
        json!({"annual_max_cents":max,"deductible_cents":deductible,"outside_cents":self.external,"outside_met_cents":self.outside_met,
           "paid_cents":self.paid,"applied_cents":self.applied,"pending_cents":self.pending,"pending_met_cents":self.estimated,
           "unknown_deductibles":self.missing_deductible,"unpriced_claims":self.missing_pending,
           "used_cents":used,"met_cents":met,"remaining_cents":max.map(|n|remaining(n,used)),
           "available_cents":max.map(|n|remaining(n,used+self.pending)),"unmet_cents":deductible.map(|n|remaining(n,met)),
           "projected_unmet_cents":deductible.map(|n|remaining(n,met+self.estimated))})
    }
}
fn effective(individual: &Value, family: &Value, key: &str) -> ApiResult<i64> {
    let n = integer(individual, key)?;
    Ok(family[key].as_i64().map_or(n, |cap| cap.min(n)))
}
impl History {
    pub(crate) fn load(c: &Connection) -> ApiResult<Self> {
        Ok(Self {
            calendars: list(c, POLICY)?,
            substitutions: list(c, substitutions::VERSION)?,
            contracts: list(c, contracts::VERSION)?,
            categories: list(c, categories::VERSION)?,
            category_usage: list(c, categories::USAGE)?,
            splits: list(c, categories::SPLIT)?,
            enrollments: list(c, "enrollments")?,
            claims: list(c, "claims")?,
            outside: list(c, OUTSIDE)?,
            pending: list(c, PENDING)?,
            outcomes: list(c, "claim_outcomes")?
                .into_iter()
                .map(|x| Ok((integer(&x, "id")?, x)))
                .collect::<ApiResult<_>>()?,
        })
    }
    pub(crate) fn summary(&self, c: &Connection, e: &Value, day: NaiveDate) -> ApiResult<Value> {
        if !overlaps(e, day, day)? {
            return Err(bad("Choose a date in this enrollment’s coverage."));
        }
        let plan = record(c, "insurance_plans", integer(e, "plan_id")?)?;
        let categories = categories::basis(&self.categories, &plan)?;
        let mut review_external = 0;
        let calendar = latest(&self.calendars, &plan);
        let terms = calendar.map(|t| &t["terms"]).unwrap_or(&Value::Null);
        let (start, end) = period(terms["renewal_month"].as_u64().unwrap_or(1) as u32, day)?;
        let family_max = optional(terms, "family_max_cents")?;
        let family_deductible = optional(terms, "family_deductible_cents")?;
        let joint = family_max.is_some() || family_deductible.is_some();
        let key = coverage_key(e);
        let mut members = BTreeSet::new();
        let mut own = BTreeSet::new();
        let mut family = BTreeSet::new();
        let mut different = false;
        for item in self
            .enrollments
            .iter()
            .filter(|x| x["plan_id"] == plan["id"])
        {
            if !overlaps(item, start, end)?
                || cleaned(&item["subscriber_id"]) != cleaned(&e["subscriber_id"])
            {
                continue;
            }
            if coverage_key(item) != key {
                if joint {
                    different = true;
                }
                continue;
            }
            let id = integer(item, "id")?;
            if item["patient_id"] == e["patient_id"] {
                own.insert(id);
            } else if !joint {
                continue;
            }
            members.insert(integer(item, "patient_id")?);
            family.insert(id);
        }
        let mut personal = Usage::default();
        let mut shared = Usage::default();
        let mut balance = Value::Null;
        let mut history = Vec::new();
        let mut references = Vec::new();
        let mut stale_usage = 0usize;
        let matches = |x: &Value| {
            x["from"] == start.to_string()
                && x["through"] == end.to_string()
                && x["coverage_key"] == key
        };
        for id in &family {
            let mut current = false;
            for x in self
                .outside
                .iter()
                .rev()
                .filter(|row| row["enrollment_id"] == *id)
            {
                if !matches(x) {
                    if !current && date(x, "from")? <= end && date(x, "through")? >= start {
                        current = true;
                        stale_usage += 1;
                    }
                    continue;
                }
                let mut part = json!({"kind":"outside","id":x["id"],"used_cents":x["used_cents"],"deductible_cents":x["deductible_cents"]});
                if !current {
                    current = true;
                    if x["category_basis"] != categories
                        && x["used_cents"].as_i64().is_some_and(|n| n > 0)
                    {
                        review_external += 1;
                    }
                    shared.add(&part);
                    if own.contains(id) {
                        personal.add(&part);
                    }
                    references.push(x["id"].clone());
                    if e["id"] == *id {
                        balance = part.clone();
                    }
                }
                if e["id"] == *id {
                    part["source"] = x["source"].clone();
                    part["recorded_by"] = x["recorded_by"]["name"].clone();
                    part["recorded_at"] = x["created_at"].clone();
                    history.push(part);
                }
            }
        }
        let allocation = categories::Classified::load(c, self, e, (start, end))?;
        let mut details = Vec::new();
        let mut uncertain = 0usize;
        for claim in self.claims.iter().filter(|r| r["status"] != "void") {
            let Some(eid) = claim["enrollment_id"]
                .as_i64()
                .filter(|id| family.contains(id))
            else {
                continue;
            };
            let date = date(claim, "service_date")?;
            if date < start || date > end {
                continue;
            }
            let patient = own.contains(&eid);
            let id = integer(claim, "id")?;
            let paid = claim["status"] == "received";
            let mut row = json!({"id":id,"enrollment_id":eid,"service_date":date,"status":claim["status"],"pending":!paid,"total_cents":claim["total_cents"]});
            if claim["enrollment_snapshot"].is_object()
                && coverage_key(&claim["enrollment_snapshot"]) != key
            {
                uncertain += 1;
                row["changed_subscriber"] = json!(true);
            }
            if paid {
                let n = amount(claim, "paid_cents")?;
                let checked = claim_receipts::check_legacy_returns(c, claim).is_ok();
                let outcome = claim["outcome_id"]
                    .as_i64()
                    .and_then(|i| self.outcomes.get(&i))
                    .filter(|o| checked && o["claim_id"] == id && o["enrollment_id"] == eid);
                row["kind"] = json!("received");
                row["used_cents"] = json!(n);
                if !checked {
                    uncertain += 1;
                    row["check_receipt"] = json!(true);
                }
                if let Some(o) = outcome {
                    let entries = o["lines"]
                        .as_array()
                        .ok_or_else(|| bad("Review the recorded payer breakdown."))?;
                    let sum = |k: &str| {
                        entries
                            .iter()
                            .map(|r| integer(r, k))
                            .sum::<ApiResult<i64>>()
                    };
                    if sum("payment_cents")? == n {
                        row["deductible_cents"] = json!(sum("deductible_cents")?);
                        row["outcome_id"] = o["id"].clone();
                    }
                }
            } else {
                row["kind"] = json!("pending");
                if let Some(x) = self
                    .pending
                    .iter()
                    .rev()
                    .find(|x| x["claim_id"] == id && matches(x))
                {
                    row["reserve_id"] = x["id"].clone();
                    row["used_cents"] = x["used_cents"].clone();
                    row["deductible_cents"] = x["deductible_cents"].clone();
                }
            }
            allocation.apply(id, &mut row);
            shared.add(&row);
            references.push(row.clone());
            if patient {
                personal.add(&row);
                details.push(row);
            }
        }
        let individual = personal.total(
            Some(amount(&plan, "annual_max_cents")?),
            Some(amount(&plan, "deductible_cents")?),
        );
        let family_totals = if joint {
            shared.total(family_max, family_deductible)
        } else {
            Value::Null
        };
        let mut response = json!({"patient_id":e["patient_id"],"enrollment_id":e["id"],"plan_id":plan["id"],"service_date":day,
            "calendar_id":calendar.map(|p|&p["id"]),"from":start,"through":end,"member_key":key,
            "outside":balance,"history":history,"claims":details,"individual":individual,"family":family_totals,"member_count":members.len(),
            "different_subscriber":different,"earlier_period_entries":stale_usage,"review_claims":uncertain,
            "unpriced_claims":shared.missing_pending,"unknown_deductibles":shared.missing_deductible});
        for field in [
            "remaining_cents",
            "available_cents",
            "unmet_cents",
            "projected_unmet_cents",
        ] {
            response[field] = json!(effective(&individual, &family_totals, field)?);
        }
        let patient = record(c, "patients", integer(e, "patient_id")?)?;
        response["patient_name"] = patient["name"].clone();
        response["plan_name"] = plan["plan_name"].clone();
        response["carrier"] = plan["carrier"].clone();
        allocation.report(&mut response);
        if !categories.is_null() {
            response["category_basis"] = categories;
        }
        if review_external > 0 {
            response["review_external"] = json!(review_external);
        }
        if let Some(entry) = substitutions::practice::change(&self.substitutions, &plan) {
            response["shared_substitution_id"] = entry["id"].clone();
        }
        if let Some(table) = latest(&self.substitutions, &plan) {
            response["substitution_version_id"] = table["id"].clone();
        }
        if let Some(entry) = latest(&self.contracts, &plan) {
            response["contract_version_id"] = entry["id"].clone();
        }
        response["digest"] = json!(sha256_hex(
            &json!([&response, e, plan, family, own, references, patient["dob"]]).to_string()
        ));
        Ok(response)
    }
}
