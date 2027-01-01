//! Family visits, recurring series and grouped moves.
//! A preview exercises the same appointment inserts and changes as a booking
//! inside a transaction that is always rolled back, including audit events.
use super::*;
use chrono::{Duration, Months};
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, transition};

pub(super) const RECORDS: &[&str] = &["booking_groups"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/groups.js",
            asset("text/javascript", include_str!("../static/groups.js")),
        )
        .route(
            "/groups.css",
            asset("text/css", include_str!("../static/groups.css")),
        )
        .route("/api/groups/preview", post(preview))
        .route("/api/groups/book", post(book))
        .route("/api/groups/{id}/preview", post(preview_change))
        .route("/api/groups/{id}/change", post(change))
}

fn moment(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%dT%H:%M").to_string()
}
fn minutes(start: NaiveDateTime, n: i64) -> ApiResult<NaiveDateTime> {
    Duration::try_minutes(n)
        .and_then(|d| start.checked_add_signed(d))
        .ok_or_else(|| bad("Invalid date offset"))
}
fn available_patient(c: &Connection, id: i64) -> ApiResult<Value> {
    let p = record(c, "patients", id)?;
    if !matches!(p["status"].as_str(), None | Some("active" | "prospective")) {
        return Err(conflict("All patients must be active"));
    }
    Ok(p)
}
fn head(p: &Value) -> &Value {
    if p["guarantor_id"].is_null() {
        &p["id"]
    } else {
        &p["guarantor_id"]
    }
}
fn start_of(v: &Value) -> ApiResult<NaiveDateTime> {
    let start = timestamp(v, "start")?;
    let today = Local::now().date_naive();
    if moment(start) != text(v, "start")?
        || start.date() < today
        || (start.date() - today).num_days() > 366 * 5
    {
        return Err(bad(
            "Start with a local date and time within five years from today",
        ));
    }
    Ok(start)
}

fn visits(c: &Connection, v: &Value) -> ApiResult<Vec<(NaiveDateTime, Value, Value)>> {
    object(
        v,
        &[
            "mode",
            "patient_id",
            "start",
            "frequency",
            "every",
            "count",
            "members",
            "skipped",
        ],
    )?;
    let anchor = start_of(v)?;
    let pid = integer(v, "patient_id")?;
    let owner = available_patient(c, pid)?;
    let members = v["members"]
        .as_array()
        .ok_or_else(|| bad("Select group members"))?;
    let mut out = vec![];
    match text(v, "mode")? {
        "series" => {
            if members.first().is_some_and(|m| m.get("offset").is_some()) {
                return Err(bad("Only family bookings use offsets"));
            }
            let count = integer(v, "count")?;
            let every = integer(v, "every")?;
            if !(2..=52).contains(&count)
                || !(1..=52).contains(&every)
                || members.len() != 1
                || members[0]["patient_id"] != pid
            {
                return Err(bad(
                    "Choose 2–52 visits for one patient at an interval of 1–52",
                ));
            }
            for i in 0..count {
                let distance = (i * every) as u32;
                let start = match text(v, "frequency")? {
                    "days" => anchor.checked_add_signed(Duration::days(distance.into())),
                    "weeks" => anchor.checked_add_signed(Duration::weeks(distance.into())),
                    // Always use the original anchor, even after a short month.
                    "months" => anchor.checked_add_months(Months::new(distance)),
                    _ => return Err(bad("Choose days, weeks or months")),
                }
                .filter(|d| (d.date() - Local::now().date_naive()).num_days() <= 366 * 5)
                .ok_or_else(|| bad("The full series must fall within the next five years"))?;
                out.push((start, owner.clone(), members[0].clone()));
            }
        }
        "family" => {
            object(v, &["mode", "patient_id", "start", "members", "skipped"])?;
            if !(2..=20).contains(&members.len()) {
                return Err(bad("Choose between two and twenty family members"));
            }
            let mut seen = BTreeSet::new();
            for m in members {
                let id = integer(m, "patient_id")?;
                let p = available_patient(c, id)?;
                if !seen.insert(id) || head(&p) != head(&owner) {
                    return Err(conflict("Select distinct patients sharing a guarantor"));
                }
                let offset = integer(m, "offset")?;
                if !(0..1440).contains(&offset) {
                    return Err(bad("Invalid family visit offset"));
                }
                let start = minutes(anchor, offset)?;
                if start.date() != anchor.date() {
                    return Err(bad("Family visits must start on the same day"));
                }
                out.push((start, p, m.clone()));
            }
            if !seen.contains(&pid) {
                return Err(bad("Include the currently selected patient"));
            }
        }
        _ => return Err(bad("Choose a series or family booking")),
    }
    Ok(out)
}

