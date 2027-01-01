use super::*;
use crate::benefits::balance::{History, coverage_key};

#[derive(Default)]
pub(crate) struct Classified {
    pub(super) rows: Vec<Value>,
    claims: BTreeMap<i64, Value>,
    pub(super) separate: bool,
}
#[derive(Default)]
struct Spend {
    paid: i64,
    pending: i64,
    external: i64,
    unknown: usize,
    unpriced: usize,
}
impl Spend {
    fn fields(&self, maximum: i64) -> Value {
        let remaining = (maximum - self.paid - self.external).max(0);
        json!({"max_cents":maximum,"outside_cents":self.external,"paid_cents":self.paid,"pending_cents":self.pending,
         "remaining_cents":remaining,"available_cents":(remaining-self.pending).max(0),"unknown":self.unknown,"unpriced":self.unpriced})
    }
}

struct Pool {
    terms: Category,
    key: String,
    personal: Spend,
    shared: Spend,
    entry: Value,
    from: Value,
    through: Value,
    refs: Vec<i64>,
}
impl Pool {
    fn new(terms: Category, start: NaiveDate, end: NaiveDate) -> Self {
        let annual = terms.period == "annual";
        let key = terms.key();
        Self {
            key,
            terms,
            from: if annual { json!(start) } else { Value::Null },
            through: if annual { json!(end) } else { Value::Null },
            personal: Spend::default(),
            shared: Spend::default(),
            entry: Value::Null,
            refs: Vec::new(),
        }
    }
    fn output(self) -> Value {
        let i = self.personal.fields(self.terms.individual_cents);
        let f = self
            .terms
            .family_cents
            .map(|n| self.shared.fields(n))
            .unwrap_or_default();
        let lesser = |key: &str| {
            i[key]
                .as_i64()
                .unwrap()
                .min(f[key].as_i64().unwrap_or(i64::MAX))
        };
        let warning = if self.terms.family_cents.is_some() {
            self.shared
        } else {
            self.personal
        };
        json!({"key":self.key,"name":self.terms.name,"matcher":self.terms.matcher,"period":self.terms.period,
     "from":self.from,"through":self.through,"separate":self.terms.separate,"individual":i,"family":f,"entry":self.entry,
     "unknown":warning.unknown,"unpriced":warning.unpriced,"remaining_cents":lesser("remaining_cents"),
     "available_cents":lesser("available_cents"),"evidence":sha256_hex(&json!(self.refs).to_string())})
    }
}
impl Classified {
    pub(crate) fn apply(&self, id: i64, row: &mut Value) {
        if let Some(meta) = self.claims.get(&id) {
            for k in [
                "separate_cents",
                "general_cents",
                "allocation_id",
                "mixed",
                "uncertain_categories",
            ] {
                if !meta[k].is_null() {
                    row[k] = meta[k].clone();
                }
            }
        }
    }
    pub(crate) fn report(&self, v: &mut Value) {
        if !self.rows.is_empty() {
            v["categories"] = json!(self.rows);
            v["uses_separate_maximum"] = json!(self.separate);
        }
    }
    pub(crate) fn load(
        c: &Connection,
        h: &History,
        e: &Value,
        year: (NaiveDate, NaiveDate),
    ) -> ApiResult<Self> {
        if h.categories.is_empty() {
            return Ok(Self::default());
        }
        let Some(spec) = latest(&h.categories, &json!({"id":e["plan_id"]})) else {
            return Ok(Self::default());
        };
        let mut pools = groups(&spec["groups"])?
            .into_iter()
            .map(|g| Pool::new(g, year.0, year.1))
            .collect::<Vec<_>>();
        if pools.is_empty() {
            return Ok(Self::default());
        }
        let separate = pools.iter().any(|p| p.terms.separate);
        let key = coverage_key(e);
        let mut family = BTreeSet::new();
        for entry in h.enrollments.iter().filter(|x| coverage_key(x) == key) {
            let id = integer(entry, "id")?;
            let personal = entry["patient_id"] == e["patient_id"];
            family.insert(id);
            for pool in pools
                .iter_mut()
                .filter(|p| personal || p.terms.family_cents.is_some())
            {
                if let Some(item) = h.category_usage.iter().rev().find(|r| {
                    r["enrollment_id"] == id
                        && r["category_key"] == pool.key
                        && r["coverage_key"] == key
                        && r["from"] == pool.from
                        && r["through"] == pool.through
                }) {
                    let n = amount(item, "amount_cents")?;
                    pool.refs.push(integer(item, "id")?);
                    pool.shared.external += n;
                    if personal {
                        pool.personal.external += n;
                    }
                    if e["id"] == id {
                        pool.entry = json!({"id":item["id"],"amount_cents":n});
                    }
                }
            }
        }
        let mut claims = BTreeMap::new();
        for claim in h.claims.iter().filter(|x| {
            x["status"] != "void"
                && x["enrollment_id"]
                    .as_i64()
                    .is_some_and(|id| family.contains(&id))
        }) {
            let day = date(claim, "service_date")?;
            if day > year.1 {
                continue;
            }
            let personal = claim["patient_id"] == e["patient_id"];
            let lines = claim["lines"]
                .as_array()
                .ok_or_else(|| bad("Check claim procedure lines."))?;
            let mut distribution = BTreeMap::new();
            for line in lines {
                let code = text(line, "code")?.to_ascii_uppercase();
                let bucket = pools.iter().position(|p| p.terms.matcher.matches(&code));
                distribution.insert(integer(line, "procedure_id")?, bucket);
            }
            let indices = distribution.values().copied().collect::<BTreeSet<_>>();
            if !indices
                .iter()
                .flatten()
                .any(|i| day >= year.0 || pools[*i].terms.period == "lifetime")
            {
                continue;
            }
            let id = integer(claim, "id")?;
            let paid = claim["status"] == "received";
            let boundaries = period(year.0.month(), day)?;
            let mut allocation_id = Value::Null;
            let mut refs = vec![id];
            let mut pieces = None;
            let total = if paid {
                let n = amount(claim, "paid_cents")?;
                if let Some(event) = claim["outcome_id"]
                    .as_i64()
                    .and_then(|id| h.outcomes.get(&id))
                    .filter(|r| {
                        r["claim_id"] == id
                            && r["enrollment_id"] == claim["enrollment_id"]
                            && claim_receipts::check_legacy_returns(c, claim).is_ok()
                    })
                {
                    let mut amounts = BTreeMap::new();
                    for line in event["lines"]
                        .as_array()
                        .ok_or_else(|| bad("Review the payment breakdown."))?
                    {
                        amounts.insert(
                            integer(line, "procedure_id")?,
                            amount(line, "payment_cents")?,
                        );
                    }
                    if amounts.keys().eq(distribution.keys()) && amounts.values().sum::<i64>() == n
                    {
                        pieces = Some(amounts);
                        refs.push(integer(event, "id")?);
                    }
                }
                Some(n)
            } else if let Some(reserve) = h.pending.iter().rev().find(|r| {
                r["claim_id"] == id
                    && r["coverage_key"] == key
                    && r["from"] == boundaries.0.to_string()
                    && r["through"] == boundaries.1.to_string()
            }) {
                let n = amount(reserve, "used_cents")?;
                refs.push(integer(reserve, "id")?);
                if let Some(item) = h
                    .splits
                    .iter()
                    .rev()
                    .find(|r| r["claim_id"] == id && r["reserve_id"] == reserve["id"])
                {
                    pieces = Some(allocations(claim, &item["lines"], n)?);
                    refs.push(integer(item, "id")?);
                    allocation_id = item["id"].clone();
                }
                Some(n)
            } else {
                None
            };
            let mixed = indices.len() > 1;
            let uncertain = claim["enrollment_snapshot"].is_object()
                && coverage_key(&claim["enrollment_snapshot"]) != key
                || mixed && pieces.is_none() && total.is_some_and(|n| n > 0);
            let mut separate_cents = 0;
            for i in indices.into_iter().flatten() {
                let pool = &mut pools[i];
                if day < year.0 && pool.terms.period != "lifetime" {
                    continue;
                }
                let part = if uncertain {
                    0
                } else if mixed {
                    pieces.as_ref().map_or(0, |map| {
                        map.iter()
                            .filter(|(pid, _)| distribution.get(pid) == Some(&Some(i)))
                            .map(|(_, n)| *n)
                            .sum::<i64>()
                    })
                } else {
                    total.unwrap_or_default()
                };
                if pool.terms.separate {
                    separate_cents += part;
                }
                if !personal && pool.terms.family_cents.is_none() {
                    continue;
                }
                pool.refs.extend_from_slice(&refs);
                let add = |sum: &mut Spend| {
                    if uncertain && paid {
                        sum.unknown += 1;
                    } else if uncertain {
                        sum.unpriced += 1;
                    } else if paid {
                        sum.paid += part;
                    } else if total.is_some() {
                        sum.pending += part;
                    } else {
                        sum.unpriced += 1;
                    }
                };
                add(&mut pool.shared);
                if personal {
                    add(&mut pool.personal);
                }
            }
            claims.insert(id,json!({"allocation_id":allocation_id,"mixed":mixed,"uncertain_categories":uncertain,"separate_cents":separate_cents,
            "general_cents":total.map(|n|n-separate_cents)}));
        }
        Ok(Self {
            rows: pools.into_iter().map(Pool::output).collect(),
            claims,
            separate,
        })
    }
}
