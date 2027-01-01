//! Explicitly enabled, manually reviewed monthly guarantor adjustments.
//! The billed base excludes prior finance costs and pending payment plans.
use super::*;
use register::{Book, add};
mod posting;
mod worklist;

pub(crate) const RULE: &str = "overdue_fee_rules";
pub(crate) const AGREEMENT: &str = "overdue_fee_terms";
pub(crate) const RUN: &str = "overdue_fee_batches";
pub(crate) const CHARGE: &str = "overdue_charges";
pub(crate) const VOID: &str = "overdue_charge_corrections";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/late-fees.js",
            asset("text/javascript", include_str!("../../static/late-fees.js")),
        )
        .route(
            "/late-fees.css",
            asset("text/css", include_str!("../../static/late-fees.css")),
        )
        .route("/api/cycles/fees/rule", post(rule))
        .route("/api/cycles/fees/terms", post(terms))
        .route("/api/cycles/fees/work", get(work))
        .route("/api/cycles/fees/preview", post(posting::preview))
        .route("/api/cycles/fees/post", post(posting::apply))
        .route("/api/cycles/fees/offset", post(posting::offset))
}
fn line<'a>(v: &'a Value, key: &str, max: usize) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use one line of up to {max} characters for {key}."
        )));
    }
    Ok(s)
}
fn normalized(s: &str) -> String {
    s.trim().to_lowercase()
}
fn rules(c: &Connection) -> ApiResult<BTreeMap<String, Value>> {
    let mut values = BTreeMap::new();
    for r in list(c, RULE)? {
        values.insert(normalized(text(&r, "billing_type")?), r);
    }
    Ok(values)
}
fn limits(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "method",
            "amount_cents",
            "annual_bps",
            "age_days",
            "balance_min_cents",
            "skip_below_cents",
            "minimum_cents",
            "maximum_cents",
            "delivery_days",
        ],
    )?;
    choice(v, "method", &["flat", "annual"])?;
    let method = text(v, "method")?;
    let flat = bounded(v, "amount_cents", 0, 100_000_000)?;
    let rate = bounded(v, "annual_bps", 0, 10_000)?;
    let days = bounded(v, "age_days", 1, 3650)?;
    let threshold = bounded(v, "balance_min_cents", 0, 100_000_000)?;
    let skip = bounded(v, "skip_below_cents", 0, 100_000_000)?;
    let min = bounded(v, "minimum_cents", 0, 100_000_000)?;
    let max = bounded(v, "maximum_cents", 0, 100_000_000)?;
    let delivery = bounded(v, "delivery_days", 0, 365)?;
    if method == "flat" && (flat == 0 || rate != 0 || skip != 0 || min != 0 || max != 0) {
        return Err(bad(
            "Enter one fixed charge without a rate, minimum or cap.",
        ));
    }
    if method == "annual" && (rate == 0 || flat != 0 || max > 0 && max < min.max(skip)) {
        return Err(bad(
            "Use a positive annual rate and a cap at least as high as both minimums.",
        ));
    }
    Ok(
        json!({"method":method,"amount_cents":flat,"annual_bps":rate,"age_days":days,"balance_min_cents":threshold,
 "skip_below_cents":skip,"minimum_cents":min,"maximum_cents":max,"delivery_days":delivery}),
    )
}
async fn rule(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "billing_type",
            "previous_id",
            "policy",
            "enabled",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let name = line(&v, "billing_type", 50)?;
    let note = line(&v, "note", 500)?;
    let enabled = v["enabled"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to offer this rule."))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, RULE, &v)?;
    if let Some(item) = replay {
        return Ok(Json(item));
    }
    let prev = rules(&tx)?.remove(&normalized(name)).unwrap_or(Value::Null);
    if prev["id"] != v["previous_id"] {
        return Err(conflict("Review the current rule for this billing type."));
    }
    let policy = if enabled {
        limits(&v["policy"])?
    } else {
        if !v["policy"].is_null() || prev["enabled"] != true {
            return Err(bad("Select an enabled rule to retire."));
        }
        prev["policy"].clone()
    };
    if prev["enabled"] == enabled && prev["policy"] == policy {
        return Err(bad("Change the terms before creating another version."));
    }
    let saved = create(
        &tx,
        RULE,
        json!({"billing_type":name,"previous_id":prev["id"],"version":prev["version"].as_i64().unwrap_or(0)+1,
 "enabled":enabled,"policy":policy,"note":note,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
async fn work(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let desk = worklist::Desk::load(&c)?;
    let rows = desk
        .book
        .members
        .keys()
        .map(|&id| desk.review(id))
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(json!({"today":desk.book.day,"rows":rows})))
}
async fn terms(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "enabled",
            "reference",
            "digest",
            "request_id",
            "confirm",
        ],
    )?;
    let head = integer(&v, "patient_id")?;
    let enabled = v["enabled"]
        .as_bool()
        .ok_or_else(|| bad("Choose to enable or stop charges."))?;
    let reference = line(&v, "reference", 300)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, AGREEMENT, &v)?;
    if let Some(item) = replay {
        return Ok(Json(item));
    }
    let desk = worklist::Desk::load(&tx)?;
    let row = desk.review(head)?;
    if row["digest"] != v["digest"] {
        return Err(stale());
    }
    if enabled && (row["can_enable"] != true || row["authorized"] == true)
        || !enabled && row["enabled"] != true
    {
        return Err(conflict(
            "Check the household billing setup and current terms.",
        ));
    }
    let saved = create(
        &tx,
        AGREEMENT,
        json!({"patient_id":head,"previous_id":row["agreement_id"],"preference_id":row["preference_id"],
 "rule_id":row["rule_id"],"enabled":enabled,"reference":reference,"identity":row["identity"],"day":desk.book.day,
 "fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
fn stale() -> ApiError {
    conflict("A household, rule or account changed. Refresh and review the charge again.")
}
