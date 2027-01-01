//! Credit a still-active service link to the last recorded outreach attempt
//! that included it. Attribution happens before filtering the report.
use super::*;
use axum::extract::Query;
use chrono::{DateTime, FixedOffset};
use serde::Deserialize;
type Instant = DateTime<FixedOffset>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Range {
    from: String,
    through: String,
    window: i64,
}
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/treatment-results.js",
            asset(
                "text/javascript",
                include_str!("../../static/treatment-results.js"),
            ),
        )
        .route(
            "/treatment-results-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/treatment-results-model.js"),
            ),
        )
        .route("/api/reports/treatment-results", get(show))
}
fn instant(v: &Value, field: &str) -> ApiResult<Instant> {
    DateTime::parse_from_rfc3339(text(v, field)?)
        .map_err(|_| bad("Review an incomplete time entry before running this report."))
}
fn logged(
    c: &Connection,
    appointments: &BTreeSet<i64>,
) -> ApiResult<BTreeMap<(i64, i64), Instant>> {
    let mut map = BTreeMap::new();
    let mut query=c.prepare("SELECT appointment_id,data FROM appointment_changes WHERE json_type(data,'$.services_added')='array' ORDER BY id")?;
    let records = query.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in records {
        let (id, data) = row?;
        if !appointments.contains(&id) {
            continue;
        }
        let event: Value =
            serde_json::from_str(&data).map_err(|_| bad("Invalid appointment history"))?;
        let when = instant(&event, "recorded_at")?;
        for key in event["services_added"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
        {
            map.insert((id, key), when);
        }
    }
    Ok(map)
}
#[derive(Clone)]
struct Touch {
    index: usize,
    when: Instant,
}
struct Booked {
    visit: i64,
    linked: Instant,
    day: NaiveDate,
}
fn report(c: &Connection, from: NaiveDate, through: NaiveDate, window: i64) -> ApiResult<Value> {
    if from > through || (through - from).num_days() > 365 || through > Local::now().date_naive() {
        return Err(bad(
            "Use an ordered range up to 366 days ending today or earlier.",
        ));
    }
    if !(1..=90).contains(&window) {
        return Err(bad("Choose a booking window from 1 to 90 days."));
    }
    let mut attempts = Vec::new();
    let mut by_line = BTreeMap::<(i64, i64), Vec<Touch>>::new();
    let mut patients = BTreeMap::new();
    let mut deferrals = vec![];
    for event in list(c, outreach::ACTION)? {
        let day = date(&event, "day")?;
        if day < from {
            continue;
        }
        let pid = integer(&event, "patient_id")?;
        let actor = &event["recorded_by"];
        let mut info = json!({"event_id":event["id"],"date":day,"patient_id":pid,"staff_id":actor["id"],"staff":actor["name"],"outcome":event["action"]});
        if event["action"] == "snooze" && day <= through {
            deferrals.push(info);
            continue;
        }
        if !event["communication_id"].is_i64() {
            continue;
        }
        let when = instant(&event, "created_at")?;
        let index = attempts.len();
        for key in event["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
        {
            by_line
                .entry((pid, key))
                .or_default()
                .push(Touch { index, when });
        }
        if let std::collections::btree_map::Entry::Vacant(entry) = patients.entry(pid) {
            entry.insert(record(c, "patients", pid)?["name"].clone());
        }
        info["name"] = patients[&pid].clone();
        info["channel"] = event["channel"].clone();
        info["reached"] = json!(matches!(
            event["action"].as_str(),
            Some("callback" | "considering" | "connected" | "declined")
        ));
        info["bookings"] = json!([]);
        attempts.push(info);
    }
    if !by_line.is_empty() {
        let visits = list(c, "appointments")?
            .into_iter()
            .filter(|a| {
                active(a)
                    && a["patient_id"]
                        .as_i64()
                        .is_some_and(|i| patients.contains_key(&i))
            })
            .collect::<Vec<_>>();
        let changes = logged(c, &visits.iter().filter_map(|v| v["id"].as_i64()).collect())?;
        let mut first = BTreeMap::<(i64, i64), Booked>::new();
        for visit in visits {
            let id = integer(&visit, "id")?;
            let pid = integer(&visit, "patient_id")?;
            for line in visit["procedure_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
            {
                if !by_line.contains_key(&(pid, line)) {
                    continue;
                }
                let linked = if let Some(t) = changes.get(&(id, line)) {
                    *t
                } else {
                    instant(&visit, "created_at")?
                };
                if first
                    .get(&(pid, line))
                    .is_none_or(|other| other.linked > linked)
                {
                    first.insert(
                        (pid, line),
                        Booked {
                            visit: id,
                            linked,
                            day: timestamp(&visit, "start")?.date(),
                        },
                    );
                }
            }
        }
        for ((pid, line), booking) in first {
            let Some(touch) = by_line[&(pid, line)]
                .iter()
                .filter(|t| t.when <= booking.linked)
                .max_by_key(|t| (t.when, t.index))
            else {
                continue;
            };
            let linked = booking.linked.with_timezone(&Local).date_naive();
            let delay = (linked - touch.when.with_timezone(&Local).date_naive()).num_days();
            if !(0..=window).contains(&delay) {
                continue;
            }
            let service = record(c, "procedures", line)?;
            if service["patient_id"] != pid
                || !matches!(
                    service["status"].as_str(),
                    Some("planned" | "accepted" | "completed")
                )
            {
                continue;
            }
            let done = service["status"] == "completed";
            if done && instant(&service, "completed_at")? < booking.linked {
                continue;
            }
            let hit = json!({"procedure_id":line,"appointment_id":booking.visit,"booked":linked,"visit":booking.day,
          "days":delay,"completed":done,"fee_cents":service["fee_cents"]});
            attempts[touch.index]["bookings"]
                .as_array_mut()
                .unwrap()
                .push(hit);
        }
    }
    let last_day = through.to_string();
    attempts.retain(|a| a["date"].as_str().is_some_and(|d| d <= last_day.as_str()));
    let data = json!({"from":from,"through":through,"window":window,"today":Local::now().date_naive(),"attempts":attempts,"deferrals":deferrals});
    Ok(data)
}
async fn show(State(db): State<Db>, Query(q): Query<Range>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let data = report(
        &c,
        canonical_day(&q.from)?,
        canonical_day(&q.through)?,
        q.window,
    )?;
    audit(&c, "review_treatment_results", outreach::ACTION, 0)?;
    Ok(Json(data))
}
