//! Shared schedule layouts and the preview for moving a calendar card.
use super::*;
use workflow::{check_revision, create, object, transition};

pub(super) const RECORDS: &[&str] = &["calendar_views"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/calendar-model.js",
            asset(
                "text/javascript",
                include_str!("../static/calendar-model.js"),
            ),
        )
        .route(
            "/calendar.js",
            asset("text/javascript", include_str!("../static/calendar.js")),
        )
        .route(
            "/calendar.css",
            asset("text/css", include_str!("../static/calendar.css")),
        )
        .route("/api/calendar/views", post(view))
        .route("/api/calendar/views/{id}/archive", post(archive))
        .route("/api/calendar/{id}/preview", post(preview))
        .route("/api/calendar/{id}/move", post(reschedule))
}
fn scope(c: &Connection, layout: &Value, key: &str, collection: &str) -> ApiResult<()> {
    let values = layout[key]
        .as_array()
        .filter(|v| v.len() <= 80)
        .ok_or_else(|| bad("Choose up to 80 resources per view"))?;
    let mut seen = std::collections::BTreeSet::new();
    for v in values {
        let name = v
            .as_str()
            .filter(|s| !s.is_empty() && s.trim() == *s && s.len() <= 500 && seen.insert(*s))
            .ok_or_else(|| bad("Use distinct room and provider names"))?;
        scheduling::catalog(c, collection, name)?;
    }
    Ok(())
}
async fn view(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["name", "layout", "request_id"])?;
    let name = text(&v, "name")?;
    if name.chars().count() > 75 {
        return Err(bad("Choose a view name up to 75 characters"));
    }
    let layout = &v["layout"];
    object(
        layout,
        &[
            "mode",
            "step",
            "height",
            "from",
            "through",
            "rooms",
            "providers",
            "color",
            "initials",
        ],
    )?;
    choice(layout, "mode", &["rooms", "providers", "week"])?;
    choice(layout, "color", &["status", "type", "provider"])?;
    let start = integer(layout, "from")?;
    let end = integer(layout, "through")?;
    if !(0..24).contains(&start)
        || !(1..=24).contains(&end)
        || end <= start
        || !matches!(integer(layout, "step")?, 5 | 10 | 15 | 30)
        || !matches!(integer(layout, "height")?, 60 | 90 | 120 | 180)
        || !layout["initials"].is_boolean()
    {
        return Err(bad(
            "Check the calendar hours, time increments, density and name display",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(existing) = cashier::previous(&tx, "calendar_views", &v)? {
        return Ok(Json(existing));
    }
    scope(&tx, layout, "rooms", "operatories")?;
    scope(&tx, layout, "providers", "providers")?;
    if list(&tx, "calendar_views")?.iter().any(|a| {
        a["status"] == "active"
            && a["name"]
                .as_str()
                .is_some_and(|n| n.to_lowercase() == name.to_lowercase())
    }) {
        return Err(conflict("This calendar view already exists"));
    }
    let item = create(
        &tx,
        "calendar_views",
        json!({"request":v,"name":name,"layout":layout,"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
async fn archive(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, "calendar_views", id)?;
    check_revision(&item, &v)?;
    if item["status"] != "active" || v["confirm"] != true {
        return Err(conflict("Confirm an active view before archiving"));
    }
    transition(
        &tx,
        "calendar_views",
        &mut item,
        json!({"status":"archived","note":"Removed from the shared calendar menu"}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
fn draft(c: &Connection, id: i64, v: &Value) -> ApiResult<(Value, Value)> {
    object(
        v,
        &[
            "expected_appointment",
            "start",
            "end",
            "provider",
            "operatory",
        ],
    )?;
    let mut a = record(c, "appointments", id)?;
    defaults("appointments", &mut a);
    if auth::visible_snapshot(&a) != v["expected_appointment"] {
        return Err(conflict(
            "This appointment changed. Refresh the calendar before moving it.",
        ));
    }
    if a["status"] != "scheduled"
        || a["arrived_at"].is_string()
        || a["seated_at"].is_string()
        || a["dismissed_at"].is_string()
    {
        return Err(conflict(
            "Only a scheduled visit without attendance can move on the calendar",
        ));
    }
    let from = timestamp(v, "start")?;
    let to = timestamp(v, "end")?;
    let old = timestamp(&a, "end")? - timestamp(&a, "start")?;
    if from.date() < Local::now().date_naive()
        || to <= from
        || to - from > chrono::Duration::days(1)
    {
        return Err(bad(
            "Choose a visit starting today or later and lasting up to 24 hours",
        ));
    }
    let resized = old != to - from;
    if resized
        && (a["time_locked"] == false
            || ["pattern", "pattern_secondary"]
                .iter()
                .any(|k| a[*k].as_str().is_some_and(|s| !s.is_empty())))
    {
        return Err(conflict(
            "Use Reschedule to revise the provider time pattern or calculated duration",
        ));
    }
    let mut patch = json!({"expected_appointment":v["expected_appointment"],"start":text(v,"start")?,"end":text(v,"end")?,"provider":text(v,"provider")?,"operatory":text(v,"operatory")?});
    let changed = ["start", "end", "provider", "operatory"]
        .iter()
        .any(|k| patch[*k] != a[*k]);
    if !changed {
        return Err(bad("Select a different time, provider or room"));
    }
    patch["confirmation"] = json!("unconfirmed");
    let item = apply_change(c, "appointments", id, patch)?;
    let pid = integer(&item, "patient_id")?;
    let p = record(c, "patients", pid)?;
    if matches!(
        p["status"].as_str(),
        Some("inactive" | "archived" | "deceased")
    ) {
        return Err(conflict("This patient is inactive"));
    }
    let row = |a: &Value| json!({"start":a["start"],"end":a["end"],"provider":a["provider"],"operatory":a["operatory"],"confirmation":a["confirmation"]});
    let review = json!({"patient":p["name"],"before":row(&a),"after":row(&item),"old_location":office::public_site(c,&a)?,"location":office::public_site(c,&item)?,"resized":resized,"coverage":benefits::visits::moving(c,&item)?});
    Ok((item, review))
}
async fn preview(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (_, review) = draft(&tx, id, &v)?;
    tx.rollback()?;
    Ok(Json(review))
}
async fn reschedule(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["plan", "expected", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Review this appointment move before saving"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (appointment, review) = draft(&tx, id, &v["plan"])?;
    if review != v["expected"] {
        return Err(conflict(
            "The schedule or patient changed. Preview the move again.",
        ));
    }
    tx.commit()?;
    Ok(Json(auth::visible_snapshot(&appointment)))
}
