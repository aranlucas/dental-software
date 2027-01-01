//! Admin-only provider compensation estimates. These sheets have no
//! financial side effects. Profiles, reviewed sources and approval events
//! stay available even when a new profile or a replacement is issued.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, optional, signed_attempt, transition};

mod calculation;
mod sources;
const PROFILE: &str = "provider_pay_profiles";
const RUN: &str = "provider_pay_reviews";
pub(crate) const RECORDS: &[&str] = &[PROFILE, RUN];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/provider-pay.js",
            asset(
                "text/javascript",
                include_str!("../../static/provider-pay.js"),
            ),
        )
        .route(
            "/provider-pay.css",
            asset("text/css", include_str!("../../static/provider-pay.css")),
        )
        .route("/api/income/compensation/profile", post(profile))
        .route("/api/income/compensation/preview", post(preview))
        .route("/api/income/compensation/record", post(record_review))
        .route("/api/income/compensation/check", post(check))
        .route("/api/income/compensation/decision", post(decision))
}
fn limited<'a>(v: &'a Value, key: &str, max: usize) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use a single line of up to {max} characters for {key}."
        )));
    }
    Ok(s)
}
fn bounded(v: &Value, key: &str, low: i64, high: i64) -> ApiResult<i64> {
    let n = integer(v, key)?;
    if (low..=high).contains(&n) {
        Ok(n)
    } else {
        Err(bad(&format!("Check the range of {key}.")))
    }
}
fn terms(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &["basis", "tiers", "daily_cents", "lab_bps", "exclude_codes"],
    )?;
    choice(v, "basis", &["gross", "net", "applied"])?;
    let daily = bounded(v, "daily_cents", 0, 100_000_000)?;
    let lab = bounded(v, "lab_bps", 0, 10_000)?;
    let mut thresholds = Vec::new();
    let mut prior = -1;
    for item in v["tiers"]
        .as_array()
        .filter(|r| (1..=10).contains(&r.len()))
        .ok_or_else(|| bad("Use a fixed rate or up to ten marginal rates."))?
    {
        object(item, &["from_cents", "rate_bps"])?;
        let start = bounded(item, "from_cents", 0, 1_000_000_000_000)?;
        let bps = bounded(item, "rate_bps", 0, 10_000)?;
        if (prior < 0 && start != 0) || start <= prior {
            return Err(bad(
                "Start the first tier at zero and enter higher thresholds in order.",
            ));
        }
        prior = start;
        thresholds.push(json!({"from_cents":start,"rate_bps":bps}));
    }
    if daily == 0 && thresholds.iter().all(|t| t["rate_bps"] == 0) {
        return Err(bad("Set a positive share or daily guarantee."));
    }
    let mut exclude = BTreeSet::new();
    for item in v["exclude_codes"]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("Enter up to 100 procedure codes to exclude."))?
    {
        let code = item
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))
            .ok_or_else(|| bad("Check each excluded code."))?;
        if !exclude.insert(code.to_ascii_uppercase()) {
            return Err(bad("List each excluded code once."));
        }
    }
    Ok(
        json!({"basis":text(v,"basis")?,"daily_cents":daily,"lab_bps":lab,"tiers":thresholds,"exclude_codes":exclude}),
    )
}
fn latest(c: &Connection, name: &str) -> ApiResult<Option<Value>> {
    Ok(list(c, PROFILE)?
        .into_iter()
        .rev()
        .find(|p| p["provider"] == name))
}
async fn profile(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "provider",
            "previous_id",
            "terms",
            "status",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    let name = limited(&v, "provider", 200)?;
    let note = limited(&v, "note", 500)?;
    choice(&v, "status", &["active", "retired"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prev) = signed_attempt(&tx, PROFILE, &v)?;
    if let Some(old) = prev {
        return Ok(Json(old));
    }
    let old = latest(&tx, name)?.unwrap_or(Value::Null);
    if old["id"].as_i64().unwrap_or(0) != integer(&v, "previous_id")? {
        return Err(conflict(
            "A new provider profile is available. Check the latest rates.",
        ));
    }
    if old.is_null()
        && !list(&tx, "providers")?.iter().any(|r| r["name"] == name)
        && !list(&tx, "procedures")?
            .iter()
            .any(|p| p["status"] == "completed" && p["provider"] == name)
        && !list(&tx, "lab_slips")?
            .iter()
            .any(|s| s["provider"] == name)
    {
        return Err(bad(
            "Choose an existing provider or a name on completed work or a lab order.",
        ));
    }
    let status = text(&v, "status")?;
    let details = if status == "retired" {
        if old["status"] != "active" || !v["terms"].is_null() {
            return Err(bad("Only an active profile can be retired."));
        }
        old["terms"].clone()
    } else {
        terms(&v["terms"])?
    };
    if old["status"] == status && old["terms"] == details {
        return Err(bad("Change a rate or rule before saving another version."));
    }
    let saved = create(
        &tx,
        PROFILE,
        json!({"provider":name,"previous_id":old["id"],"version":old["version"].as_i64().unwrap_or(0)+1,"terms":details,"status":status,"note":note,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
fn verify_period(c: &Connection, req: &Value) -> ApiResult<Value> {
    let p = record(c, PROFILE, integer(req, "profile_id")?)?;
    let name = text(&p, "provider")?;
    if p["status"] != "active" || latest(c, name)?.is_none_or(|active| active["id"] != p["id"]) {
        return Err(conflict("Select this provider’s current active profile."));
    }
    let from = past_day(req, "from")?;
    let through = past_day(req, "through")?;
    for prior in list(c, RUN)? {
        if prior["provider"] == name
            && prior["status"] != "void"
            && date(&prior, "from")? <= through
            && date(&prior, "through")? >= from
        {
            return Err(conflict(
                "A pending or approved estimate covers this provider and period. Review that record before replacing it.",
            ));
        }
    }
    calculation::build(c, &p, req)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(verify_period(&c, &v)?))
}
fn changed() -> ApiError {
    conflict("Pay terms or source activity changed. Review the current calculation.")
}
async fn record_review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "request",
            "digest",
            "expected_cents",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, RUN, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let q = &v["request"];
    let sheet = verify_period(&tx, q)?;
    if sheet["digest"] != v["digest"] || sheet["estimate_cents"] != v["expected_cents"] {
        return Err(changed());
    }
    let saved = create(
        &tx,
        RUN,
        json!({"provider":sheet["provider"],"profile_id":sheet["profile_id"],"from":sheet["from"],"through":sheet["through"],"request":q,"sheet":sheet,"status":"review","events":[],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
fn inspect(c: &Connection, run: &Value) -> ApiResult<Value> {
    let name = text(run, "provider")?;
    let profile = record(c, PROFILE, integer(run, "profile_id")?)?;
    let same = latest(c, name)?.is_some_and(|p| p["id"] == profile["id"]);
    let updated = calculation::build(c, &profile, &run["request"])?;
    Ok(
        json!({"current_profile":same,"source_matches":updated["digest"]==run["sheet"]["digest"],"updated":updated}),
    )
}
async fn check(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["review_id"])?;
    let c = lock(&db)?;
    let item = record(&c, RUN, integer(&v, "review_id")?)?;
    Ok(Json(inspect(&c, &item)?))
}
async fn decision(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "review_id",
            "revision",
            "digest",
            "status",
            "note",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    choice(&v, "status", &["approved", "void"])?;
    let note = limited(&v, "note", 500)?;
    let status = text(&v, "status")?;
    let mut run = record(&tx, RUN, integer(&v, "review_id")?)?;
    check_revision(&run, &v)?;
    if v["confirm"] != true || v["digest"] != run["sheet"]["digest"] {
        return Err(bad("Confirm the reviewed pay estimate."));
    }
    if run["status"] == "void" || status == "approved" && run["status"] != "review" {
        return Err(conflict(
            "This estimate is no longer awaiting that decision.",
        ));
    }
    if status == "approved" {
        let result = inspect(&tx, &run)?;
        if result["current_profile"] != true || result["source_matches"] != true {
            return Err(changed());
        }
    }
    transition(&tx, RUN, &mut run, json!({"status":status,"note":note}))?;
    tx.commit()?;
    Ok(Json(run))
}