fn slot(m: &Value, at: NaiveDateTime) -> ApiResult<Value> {
    object(
        m,
        &[
            "patient_id",
            "offset",
            "provider",
            "operatory",
            "duration",
            "reason",
            "visit_type_id",
            "type_revision",
        ],
    )?;
    let length = integer(m, "duration")?;
    if !(5..=720).contains(&length) || length % 5 != 0 {
        return Err(bad("Choose from 5 to 720 minutes in five-minute steps"));
    }
    let end = minutes(at, length)?;
    if text(m, "provider")?.len() > 500 || text(m, "operatory")?.len() > 500 {
        return Err(bad("Shorten the provider or room name"));
    }
    if m["visit_type_id"].is_null() && m.get("type_revision").is_some() {
        return Err(bad("Choose a visit type when providing a revision"));
    }
    if text(m, "reason")?.len() > 500 {
        return Err(bad("Shorten the visit reason"));
    }
    let mut visit = json!({"patient_id":m["patient_id"],"start":moment(at),"end":moment(end),"provider":text(m,"provider")?,"operatory":text(m,"operatory")?,"reason":text(m,"reason")?});
    if !m["visit_type_id"].is_null() {
        visit["visit_type_id"] = json!(integer(m, "visit_type_id")?);
        visit["expected_visit_type_revision"] = json!(integer(m, "type_revision")?);
    }
    defaults("appointments", &mut visit);
    Ok(visit)
}

