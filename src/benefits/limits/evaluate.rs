use super::*;
use chrono::Months;

/// Count only matching, dated evidence from the same covered patient.
/// Positive pending claims are reservations, never confirmations of payment.
struct Visit {
    day: NaiveDate,
    code: String,
    tooth: String,
    source: &'static str,
    id: i64,
    ambiguous: bool,
}
impl Visit {
    fn new(
        line: &Value,
        day: NaiveDate,
        source: &'static str,
        id: i64,
        ambiguous: bool,
    ) -> ApiResult<Self> {
        Ok(Self {
            day,
            code: text(line, "code")?.trim().to_ascii_uppercase(),
            tooth: line["tooth"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_uppercase(),
            source,
            id,
            ambiguous,
        })
    }
}
fn visits(c: &Connection, e: &Value, service: NaiveDate, pending: bool) -> ApiResult<Vec<Visit>> {
    let key = balance::coverage_key(e);
    let pid = integer(e, "patient_id")?;
    let mut visits = vec![];
    for (id, item) in live_events(c)? {
        if item["patient_id"] == pid && item["coverage_key"] == key {
            let day = date(&item, "day")?;
            if day <= service {
                visits.push(Visit::new(&item, day, "outside", id, false)?);
            }
        }
    }
    let enrolled = list(c, "enrollments")?
        .iter()
        .filter(|x| x["patient_id"] == pid && balance::coverage_key(x) == key)
        .map(|x| integer(x, "id"))
        .collect::<ApiResult<BTreeSet<_>>>()?;
    let reserves = list(c, PENDING)?;
    let mut seen = BTreeSet::new();
    for claim in list(c, "claims")? {
        if claim["patient_id"] != pid
            || claim["status"] == "void"
            || !claim["enrollment_id"]
                .as_i64()
                .is_some_and(|id| enrolled.contains(&id))
        {
            continue;
        }
        let day = date(&claim, "service_date")?;
        if day > service {
            continue;
        }
        let id = integer(&claim, "id")?;
        let paid = claim["status"] == "received";
        if paid && claim["paid_cents"] == 0
            || !paid
                && (!pending
                    || reserves
                        .iter()
                        .rev()
                        .find(|r| r["claim_id"] == id && r["coverage_key"] == key)
                        .is_some_and(|r| r["used_cents"] == 0))
        {
            continue;
        }
        let lines = claim["lines"]
            .as_array()
            .ok_or_else(|| bad("Review the claim’s service list."))?;
        let uncertain = claim["enrollment_snapshot"].is_object()
            && balance::coverage_key(&claim["enrollment_snapshot"]) != key;
        let mut amounts = BTreeMap::new();
        if let Some(outcome) = claim["outcome_id"].as_i64().filter(|_| paid) {
            let event = record(c, "claim_outcomes", outcome)?;
            if event["claim_id"] == id && event["enrollment_id"] == claim["enrollment_id"] {
                for l in event["lines"]
                    .as_array()
                    .ok_or_else(|| bad("Review the payer breakdown."))?
                {
                    amounts.insert(integer(l, "procedure_id")?, integer(l, "payment_cents")?);
                }
            }
        }
        let reliable = amounts.len() == lines.len()
            && amounts.values().sum::<i64>() == claim["paid_cents"].as_i64().unwrap_or_default()
            && claim_receipts::check_legacy_returns(c, &claim).is_ok();
        for line in lines {
            let proc = integer(line, "procedure_id")?;
            if reliable && amounts.get(&proc) == Some(&0) || !seen.insert(proc) {
                continue;
            }
            let ambiguous = uncertain || paid && !reliable && lines.len() > 1;
            visits.push(Visit::new(
                line,
                day,
                if paid { "paid" } else { "pending" },
                id,
                ambiguous,
            )?);
        }
    }
    Ok(visits)
}

pub(crate) struct Limits {
    rules: Vec<Rule>,
    day: NaiveDate,
    effective: NaiveDate,
    age: Option<u32>,
    start: NaiveDate,
    end: NaiveDate,
    history: Vec<Visit>,
    version: i64,
}
impl Limits {
    pub(crate) fn load(
        c: &Connection,
        e: &Value,
        day: NaiveDate,
        period: (NaiveDate, NaiveDate),
        pending: bool,
    ) -> ApiResult<Option<Self>> {
        let versions = list(c, EDITION)?;
        let personal =
            edition(&versions, "enrollment", integer(e, "id")?).filter(|v| v["inherit"] == false);
        let Some(v) = personal.or(edition(&versions, "plan", integer(e, "plan_id")?)) else {
            return Ok(None);
        };
        let rules = normalize(&v["rules"])?
            .into_iter()
            .filter(|r| r.start <= day && r.through.is_none_or(|last| last >= day))
            .collect::<Vec<_>>();
        if rules.is_empty() {
            return Ok(None);
        }
        let history = if rules.iter().any(|r| r.frequency.is_some()) {
            visits(c, e, day, pending)?
        } else {
            vec![]
        };
        let person = record(c, "patients", integer(e, "patient_id")?)?;
        let age = date(&person, "dob")
            .ok()
            .and_then(|birth| day.years_since(birth));
        Ok(Some(Self {
            rules,
            day,
            effective: date(e, "effective_date")?,
            age,
            start: period.0,
            end: period.1,
            history,
            version: integer(v, "id")?,
        }))
    }
    pub(crate) fn add(&mut self, p: &Value) -> ApiResult<()> {
        self.history.push(Visit::new(
            p,
            self.day,
            "projected",
            integer(p, "id")?,
            false,
        )?);
        Ok(())
    }
    pub(crate) fn tentative(&mut self, p: &Value, day: NaiveDate) -> ApiResult<()> {
        self.history
            .push(Visit::new(p, day, "scheduled", integer(p, "id")?, false)?);
        Ok(())
    }
    pub(crate) fn assess(&self, p: &Value) -> ApiResult<Value> {
        self.check(p, false)
    }
    pub(crate) fn scheduling(&self, p: &Value) -> ApiResult<Value> {
        self.check(p, true)
    }
    fn check(&self, p: &Value, scheduling: bool) -> ApiResult<Value> {
        let mut causes = BTreeSet::new();
        let code = text(p, "code")?.trim().to_ascii_uppercase();
        let tooth = p["tooth"].as_str().unwrap_or_default().to_ascii_uppercase();
        let mut details = Vec::new();
        let mut waive = false;
        let mut hold = false;
        let mut blocked = false;
        for r in self.rules.iter().filter(|r| r.matcher.matches(&code)) {
            let mut reasons = Vec::new();
            let mut review = Vec::new();
            let mut next = None;
            let mut matches = Vec::new();
            if r.minimum_age.is_some() || r.through_age.is_some() {
                match self.age {
                    Some(n) if n < r.minimum_age.unwrap_or(0) => {
                        reasons.push(format!("Below minimum age {}", r.minimum_age.unwrap()))
                    }
                    Some(n) if n > r.through_age.unwrap_or(150) => {
                        reasons.push(format!("Past covered age {}", r.through_age.unwrap()))
                    }
                    None => review.push("Review date of birth"),
                    _ => {}
                }
            }
            if !reasons.is_empty() {
                causes.insert("age");
            }
            if r.wait_months > 0 {
                let first = plus(self.effective, r.wait_months)?;
                if self.day < first {
                    reasons.push(format!(
                        "Waiting period through {}",
                        first.pred_opt().unwrap()
                    ));
                    next = Some(first);
                    causes.insert("wait");
                }
            }
            if let Some(f) = &r.frequency {
                if f.tooth && tooth.is_empty() {
                    review.push("A tooth number is required");
                }
                for h in &self.history {
                    if !r.matcher.matches(&h.code)
                        || f.tooth && !tooth.is_empty() && !h.tooth.is_empty() && h.tooth != tooth
                    {
                        continue;
                    }
                    if f.period == "benefit_year" && h.day < self.start
                        || f.period == "rolling" && plus(h.day, f.months.unwrap())? < self.day
                    {
                        continue;
                    }
                    if h.ambiguous {
                        review.push("Review the payer breakdown or subscriber");
                    }
                    if f.tooth && h.tooth.is_empty() {
                        review.push("Prior service has no tooth number");
                    }
                    matches.push(h);
                }
                matches.sort_by_key(|v| v.day);
                if matches.len() >= f.quantity as usize {
                    let last = matches[matches.len() - f.quantity as usize].day;
                    let open = match f.period.as_str() {
                        "benefit_year" => self.end.succ_opt(),
                        "rolling" => plus(last, f.months.unwrap())?.succ_opt(),
                        _ => None,
                    };
                    causes.insert("frequency");
                    if matches.iter().any(|v| v.source == "scheduled") {
                        causes.insert("scheduled");
                    }
                    next = next.max(open);
                    reasons.push(format!("{} of {} services used", matches.len(), f.quantity));
                }
            }
            waive |= r.waive_deductible;
            hold |= !review.is_empty();
            blocked |= !reasons.is_empty();
            review.sort_unstable();
            review.dedup();
            let refs = matches
                .iter()
                .map(|v| json!([v.id, v.source, v.day]))
                .collect::<Vec<_>>();
            details.push(json!({"label":r.label,"reasons":reasons,"review":review,"waived":r.waive_deductible,
            "frequency":r.frequency,"count":matches.len(),"latest":matches.last().map(|v|v.day),"next":next,
            "evidence":sha256_hex(&json!(refs).to_string())}));
        }
        if details.is_empty() {
            return Ok(Value::Null);
        }
        let mut report = json!({"edition_id":self.version,"blocked":blocked,"review_needed":hold,"waived":waive,"rules":details});
        if scheduling {
            if hold {
                causes.insert("missing");
            }
            report["causes"] = json!(causes);
        }
        Ok(report)
    }
}
fn plus(day: NaiveDate, months: u32) -> ApiResult<NaiveDate> {
    day.checked_add_months(Months::new(months))
        .filter(|d| d.year() <= 9999)
        .ok_or_else(|| bad("The rule extends beyond the supported date range."))
}
