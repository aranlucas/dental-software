//! Group-specific maxima, including lifetime pools outside the general
//! annual limit. Only the checked office projection spends these estimates.
use super::*;
use crate::code_rules::Matcher;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
mod totals;
pub(crate) use totals::Classified;
pub(crate) const VERSION: &str = "benefit_categories";
pub(crate) const USAGE: &str = "category_usage";
pub(crate) const SPLIT: &str = "category_allocations";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/categories.js",
            asset(
                "text/javascript",
                include_str!("../../static/categories.js"),
            ),
        )
        .route("/api/benefits/categories", post(replace))
        .route("/api/benefits/usage", post(usage))
        .route("/api/benefits/split", post(split))
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Category {
    name: String,
    matcher: Matcher,
    period: String,
    separate: bool,
    individual_cents: i64,
    family_cents: Option<i64>,
}
impl Category {
    fn key(&self) -> String {
        sha256_hex(&json!([self.period, self.separate, self.matcher]).to_string())
    }
}
fn groups(value: &Value) -> ApiResult<Vec<Category>> {
    let mut data = serde_json::from_value::<Vec<Category>>(value.clone())
        .map_err(|_| bad("Check the service categories and dollar limits."))?;
    if data.len() > 30 {
        return Err(bad("Use up to 30 categories per plan."));
    }
    let mut seen = BTreeSet::new();
    for g in &mut data {
        g.name = g.name.trim().to_string();
        if g.name.is_empty() || g.name.chars().count() > 80 || !seen.insert(g.name.to_lowercase()) {
            return Err(bad("Choose a unique name of 1–80 characters per category."));
        }
        g.matcher.normalize()?;
        match &mut g.matcher {
            Matcher::Codes { codes } => codes.sort(),
            Matcher::Range { .. } => {}
            Matcher::All => return Err(bad("Choose a specific group or range of codes.")),
        }
        if !matches!(g.period.as_str(), "annual" | "lifetime")
            || !(0..=100_000_000).contains(&g.individual_cents)
            || g.family_cents
                .is_some_and(|n| !(0..=100_000_000).contains(&n))
        {
            return Err(bad("Use yearly or lifetime limits of $0 to $1,000,000."));
        }
    }
    if data.iter().enumerate().any(|(i, a)| {
        data.iter()
            .skip(i + 1)
            .any(|b| a.matcher.overlaps(&b.matcher))
    }) {
        return Err(bad(
            "Assign each code to just one category. Check code lists and ranges.",
        ));
    }
    Ok(data)
}
pub(super) fn basis(versions: &[Value], plan: &Value) -> ApiResult<Value> {
    let Some(v) = latest(versions, plan) else {
        return Ok(Value::Null);
    };
    let mut keys = groups(&v["groups"])?
        .into_iter()
        .filter(|g| g.separate)
        .map(|g| g.key())
        .collect::<Vec<_>>();
    keys.sort();
    Ok(if keys.is_empty() {
        Value::Null
    } else {
        json!(sha256_hex(&json!(keys).to_string()))
    })
}
async fn replace(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "plan_id",
            "expected_plan",
            "previous_id",
            "groups",
            "source",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, VERSION, &v)?;
    if let Some(old) = old {
        return Ok(Json(old));
    }
    let id = integer(&v, "plan_id")?;
    let p = record(&tx, "insurance_plans", id)?;
    let versions = list(&tx, VERSION)?;
    let last = latest(&versions, &p);
    if p != v["expected_plan"] || json!(last.map(|v| &v["id"])) != v["previous_id"] {
        return Err(conflict(
            "The plan or its categories changed. Reopen the editor.",
        ));
    }
    let categories = groups(&v["groups"])?;
    if last.is_some_and(|x| x["groups"] == json!(categories))
        || last.is_none() && categories.is_empty()
    {
        return Err(bad("Change at least one category term."));
    }
    let number = last.and_then(|x| x["edition"].as_i64()).unwrap_or_default() + 1;
    let item = create(
        &tx,
        VERSION,
        json!({"plan_id":id,"edition":number,"groups":categories,
    "previous_id":v["previous_id"],"source":source(&v)?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
async fn usage(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "enrollment_id",
            "service_date",
            "digest",
            "category_key",
            "amount_cents",
            "source",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, USAGE, &v)?;
    if let Some(old) = old {
        return Ok(Json(old));
    }
    let summary = review(&tx, &v)?;
    if summary["digest"] != v["digest"] {
        return Err(conflict(
            "The plan or category spending changed. Refresh the benefits first.",
        ));
    }
    let key = text(&v, "category_key")?;
    let row = summary["categories"]
        .as_array()
        .and_then(|xs| xs.iter().find(|x| x["key"] == key))
        .ok_or_else(|| bad("Choose an active service category."))?;
    let amount = amount(&v, "amount_cents")?;
    let item = create(
        &tx,
        USAGE,
        json!({"patient_id":v["patient_id"],"enrollment_id":v["enrollment_id"],"plan_id":summary["plan_id"],"coverage_key":summary["member_key"],
   "category_key":key,"name":row["name"],"from":row["from"],"through":row["through"],"amount_cents":amount,"previous_id":row["entry"]["id"],
   "source":source(&v)?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}

fn allocations(claim: &Value, rows: &Value, expected: i64) -> ApiResult<BTreeMap<i64, i64>> {
    let data = rows
        .as_array()
        .ok_or_else(|| bad("Assign an amount to each procedure."))?;
    let lines = claim["lines"]
        .as_array()
        .ok_or_else(|| bad("Review the claim’s services."))?;
    let mut map = BTreeMap::new();
    let mut sum = 0;
    if data.len() != lines.len() {
        return Err(bad("Assign all claim services."));
    }
    for (l, x) in lines.iter().zip(data) {
        object(x, &["procedure_id", "amount_cents"])?;
        let id = integer(x, "procedure_id")?;
        let n = amount(x, "amount_cents")?;
        if l["procedure_id"] != id || map.insert(id, n).is_some() || n > integer(l, "fee_cents")? {
            return Err(bad(
                "Assign the original services in order without exceeding a fee.",
            ));
        }
        sum += n;
    }
    if sum != expected {
        return Err(bad(
            "The entered amounts must add up to the claim estimate.",
        ));
    }
    Ok(map)
}
async fn split(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "enrollment_id",
            "service_date",
            "digest",
            "claim_id",
            "lines",
            "source",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, SPLIT, &v)?;
    if let Some(old) = old {
        return Ok(Json(old));
    }
    let summary = review(&tx, &v)?;
    if summary["digest"] != v["digest"] {
        return Err(conflict(
            "The claim or benefit figures changed. Review them again.",
        ));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "claim_id")?;
    let claim = on_patient(&tx, pid, "claims", id)?;
    let row = summary["claims"]
        .as_array()
        .and_then(|xs| {
            xs.iter().find(|x| {
                x["id"] == id
                    && x["pending"] == true
                    && x["reserve_id"].is_number()
                    && x["mixed"] == true
                    && claim["enrollment_id"] == v["enrollment_id"]
            })
        })
        .ok_or_else(|| {
            conflict("Choose a mixed pending claim with a current estimate on this enrollment.")
        })?;
    allocations(&claim, &v["lines"], integer(row, "used_cents")?)?;
    let item = create(
        &tx,
        SPLIT,
        json!({"patient_id":pid,"claim_id":id,"enrollment_id":v["enrollment_id"],"reserve_id":row["reserve_id"],"lines":v["lines"],
     "previous_id":row["allocation_id"],"source":source(&v)?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}

pub(crate) struct Cap {
    matcher: Matcher,
    name: String,
    separate: bool,
    remaining: i64,
}
impl Cap {
    pub(crate) fn load(s: &Value, include: bool) -> ApiResult<Vec<Self>> {
        s["categories"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                Ok(Self {
                    matcher: serde_json::from_value(r["matcher"].clone())
                        .map_err(|_| bad("Check category codes."))?,
                    name: text(r, "name")?.to_string(),
                    separate: r["separate"] == true,
                    remaining: integer(
                        r,
                        if include {
                            "available_cents"
                        } else {
                            "remaining_cents"
                        },
                    )?,
                })
            })
            .collect()
    }
    pub(crate) fn select<'a>(caps: &'a mut [Self], code: &str) -> Option<&'a mut Self> {
        let code = code.trim().to_ascii_uppercase();
        caps.iter_mut().find(|x| x.matcher.matches(&code))
    }
    pub(crate) fn ceiling(&self, general: i64) -> i64 {
        if self.separate {
            self.remaining
        } else {
            self.remaining.min(general)
        }
    }
    pub(crate) fn apply(&mut self, paid: i64) -> Value {
        let before = self.remaining;
        self.remaining = (before - paid).max(0);
        json!({"name":self.name,"separate":self.separate,"before_cents":before,"remaining_cents":self.remaining})
    }
}
