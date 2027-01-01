//! Staff-defined analysis reports. Only layout and criteria are saved.
//! Each run uses the current user's existing role-filtered state projection.
use super::*;
use workflow::{check_revision, create, object, transition};
const VIEW: &str = "analysis_views";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/pivot.js",
            asset("text/javascript", include_str!("../static/pivot.js")),
        )
        .route(
            "/pivot-model.js",
            asset("text/javascript", include_str!("../static/pivot-model.js")),
        )
        .route(
            "/pivot.css",
            asset("text/css", include_str!("../static/pivot.css")),
        )
        .route("/api/analysis/save", post(save_view))
        .route("/api/analysis/archive", post(archive))
}
fn catalog(role: &str) -> Value {
    let mut data = json!({});
    for (kind, label, dim, metric) in [
        (
            "appointments",
            "Appointments",
            json!({"provider":"Provider","site":"Location","room":"Operatory","status":"Visit status","confirmation":"Confirmation","hour":"Start hour","visit_type":"Visit type"}),
            json!({"minutes":"Booked minutes","first":"First visits","completed":"Completed visits","broken":"Broken visits","cancelled":"Cancellations","scheduled":"Open visits","unconfirmed":"Unconfirmed","attendance_rate":"Kept visit %"}),
        ),
        (
            "ledger",
            "Production & income",
            json!({"provider":"Provider","site":"Location","kind":"Entry type","method":"Payment method","payer":"Payment source"}),
            json!({"production":"Net production","charges":"Charges","adjustments":"Adjustments","collections":"Net collections","payerPaid":"Insurance payments","patientPaid":"Patient payments","refunds":"Refunds"}),
        ),
        (
            "claims",
            "Insurance claims",
            json!({"carrier":"Carrier","plan":"Plan","status":"Claim status","priority":"Coverage order"}),
            json!({"lines":"Service lines","total_cents":"Claim fees","paid_cents":"Net claim receipts","submitted":"Awaiting response","received":"Received claims"}),
        ),
        (
            "procedures",
            "Treatment",
            json!({"provider":"Provider","code":"Procedure code","status":"Treatment status","tooth":"Tooth"}),
            json!({"fee_cents":"Listed fees","completed_fees":"Completed fees","accepted_fees":"Accepted fees","planned_fees":"Planned fees","completed":"Completed services","accepted":"Accepted services"}),
        ),
        (
            "recalls",
            "Recalls",
            json!({"kind":"Recall type","status":"Cycle status","interval":"Interval"}),
            json!({"scheduled":"Booked cycles","completed":"Completed cycles","due":"Open cycles","overdue":"Overdue cycles","disabled":"Disabled cycles"}),
        ),
        (
            "communications",
            "Contacts",
            json!({"channel":"Channel","direction":"Direction","staff":"Recorded by","outcome":"Outcome","delivery":"Delivery"}),
            json!({"outbound":"Outbound","inbound":"Inbound","followups":"Linked tasks"}),
        ),
    ] {
        if auth::can_read_kind(role, kind) {
            let mut dims = json!({"month":"Month","quarter":"Quarter","week":"Week starting Monday","day":"Day","weekday":"Day of week","year":"Year","patient":"Patient"});
            dims.as_object_mut()
                .unwrap()
                .extend(dim.as_object().unwrap().clone());
            let mut measures = json!({"count":"Records","people":"Distinct patients"});
            measures
                .as_object_mut()
                .unwrap()
                .extend(metric.as_object().unwrap().clone());
            data[kind] = json!({"label":label,"dims":dims,"measures":measures});
        }
    }
    data
}
pub(super) fn project(c: &Connection, actor: &auth::Actor, state: &mut Value) -> ApiResult<()> {
    let options = catalog(&actor.role);
    let mut views = vec![];
    for v in list(c, VIEW)? {
        if v["status"] == "active"
            && (v["recorded_by"]["id"] == actor.id || v["shared"] == true)
            && v["layout"]["source"]
                .as_str()
                .is_some_and(|k| options.get(k).is_some())
        {
            views.push(v);
        }
    }
    state["analysis_sources"] = options;
    state[VIEW] = json!(views);
    Ok(())
}
fn validate(role: &str, layout: &Value) -> ApiResult<()> {
    object(
        layout,
        &[
            "source", "period", "from", "to", "rows", "column", "metrics", "filters", "order",
            "display",
        ],
    )?;
    let source = text(layout, "source")?;
    let opts = catalog(role);
    let set = opts.get(source).ok_or_else(|| {
        ApiError(
            StatusCode::FORBIDDEN,
            "This report source is unavailable to your role".into(),
        )
    })?;
    choice(
        layout,
        "period",
        &[
            "today", "week", "month", "previous", "quarter", "year", "next", "custom",
        ],
    )?;
    if layout["period"] == "custom" {
        let start = canonical_day(text(layout, "from")?)?;
        let end = canonical_day(text(layout, "to")?)?;
        if !(0..=365).contains(&(end - start).num_days())
            || !(1900..=9998).contains(&chrono::Datelike::year(&start))
            || chrono::Datelike::year(&end) > 9998
        {
            return Err(bad("Choose a range of 1–366 days"));
        }
    } else if layout.get("from").is_some() || layout.get("to").is_some() {
        return Err(bad("Relative periods cannot include fixed dates"));
    }
    choice(layout, "order", &["label", "ascending", "descending"])?;
    choice(layout, "display", &["table", "bars", "both"])?;
    let check = |field: &str, allowed: &Value, max: usize| -> ApiResult<()> {
        let values = layout[field]
            .as_array()
            .filter(|v| (1..=max).contains(&v.len()))
            .ok_or_else(|| bad("Choose at least one row and value"))?;
        for (index, item) in values.iter().enumerate() {
            if !item.as_str().is_some_and(|k| allowed.get(k).is_some())
                || values[..index].contains(item)
            {
                return Err(bad("Choose unique fields from this source"));
            }
        }
        Ok(())
    };
    check("rows", &set["dims"], 2)?;
    check("metrics", &set["measures"], 4)?;
    if !layout["column"].is_null()
        && (!layout["column"]
            .as_str()
            .is_some_and(|k| set["dims"].get(k).is_some())
            || layout["rows"]
                .as_array()
                .unwrap()
                .contains(&layout["column"]))
    {
        return Err(bad("Choose a distinct column field"));
    }
    for f in layout["filters"]
        .as_array()
        .filter(|v| v.len() <= 5)
        .ok_or_else(|| bad("Use up to five filters"))?
    {
        object(f, &["field", "op", "value"])?;
        if set["dims"].get(text(f, "field")?).is_none() {
            return Err(bad("Unknown filter field"));
        }
        choice(f, "op", &["is", "is_not", "contains", "excludes"])?;
        let value = text(f, "value")?;
        if value.len() > 500 || value.chars().any(char::is_control) {
            return Err(bad("Use a short, single-line filter"));
        }
    }
    Ok(())
}
fn actor() -> ApiResult<auth::Actor> {
    auth::current_actor().ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Please sign in".into()))
}
async fn save_view(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(&v, &["name", "layout", "shared"])?;
    let a = actor()?;
    validate(&a.role, &v["layout"])?;
    let shared = v["shared"]
        .as_bool()
        .ok_or_else(|| bad("Choose a report audience"))?;
    if shared && a.role != "admin" {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only an administrator can share a report".into(),
        ));
    }
    let name = text(&v, "name")?;
    if name.len() > 120 || name.chars().any(char::is_control) {
        return Err(bad("Use a name up to 120 characters"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut count = 0;
    for other in list(&tx, VIEW)?.into_iter().filter(|r| {
        r["status"] == "active"
            && r["shared"] == shared
            && (shared || r["recorded_by"]["id"] == a.id)
    }) {
        count += 1;
        if text(&other, "name")?.eq_ignore_ascii_case(name) {
            return Err(conflict("A report already has that name"));
        }
    }
    if count >= 100 {
        return Err(conflict("Remove an unused report before saving more"));
    }
    v["status"] = json!("active");
    v["events"] = json!([]);
    let saved = create(&tx, VIEW, v)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(saved)))
}
async fn archive(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["id", "revision"])?;
    let a = actor()?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, VIEW, integer(&v, "id")?)?;
    if item["shared"] == true && a.role != "admin"
        || item["shared"] != true && item["recorded_by"]["id"] != a.id
    {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "You cannot remove this report".into(),
        ));
    }
    check_revision(&item, &v)?;
    if item["status"] != "active" {
        return Err(conflict("This report was already removed"));
    }
    transition(&tx, VIEW, &mut item, json!({"status":"archived"}))?;
    tx.commit()?;
    Ok(Json(item))
}
