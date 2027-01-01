//! Source costs use office-entered evidence and never create a ledger entry.
//! Keep corrections, reported dates and the monthly plan available for audit.
use super::*;
use workflow::{create, signed_attempt};
mod results;
mod tracking;
pub(crate) const SPEND: &str = "acquisition_costs";
pub(crate) const BUDGET: &str = "acquisition_budgets";
pub(crate) const PRIVATE: &[&str] = &[SPEND, BUDGET];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(tracking::routes())
        .route("/api/marketing/record", post(record_change))
        .route("/api/marketing/results", post(results::read))
        .route(
            "/marketing.js",
            asset("text/javascript", include_str!("../../static/marketing.js")),
        )
        .route(
            "/marketing-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/marketing-model.js"),
            ),
        )
        .route(
            "/marketing.css",
            asset("text/css", include_str!("../../static/marketing.css")),
        )
}
fn label<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    let name = text(v, k)?;
    if name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err(bad(
            "Enter a short, single-line reference without personal information.",
        ));
    }
    Ok(name)
}
fn eligible(row: &Value) -> bool {
    matches!(
        row["kind"].as_str(),
        Some("campaign" | "community" | "other")
    )
}
fn root(row: &Value) -> i64 {
    row["expense_id"]
        .as_i64()
        .unwrap_or_else(|| history::key(row, "id"))
}
fn latest(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    Ok(list(c, SPEND)?.into_iter().map(|v| (root(&v), v)).collect())
}
fn budgets(c: &Connection) -> ApiResult<BTreeMap<(i64, NaiveDate), Value>> {
    list(c, BUDGET)?
        .into_iter()
        .map(|v| {
            Ok((
                (
                    integer(&v, "source_id")?,
                    canonical_day(text(&v, "month")?)?,
                ),
                v,
            ))
        })
        .collect()
}
fn stale() -> ApiError {
    conflict("The source, cost or budget changed. Refresh before saving.")
}
fn amount(v: &Value) -> ApiResult<i64> {
    let n = integer(v, "amount_cents")?;
    if !(0..=1_000_000_000).contains(&n) {
        return Err(bad("Use a nonnegative amount up to 10,000,000."));
    }
    Ok(n)
}
fn validate_source(c: &Connection, v: &Value) -> ApiResult<Value> {
    let s = sources::active(c, integer(v, "source_version_id")?)?;
    if !eligible(&s) {
        return Err(bad("Select a campaign, community or other public source."));
    }
    Ok(s)
}
fn budget(c: &Connection, v: &Value, fingerprint: &str) -> ApiResult<Value> {
    object(
        v,
        &[
            "action",
            "source_version_id",
            "month",
            "last_id",
            "amount_cents",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let s = validate_source(c, v)?;
    let source = sources::root(&s);
    let month = canonical_day(text(v, "month")?)?;
    if chrono::Datelike::day(&month) != 1 {
        return Err(bad("Choose the first day of the budget month."));
    }
    if budgets(c)?
        .get(&(source, month))
        .map(|e| &e["id"])
        .unwrap_or(&Value::Null)
        != &v["last_id"]
    {
        return Err(stale());
    }
    create(
        c,
        BUDGET,
        json!({"source_id":source,"source_version_id":s["id"],"source_name":s["name"],"month":month,
 "amount_cents":amount(v)?,"note":text(v,"note")?,"supersedes":v["last_id"],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )
}
fn normalize_ref(t: &str) -> String {
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn spend(c: &Connection, v: &Value, fp: &str) -> ApiResult<Value> {
    let all = latest(c)?;
    let prior = if v["action"] != "create" {
        Some(
            all.values()
                .find(|row| row["id"] == v["last_id"] && row["void"] == false)
                .ok_or_else(stale)?,
        )
    } else {
        None
    };
    let note = text(v, "note")?;
    if v["action"] == "void" {
        object(v, &["action", "last_id", "note", "request_id", "confirm"])?;
        let old = prior.ok_or_else(stale)?;
        return create(
            c,
            SPEND,
            json!({"expense_id":root(old),"void":true,"source_id":old["source_id"],"source_version_id":old["source_version_id"],"source_name":old["source_name"],
 "reference":old["reference"],"day":old["day"],"channel":old["channel"],"amount_cents":old["amount_cents"],"note":note,
 "supersedes":old["id"],"request_id":v["request_id"],"fingerprint":fp}),
        );
    }
    object(
        v,
        &[
            "action",
            "last_id",
            "source_version_id",
            "channel",
            "reference",
            "day",
            "amount_cents",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    if prior.is_none() && !v["last_id"].is_null() {
        return Err(stale());
    }
    let source = validate_source(c, v)?;
    let key = sources::root(&source);
    let id = prior.map(root);
    let reference = label(v, "reference")?;
    choice(
        v,
        "channel",
        &[
            "search", "social", "mail", "event", "agency", "print", "other",
        ],
    )?;
    if all.iter().any(|(&i, r)| {
        Some(i) != id
            && r["void"] == false
            && r["source_id"] == key
            && r["reference"]
                .as_str()
                .is_some_and(|s| normalize_ref(s) == normalize_ref(reference))
    }) {
        return Err(conflict(
            "That cost reference is already active for this source.",
        ));
    }
    let day = past_day(v, "day")?;
    create(
        c,
        SPEND,
        json!({"expense_id":id,"void":false,"source_id":key,"source_version_id":source["id"],"source_name":source["name"],
 "reference":reference,"day":day,"channel":v["channel"],"amount_cents":amount(v)?,"note":note,
 "supersedes":v["last_id"],"request_id":v["request_id"],"fingerprint":fp}),
    )
}
async fn record_change(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    choice(&v, "action", &["create", "correct", "void", "budget"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let plan = v["action"] == "budget";
    let (fp, existing) = signed_attempt(&tx, if plan { BUDGET } else { SPEND }, &v)?;
    if let Some(r) = existing {
        return Ok(Json(r));
    }
    let saved = if plan {
        budget(&tx, &v, &fp)?
    } else {
        spend(&tx, &v, &fp)?
    };
    tx.commit()?;
    Ok(Json(saved))
}
