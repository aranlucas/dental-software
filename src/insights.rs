//! Shared, dated performance goals and each user's report shortcuts.
//! Metrics are calculated from the same role-limited snapshots as the detail
//! reports. Chair capacity uses the scheduler's expansion of recurring windows.
use super::*;
use chrono::Datelike;
use workflow::{create, object, optional};
mod capacity;
mod provider_load;
mod regions;
pub(super) const RECORDS: &[&str] = &["performance_goals", regions::REGION];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(regions::routes())
        .merge(provider_load::routes())
        .route(
            "/insights.js",
            asset("text/javascript", include_str!("../static/insights.js")),
        )
        .route(
            "/metrics.js",
            asset("text/javascript", include_str!("../static/metrics.js")),
        )
        .route(
            "/insights.css",
            asset("text/css", include_str!("../static/insights.css")),
        )
        .route("/api/insights/goals", post(goal))
        .route("/api/insights/views", post(save_view))
        .route("/api/insights/archive", post(archive))
        .route("/api/insights/capacity", get(capacity::run))
}
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn personal(c: &Connection, owner: i64) -> ApiResult<Vec<Value>> {
    Ok(list(c, "report_views")?
        .into_iter()
        .filter(|p| p["recorded_by"]["id"] == owner && p["status"] == "active")
        .collect())
}
fn owner() -> ApiResult<i64> {
    Ok(auth::current_actor()
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Sign in to save a report".into()))?
        .id)
}
fn filters(c: &Connection, v: &Value) -> ApiResult<Value> {
    if !v["site_id"].is_null() {
        let id = integer(v, "site_id")?;
        if id != 0 {
            record(c, "office_sites", id)?;
        }
    }
    let provider = optional(v, "provider")?;
    if provider.len() > 600 || provider.chars().any(char::is_control) {
        return Err(bad("Select a provider name from the report"));
    }
    if !provider.is_empty()
        && !["appointments", "providers", "ledger"]
            .iter()
            .map(|kind| list(c, kind))
            .collect::<ApiResult<Vec<_>>>()?
            .iter()
            .flatten()
            .any(|a| {
                a["provider"] == provider
                    || a["name"] == provider
                    || a["secondary_provider"] == provider
            })
    {
        return Err(bad("Choose a provider that appears in the practice"));
    }
    Ok(json!({"site_id":v["site_id"],"provider":provider}))
}
async fn goal(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "site_id",
            "provider",
            "month",
            "production_cents",
            "collections_cents",
            "completed",
            "last_id",
            "note",
        ],
    )?;
    let month = canonical_day(text(&v, "month")?)?;
    if month.day() != 1 || !(1900..=9998).contains(&month.year()) {
        return Err(bad("Use the first day of a calendar month"));
    }
    for (k, max) in [
        ("production_cents", 10_000_000_000i64),
        ("collections_cents", 10_000_000_000),
        ("completed", 1_000_000),
    ] {
        if !(0..=max).contains(&integer(&v, k)?) {
            return Err(bad(
                "Use nonnegative, whole goal amounts within the displayed range",
            ));
        }
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let scope = filters(&tx, &v)?;
    let goals = list(&tx, "performance_goals")?;
    let last = goals
        .iter()
        .rfind(|g| g["month"] == v["month"] && g["scope"] == scope);
    if last.map(|g| &g["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "Someone changed this goal. Reload to review its latest values.",
        ));
    }
    let note = if last.is_some() {
        text(&v, "note")?
    } else {
        optional(&v, "note")?
    };
    let g = create(
        &tx,
        "performance_goals",
        json!({"month":month,"scope":scope,"production_cents":v["production_cents"],
        "collections_cents":v["collections_cents"],"completed":v["completed"],"previous_id":v["last_id"],"note":note}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(g)))
}
async fn save_view(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "site_id", "provider", "name", "range", "from", "to", "grouping", "metric", "compare",
        ],
    )?;
    let id = owner()?;
    let name = text(&v, "name")?;
    if name.len() > 100 || name.chars().any(char::is_control) {
        return Err(bad("Choose a short name for this report"));
    }
    choice(
        &v,
        "range",
        &[
            "today", "week", "month", "quarter", "year", "next", "previous", "custom",
        ],
    )?;
    let (from, to) = capacity::range(text(&v, "from")?, text(&v, "to")?)?;
    choice(
        &v,
        "metric",
        &[
            "production",
            "collections",
            "completed",
            "first",
            "scheduled",
            "forecast",
            "broken",
            "cancelled",
        ],
    )?;
    choice(&v, "grouping", &["auto", "day", "week", "month"])?;
    choice(&v, "compare", &["prior", "year", "off"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let scope = filters(&tx, &v)?;
    let current = personal(&tx, id)?;
    if current.len() >= 50
        || current.iter().any(|r| {
            r["name"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
    {
        return Err(conflict(
            "Choose a unique report name or remove an old shortcut. Each user can have 50 shortcuts.",
        ));
    }
    let out = create(
        &tx,
        "report_views",
        json!({"scope":scope,"name":name,"range":v["range"],"from":from,"to":to,"grouping":v["grouping"],
        "metric":v["metric"],"compare":v["compare"],"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
async fn archive(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut view = record(&tx, "report_views", integer(&v, "id")?)?;
    if view["recorded_by"]["id"] != owner()? {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the owner can remove a report shortcut".into(),
        ));
    }
    if view["status"] != "active" {
        return Err(conflict("This shortcut has already been removed"));
    }
    workflow::transition(&tx, "report_views", &mut view, json!({"status":"archived"}))?;
    tx.commit()?;
    Ok(Json(view))
}
