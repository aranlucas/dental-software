//! Staff time, approved periods and coverage. These records never appear in
//! general practice state or in a patient-facing projection.
use super::*;
use axum::extract::Query;
use chrono::{DateTime, Duration, FixedOffset, TimeZone};
use workflow::{check_revision, object, optional};
mod cards;
mod clock;
mod periods;
mod roster;
mod rules;
mod sites;

pub(super) const PRIVATE: &[&str] = &[
    rules::RULES,
    periods::SERIES,
    periods::REMOVAL,
    "time_entries",
    "time_punches",
    "time_changes",
    "time_periods",
    "staff_shifts",
    "shift_series",
    "staff_leave",
];
type Stamp = DateTime<FixedOffset>;
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(periods::routes())
        .merge(rules::routes())
        .route(
            "/workforce.js",
            asset("text/javascript", include_str!("../static/workforce.js")),
        )
        .route(
            "/workforce.css",
            asset("text/css", include_str!("../static/workforce.css")),
        )
        .route("/api/workforce/view", get(view))
        .route("/api/workforce/offices", post(sites::report))
        .route(
            "/work-offices.js",
            asset("text/javascript", include_str!("../static/work-offices.js")),
        )
        .route("/api/workforce/clock", post(clock::punch))
        .route("/api/workforce/corrections", post(clock::propose))
        .route(
            "/api/workforce/corrections/{id}/review",
            post(clock::review),
        )
        .route("/api/workforce/shifts", post(roster::schedule))
        .route("/api/workforce/shifts/{id}/cancel", post(roster::cancel))
        .route("/api/workforce/leave", post(roster::leave))
        .route("/api/workforce/leave/{id}/review", post(roster::decide))
        .route("/api/workforce/withdraw", post(roster::withdraw))
        .route("/api/workforce/submit", post(cards::submit))
        .route("/api/workforce/periods/{id}/review", post(cards::review))
}
fn forbidden() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Staff permission required for this time record".into(),
    )
}
fn actor() -> ApiResult<auth::Actor> {
    auth::current_actor().ok_or_else(forbidden)
}
fn owner(id: i64) -> ApiResult<auth::Actor> {
    let a = actor()?;
    if a.id != id && a.role != "admin" {
        return Err(forbidden());
    }
    Ok(a)
}
fn staff_name(c: &Connection, id: i64, require_active: bool) -> ApiResult<String> {
    c.query_row(
        "SELECT display_name FROM staff WHERE id=? AND (?=0 OR active=1)",
        params![id, require_active],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| bad("Select an available team member"))
}
fn moment(v: &Value, key: &str) -> ApiResult<Stamp> {
    DateTime::parse_from_rfc3339(text(v, key)?).map_err(|_| bad("Invalid stored work time"))
}
fn local_input(v: &Value, k: &str) -> ApiResult<Stamp> {
    Local
        .from_local_datetime(&timestamp(v, k)?)
        .single()
        .map(|d| d.fixed_offset())
        .ok_or_else(|| bad("Choose an unambiguous local time outside a clock change"))
}
fn period(from: &str, to: &str) -> ApiResult<(NaiveDate, NaiveDate)> {
    let start = canonical_day(from)?;
    let end = canonical_day(to)?;
    if end < start || (end - start).num_days() > 92 {
        return Err(bad("Choose an ordered date range of up to 93 days"));
    }
    Ok((start, end))
}
fn hits(row: &Value, start: NaiveDate, end: NaiveDate) -> ApiResult<bool> {
    Ok(date(row, "from")? <= end && date(row, "to")? >= start)
}
fn staff_rows(c: &Connection, kind: &str, id: i64) -> ApiResult<Vec<Value>> {
    Ok(list(c, kind)?
        .into_iter()
        .filter(|r| r["staff_id"] == id)
        .collect())
}
fn append_event(
    c: &Connection,
    kind: &str,
    r: &mut Value,
    status: &str,
    note: &str,
) -> ApiResult<()> {
    workflow::transition(c, kind, r, json!({"status":status,"note":note}))
}
fn in_range(r: &Value, start: NaiveDate, end: NaiveDate) -> ApiResult<bool> {
    Ok((start..=end).contains(&date(r, "day")?))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    from: String,
    to: String,
    staff_id: Option<i64>,
}

