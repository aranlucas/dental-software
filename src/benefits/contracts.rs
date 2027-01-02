//! Reviewed estimates of contractual reductions. Neither acceptance nor
//! completion posts a reduction. Only a later, separate adjustment can post.
use super::*;
use serde::{Deserialize, Serialize};

pub(crate) const VERSION: &str = "benefit_contract_versions";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/contracts.js",
            asset("text/javascript", include_str!("../../static/contracts.js")),
        )
        .route(
            "/contracts.css",
            asset("text/css", include_str!("../../static/contracts.css")),
        )
        .route("/api/benefits/contracts/check", post(preview))
        .route("/api/benefits/contracts/save", post(publish))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Period {
    start: NaiveDate,
    through: Option<NaiveDate>,
    include_substitutions: bool,
    include_exclusions: bool,
    include_zero_rate: bool,
    include_limits: bool,
}
fn terms(v: &Value) -> ApiResult<Vec<Period>> {
    let rows = v
        .as_array()
        .filter(|x| x.len() <= 50)
        .ok_or_else(|| bad("Use up to fifty contract periods."))?;
    let mut out = Vec::new();
    for row in rows {
        canonical_day(text(row, "start")?)?;
        if !row["through"].is_null() {
            canonical_day(text(row, "through")?)?;
        }
        let period: Period = serde_json::from_value(row.clone())
            .map_err(|_| bad("Check each contract date and coverage choice."))?;
        if !(1..=9999).contains(&period.start.year())
            || period
                .through
                .is_some_and(|s| s.year() > 9999 || s < period.start)
        {
            return Err(bad(
                "Check the start and end dates of each contract period.",
            ));
        }
        out.push(period);
    }
    out.sort_by_key(|p| p.start);
    if out
        .windows(2)
        .any(|w| w[0].through.is_none_or(|end| end >= w[1].start))
    {
        return Err(bad("Contract periods cannot overlap."));
    }
    Ok(out)
}
pub(crate) struct Contract {
    id: i64,
    schedule: i64,
    matches: bool,
    period: Period,
}
impl Contract {
    pub(crate) fn load(
        c: &Connection,
        plan: &Value,
        service: NaiveDate,
    ) -> ApiResult<Option<Self>> {
        let history = list(c, VERSION)?;
        let Some(version) = latest(&history, plan) else {
            return Ok(None);
        };
        let Some(period) = terms(&version["periods"])?
            .into_iter()
            .find(|x| x.start <= service && x.through.is_none_or(|s| s >= service))
        else {
            return Ok(None);
        };
        let schedule = integer(version, "schedule_version_id")?;
        Ok(Some(Self {
            id: integer(version, "id")?,
            schedule,
            matches: plan["fee_schedule_version_id"] == schedule,
            period,
        }))
    }
    pub(crate) fn apply(&self, line: &mut Value) -> ApiResult<i64> {
        let fee = &line["allowed_fee"];
        let billed = integer(line, "fee_cents")?;
        let original = fee["substitution"]["original_cents"]
            .as_i64()
            .unwrap_or(integer(fee, "allowed_cents")?);
        let p = &self.period;
        let status = if !self.matches {
            "changed_schedule"
        } else if line["exclusion"]["excluded"] == true && !p.include_exclusions {
            "excluded"
        } else if line["limits"]["blocked"] == true && !p.include_limits {
            "limited"
        } else if line["coinsurance"]["percent"] == 0 && !p.include_zero_rate {
            "zero_rate"
        } else if fee["substitution"]["outcome"] == "applied" && !p.include_substitutions {
            "alternate"
        } else if fee["source"] != "fee_schedule" || !fee["scheduled_cents"].is_i64() {
            "missing_fee"
        } else if billed <= original {
            "no_difference"
        } else {
            "applied"
        };
        let amount = if status == "applied" {
            billed - original
        } else {
            0
        };
        if !(0..=billed).contains(&original) || amount > integer(line, "patient_cents")? {
            return Err(bad("Review the estimated patient amount for this service."));
        }
        line["contract"] = json!({"version_id":self.id,"schedule_version_id":self.schedule,"status":status,
          "review_needed":matches!(status,"changed_schedule"|"missing_fee"),"original_allowed_cents":original,"reduction_cents":amount});
        line["patient_cents"] = json!(integer(line, "patient_cents")? - amount);
        Ok(amount)
    }
}
fn check(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["plan_id", "expected_plan", "previous_id", "periods"])?;
    let plan = record(c, "insurance_plans", integer(v, "plan_id")?)?;
    let history = list(c, VERSION)?;
    let prev = latest(&history, &plan);
    if v["expected_plan"] != plan
        || prev.map(|v| &v["id"]).unwrap_or(&Value::Null) != &v["previous_id"]
    {
        return Err(conflict(
            "The plan or its contract changed. Reopen the plan.",
        ));
    }
    let periods = terms(&v["periods"])?;
    let fees = plan["fee_schedule_version_id"].as_i64();
    if !periods.is_empty() && fees.is_none() {
        return Err(bad(
            "Assign an allowed fee schedule before estimating write-offs.",
        ));
    }
    let price_list = if let Some(id) = fees {
        let f = record(c, "fee_schedule_versions", id)?;
        if f["purpose"].as_str().unwrap_or("allowed") != "allowed" {
            return Err(bad("Choose an allowed fee schedule."));
        }
        json!({"name":f["name"],"revision":f["revision"],"id":f["id"]})
    } else {
        Value::Null
    };
    let versions = list(c, substitutions::VERSION)?;
    let enrollments = list(c, "enrollments")?
        .into_iter()
        .filter(|x| x["plan_id"] == plan["id"])
        .map(|x| x["id"].clone())
        .collect::<Vec<_>>();
    let changed = if let Some(prev) = prev {
        prev["periods"] != json!(periods)
            || (!periods.is_empty()
                && prev["schedule_version_id"] != plan["fee_schedule_version_id"])
    } else {
        !periods.is_empty()
    };
    let mut out = json!({"plan_id":plan["id"],"previous_id":v["previous_id"],"schedule_version_id":fees,"schedule":price_list,"changed":changed,
        "periods":periods,"enrollments":enrollments.len(),"local_id":latest(&versions,&plan).map(|x|&x["id"]),
        "shared_id":substitutions::practice::active(&versions,&plan).map(|x|&x["id"])});
    out["digest"] = json!(sha256_hex(&json!([&out, v, enrollments]).to_string()));
    Ok(out)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(check(&c, &v)?))
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["selection", "digest", "source", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, VERSION, &v)?;
    if let Some(r) = old {
        return Ok(Json(r));
    }
    let review = check(&tx, &v["selection"])?;
    if review["digest"] != v["digest"] {
        return Err(conflict(
            "The reviewed contract or enrollment list changed. Check again.",
        ));
    }
    if review["changed"] != true {
        return Err(bad(
            "Change at least one period or review a revised fee assignment.",
        ));
    }
    let edition = if let Some(id) = review["previous_id"].as_i64() {
        integer(&record(&tx, VERSION, id)?, "edition")?
            .checked_add(1)
            .ok_or_else(|| bad("Edition limit exceeded."))?
    } else {
        1
    };
    let saved = create(
        &tx,
        VERSION,
        json!({"plan_id":review["plan_id"],"previous_id":review["previous_id"],"schedule_version_id":review["schedule_version_id"],
          "periods":review["periods"],"edition":edition,"source":source(&v)?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