fn schedule(c: &Connection, plan: &Value) -> ApiResult<(Value, Vec<i64>)> {
    let visits = visits(c, plan)?;
    let skipped = plan["skipped"]
        .as_array()
        .ok_or_else(|| bad("Check the excluded dates"))?;
    let mut skip = BTreeSet::new();
    for id in skipped {
        if !id
            .as_u64()
            .is_some_and(|i| i < visits.len() as u64 && skip.insert(i as usize))
        {
            return Err(bad("Choose distinct dates to omit"));
        }
    }
    if !skip.is_empty() && (plan["mode"] != "series" || skip.len() == visits.len()) {
        return Err(bad("Skip only individual dates in a series"));
    }
    let mut ids = vec![];
    let mut rows = vec![];
    let mut errors = 0;
    for (i, (time, p, member)) in visits.into_iter().enumerate() {
        let mut visit = slot(&member, time)?;
        let mut row = json!({"index":i,"patient_id":p["id"],"name":p["name"],"start":visit["start"],"end":visit["end"],"provider":visit["provider"],"operatory":visit["operatory"],"reason":visit["reason"],"skipped":skip.contains(&i)});
        if !skip.contains(&i) {
            procedure_timing::validate_save(c, &mut visit, None)?;
            match insert(c, "appointments", visit) {
                Ok(a) => {
                    ids.push(integer(&a, "id")?);
                    row["visit_type"] = a["visit_type"].clone();
                }
                Err(e) if e.0.is_client_error() => {
                    errors += 1;
                    row["issue"] = json!(e.1);
                }
                Err(e) => return Err(e),
            }
        }
        rows.push(row);
    }
    Ok((
        json!({"rows":rows,"issues":errors,"available":ids.len()}),
        ids,
    ))
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(plan): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (report, _) = schedule(&tx, &plan)?;
    tx.rollback()?;
    Ok(Json(report))
}
async fn book(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["plan", "expected", "request_id", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the group preview"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "booking_groups", &v)? {
        return Ok(Json(prior));
    }
    let p = &v["plan"];
    let (review, ids) = schedule(&tx, p)?;
    if review["issues"] != 0 || review != v["expected"] {
        return Err(conflict(
            "The group cannot be booked as reviewed. Refresh the preview and resolve conflicts.",
        ));
    }
    let out = create(
        &tx,
        "booking_groups",
        json!({"patient_id":p["patient_id"],"mode":p["mode"],"appointment_ids":ids,"request":v,"status":"booked","events":[]}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
fn change_plan(c: &Connection, id: i64, v: &Value) -> ApiResult<(Value, Value)> {
    object(
        v,
        &[
            "patient_id",
            "revision",
            "action",
            "minutes",
            "appointment_ids",
            "reason",
        ],
    )?;
    let group = workflow::on_patient(c, integer(v, "patient_id")?, "booking_groups", id)?;
    check_revision(&group, v)?;
    let action = text(v, "action")?;
    let delta = integer(v, "minutes")?;
    if !match action {
        "move" => delta != 0 && (-525600..=525600).contains(&delta) && delta % 5 == 0,
        "cancel" => delta == 0,
        _ => false,
    } {
        return Err(bad(
            "Move by a nonzero five-minute interval up to a year, or cancel without moving",
        ));
    }
    let ids = v["appointment_ids"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 52)
        .ok_or_else(|| bad("Select the visits to change"))?;
    let allowed = group["appointment_ids"]
        .as_array()
        .ok_or_else(|| bad("Group appointments unavailable"))?;
    let mut seen = BTreeSet::new();
    let mut visits = vec![];
    for key in ids {
        let aid = key
            .as_i64()
            .filter(|i| allowed.contains(key) && seen.insert(*i))
            .ok_or_else(|| bad("Only select distinct visits within this group"))?;
        let mut a = record(c, "appointments", aid)?;
        defaults("appointments", &mut a);
        if a["status"] != "scheduled" || a["arrived_at"].is_string() || a["seated_at"].is_string() {
            return Err(conflict(
                "Only scheduled visits without attendance can be moved or cancelled here",
            ));
        }
        visits.push(a);
    }
    // Move the furthest visit first so adjacent visits within the group can
    // slide together without a transient collision with their old slots.
    visits.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
    if delta > 0 {
        visits.reverse();
    }
    let mut review = vec![];
    for mut a in visits {
        let aid = integer(&a, "id")?;
        let pid = integer(&a, "patient_id")?;
        let old = auth::visible_snapshot(&a);
        let mut patch = json!({"expected_appointment":old});
        let patient = if action == "move" {
            let start = minutes(timestamp(&a, "start")?, delta)?;
            if start.date() < Local::now().date_naive() {
                return Err(bad("A group move cannot move visits into the past"));
            }
            patch["start"] = json!(moment(start));
            patch["end"] = json!(moment(minutes(timestamp(&a, "end")?, delta)?));
            available_patient(c, pid)?
        } else {
            patch["status"] = json!("cancelled");
            record(c, "patients", pid)?
        };
        a = apply_change(c, "appointments", aid, patch)
            .map_err(|e| ApiError(e.0, format!("Visit #{aid}: {}", e.1)))?;
        review.push(json!({"id":aid,"patient_id":pid,"name":patient["name"],"before":old,"start":a["start"],"end":a["end"],"status":a["status"]}));
    }
    if delta > 0 {
        review.reverse();
    }
    Ok((
        group,
        json!({"action":action,"minutes":delta,"rows":review,"reason":text(v,"reason")?}),
    ))
}
async fn preview_change(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(plan): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (_, report) = change_plan(&tx, id, &plan)?;
    tx.rollback()?;
    Ok(Json(report))
}
async fn change(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["plan", "expected", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the selected visits and reason"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (mut group, review) = change_plan(&tx, id, &v["plan"])?;
    if review != v["expected"] {
        return Err(conflict(
            "A selected visit changed. Review the current schedule and try again.",
        ));
    }
    let updates:Vec<Value>=review["rows"].as_array().ok_or_else(||bad("Missing change review"))?.iter().map(|r|json!({
        "appointment_id":r["id"],"old_start":r["before"]["start"],"new_start":r["start"],"status":r["status"]})).collect();
    transition(
        &tx,
        "booking_groups",
        &mut group,
        json!({"status":"updated","action":review["action"],"minutes":review["minutes"],"note":review["reason"],"changes":updates}),
    )?;
    tx.commit()?;
    Ok(Json(group))
}