async fn view(State(db): State<Db>, Query(filter): Query<Filter>) -> ApiResult<Json<Value>> {
    let (from, to) = period(&filter.from, &filter.to)?;
    let a = actor()?;
    let id = filter.staff_id.unwrap_or(a.id);
    owner(id)?;
    let admin = a.role == "admin";
    let c = lock(&db)?;
    let name = staff_name(&c, id, false)?;
    let mut team = team::directory(&c)?;
    if admin {
        let mut q = c.prepare(
            "SELECT id,display_name,role FROM staff WHERE active=0 ORDER BY display_name,id",
        )?;
        for old in q.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"role":r.get::<_,String>(2)?,"inactive":true})))?{
            team.push(old?);
        }
    }
    let mut selected = vec![];
    let mut current = None;
    let mut attendance = vec![];
    let mut actual = std::collections::BTreeMap::<i64, i64>::new();
    let mut scheduled = std::collections::BTreeMap::<i64, i64>::new();
    let mut shifts = vec![];
    for e in list(&c, "time_entries")? {
        let staff = integer(&e, "staff_id")?;
        if clock::running(&e) {
            attendance.push(json!({"id":staff,"status":e["status"],"workplace":e["workplace"]}));
            if staff == a.id {
                current = Some(e.clone())
            }
        }
        if in_range(&e, from, to)? {
            if e["status"] == "closed" {
                *actual.entry(staff).or_default() += integer(&e, "paid_seconds")?;
            }
            if staff == id {
                selected.push(e)
            }
        }
    }
    for mut s in list(&c, "staff_shifts")? {
        if !in_range(&s, from, to)? {
            continue;
        }
        if s["status"] == "scheduled" {
            *scheduled.entry(integer(&s, "staff_id")?).or_default() +=
                integer(&s, "duration_seconds")?;
        } else if !admin {
            continue;
        }
        if !admin {
            s.as_object_mut().unwrap().retain(|k, _| {
                matches!(
                    k.as_str(),
                    "staff_id"
                        | "name"
                        | "start"
                        | "end"
                        | "day"
                        | "location"
                        | "workplace"
                        | "job"
                        | "duration_seconds"
                        | "status"
                )
            });
        }
        shifts.push(s);
    }
    shifts.sort_by_key(|s| s["start"].as_str().unwrap_or_default().to_owned());
    let mut leave = vec![];
    for l in list(&c, "staff_leave")? {
        if (admin || l["staff_id"] == a.id) && (l["status"] == "requested" || hits(&l, from, to)?) {
            leave.push(l)
        }
    }
    let mut changes = vec![];
    for v in list(&c, "time_changes")? {
        if (admin || v["staff_id"] == a.id)
            && (v["status"] == "requested" || in_range(&v, from, to)?)
        {
            changes.push(v)
        }
    }
    let mut periods = vec![];
    for r in list(&c, "time_periods")? {
        if (admin || r["staff_id"] == a.id) && (r["status"] == "submitted" || hits(&r, from, to)?) {
            periods.push(r)
        }
    }
    let totals=team.iter().filter(|e|admin||e["id"]==id).map(|s|{
        let staff=s["id"].as_i64().unwrap_or_default();
        json!({"id":staff,"name":s["name"],"paid_seconds":actual.get(&staff).copied().unwrap_or(0),
               "scheduled_seconds":scheduled.get(&staff).copied().unwrap_or(0)})
    }).collect::<Vec<_>>();
    let summary = cards::snapshot(&c, id, from, to)?;
    let calendar = periods::calendar(&c)?;
    Ok(Json(
        json!({"staff_id":id,"name":name,"from":from,"to":to,"current":current,
        "entries":selected,"people":team,"shifts":shifts,"leave":leave,"changes":changes,"periods":periods,
        "summary":summary,"pay_calendar":calendar,"attendance":attendance,"totals":totals,"now":Local::now().to_rfc3339()}),
    ))
}
