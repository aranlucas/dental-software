//! Plan benefit periods, outside usage and reviewed reservations for pending
//! claims. None of these entries post, transmit or change a payer outcome.
use super::*;
use chrono::{Datelike, Duration};
use workflow::{create, object, on_patient, signed_attempt};
pub(crate) mod balance;
pub(crate) mod categories;
pub(crate) mod contracts;
pub(crate) mod limits;
pub(crate) mod projections;
pub(crate) mod substitutions;
pub(crate) mod visits;
pub(crate) const POLICY: &str = "benefit_calendars";
pub(crate) const OUTSIDE: &str = "benefit_usage";
pub(crate) const PENDING: &str = "benefit_reserves";
pub(crate) const RECORDS: &[&str] = &[
    POLICY,
    eligibility::reconcile::REVIEW,
    OUTSIDE,
    PENDING,
    substitutions::VERSION,
    contracts::VERSION,
    projections::QUOTE,
    projections::WITHDRAW,
    limits::EDITION,
    limits::EVENT,
    visits::REVIEW,
    categories::VERSION,
    categories::USAGE,
    categories::SPLIT,
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/coordination-methods.js",
            asset(
                "text/javascript",
                include_str!("../static/coordination-methods.js"),
            ),
        )
        .merge(contracts::routes())
        .merge(substitutions::routes())
        .merge(projections::routes())
        .merge(limits::routes())
        .merge(categories::routes())
        .merge(visits::routes())
        .route(
            "/benefits.js",
            asset("text/javascript", include_str!("../static/benefits.js")),
        )
        .route(
            "/benefits.css",
            asset("text/css", include_str!("../static/benefits.css")),
        )
        .route("/api/benefits/calendar", post(calendar))
        .route("/api/benefits/balance", post(statement))
        .route("/api/benefits/record", post(record_usage))
}
fn amount(v: &Value, k: &str) -> ApiResult<i64> {
    let n = integer(v, k)?;
    if !(0..=100_000_000).contains(&n) {
        return Err(bad("Amounts must be between zero and $1,000,000."));
    }
    Ok(n)
}
fn optional(v: &Value, k: &str) -> ApiResult<Option<i64>> {
    if v[k].is_null() {
        Ok(None)
    } else {
        Ok(Some(amount(v, k)?))
    }
}
fn source(v: &Value) -> ApiResult<&str> {
    let name = text(v, "source")?.trim();
    if name.is_empty() || name.chars().count() > 500 {
        return Err(bad(
            "Describe the source or correction in 1–500 characters.",
        ));
    }
    Ok(name)
}
pub(crate) fn latest<'a>(rows: &'a [Value], plan: &Value) -> Option<&'a Value> {
    rows.iter().rev().find(|r| r["plan_id"] == plan["id"])
}
pub(crate) fn stamp(
    mut plan: Value,
    periods: &[Value],
    groups: &[Value],
    substitutions: &[Value],
    contracts: &[Value],
) -> Value {
    if let Some(entry) = latest(contracts, &plan) {
        plan["contract_version_id"] = entry["id"].clone();
    }
    if let Some(entry) = substitutions::practice::change(substitutions, &plan) {
        plan["shared_substitution_id"] = entry["id"].clone();
    }
    if let Some(entry) = latest(substitutions, &plan) {
        plan["substitution_version_id"] = entry["id"].clone();
    }
    if let Some(category) = latest(groups, &plan) {
        plan["category_version_id"] = category["id"].clone();
    }
    if let Some(calendar) = latest(periods, &plan) {
        plan["benefit_calendar_id"] = calendar["id"].clone();
    }
    plan
}
pub(crate) fn period(month: u32, on: NaiveDate) -> ApiResult<(NaiveDate, NaiveDate)> {
    let year = on.year() - i32::from(on.month() < month);
    let start =
        NaiveDate::from_ymd_opt(year, month, 1).ok_or_else(|| bad("Invalid renewal month."))?;
    let end = NaiveDate::from_ymd_opt(year + 1, month, 1)
        .and_then(|d| d.checked_sub_signed(Duration::days(1)))
        .ok_or_else(|| bad("Invalid benefit period."))?;
    if !(1..=9998).contains(&year) {
        return Err(bad("Choose a full benefit year within the date range."));
    }
    Ok((start, end))
}
async fn calendar(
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
            "renewal_month",
            "family_max_cents",
            "family_deductible_cents",
            "source",
            "confirm",
            "request_id",
        ],
    )?;
    let id = integer(&v, "plan_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, old) = signed_attempt(&tx, POLICY, &v)?;
    if let Some(p) = old {
        return Ok(Json(p));
    }
    let plan = record(&tx, "insurance_plans", id)?;
    let calendars = list(&tx, POLICY)?;
    let previous = latest(&calendars, &plan);
    if plan != v["expected_plan"]
        || previous.map(|p| &p["id"]).unwrap_or(&Value::Null) != &v["previous_id"]
    {
        return Err(conflict(
            "This plan or calendar changed. Review the latest terms.",
        ));
    }
    let month = integer(&v, "renewal_month")?;
    if !(1..=12).contains(&month) {
        return Err(bad("Choose the first month of the benefit year."));
    }
    let limit = optional(&v, "family_max_cents")?;
    let threshold = optional(&v, "family_deductible_cents")?;
    let terms =
        json!({"renewal_month":month,"family_max_cents":limit,"family_deductible_cents":threshold});
    if previous.is_some_and(|p| p["terms"] == terms) {
        return Err(bad("Change a limit or renewal month before saving."));
    }
    let item = publish_calendar(
        &tx,
        &plan,
        previous,
        terms,
        source(&v)?,
        Some((&v["request_id"], &fingerprint)),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
pub(crate) fn publish_calendar(
    c: &Connection,
    plan: &Value,
    previous: Option<&Value>,
    terms: Value,
    source: &str,
    request: Option<(&Value, &str)>,
) -> ApiResult<Value> {
    let revision = previous.and_then(|p| p["edition"].as_i64()).unwrap_or(0) + 1;
    let mut item = json!({"plan_id":plan["id"],"edition":revision,"previous_id":previous.map(|p|&p["id"]),"plan_snapshot":plan,
        "terms":terms,"source":source});
    if let Some((id, fp)) = request {
        item["request_id"] = id.clone();
        item["fingerprint"] = json!(fp)
    }
    create(c, POLICY, item)
}
fn review(c: &Connection, v: &Value) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    let e = on_patient(c, pid, "enrollments", integer(v, "enrollment_id")?)?;
    let history = balance::History::load(c)?;
    history.summary(c, &e, date(v, "service_date")?)
}
async fn statement(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "enrollment_id", "service_date"])?;
    let c = lock(&db)?;
    let summary = review(&c, &v)?;
    audit(
        &c,
        "review_benefit_usage",
        "enrollments",
        integer(&v, "enrollment_id")?,
    )?;
    Ok(Json(summary))
}
async fn record_usage(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "enrollment_id",
            "service_date",
            "digest",
            "claim_id",
            "used_cents",
            "deductible_cents",
            "source",
            "confirm",
            "request_id",
        ],
    )?;
    let kind = if v["claim_id"].is_null() {
        OUTSIDE
    } else {
        PENDING
    };
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, retry) = signed_attempt(&tx, kind, &v)?;
    if let Some(row) = retry {
        return Ok(Json(row));
    }
    let snapshot = review(&tx, &v)?;
    if snapshot["digest"] != v["digest"] {
        return Err(conflict(
            "The benefit period, usage or claims changed. Refresh the balance before recording figures.",
        ));
    }
    let n = amount(&v, "used_cents")?;
    let m = amount(&v, "deductible_cents")?;
    let previous = if kind == PENDING {
        let id = integer(&v, "claim_id")?;
        let claim = snapshot["claims"]
            .as_array()
            .and_then(|xs| {
                xs.iter().find(|x| {
                    x["id"] == id
                        && x["enrollment_id"] == v["enrollment_id"]
                        && x["pending"] == true
                })
            })
            .ok_or_else(|| {
                conflict("Choose a pending claim for this enrollment and benefit year.")
            })?;
        if n + m > integer(claim, "total_cents")? {
            return Err(bad(
                "The estimated payment and deductible cannot exceed the claim total.",
            ));
        }
        claim["reserve_id"].clone()
    } else {
        snapshot["outside"]["id"].clone()
    };
    let r = publish_usage(
        &tx,
        &snapshot,
        &json!({"claim_id":v["claim_id"],"previous_id":previous,
        "used_cents":n,"deductible_cents":m,"source":source(&v)?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(r))
}

pub(crate) fn publish_usage(c: &Connection, snapshot: &Value, v: &Value) -> ApiResult<Value> {
    let kind = if v["claim_id"].is_null() {
        OUTSIDE
    } else {
        PENDING
    };
    let mut item = json!({"patient_id":snapshot["patient_id"],"enrollment_id":snapshot["enrollment_id"],"plan_id":snapshot["plan_id"],"coverage_key":snapshot["member_key"],
       "from":snapshot["from"],"through":snapshot["through"],"usage_date":snapshot["service_date"],"previous_id":v["previous_id"],
       "claim_id":v["claim_id"],"category_basis":snapshot["category_basis"],"used_cents":amount(v,"used_cents")?,"deductible_cents":amount(v,"deductible_cents")?,"source":source(v)?});
    for key in ["request_id", "fingerprint", "response_id"] {
        if !v[key].is_null() {
            item[key] = v[key].clone();
        }
    }
    create(c, kind, item)
}
