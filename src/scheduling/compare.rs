//! Compare actual staffed openings across offices. This uses the same
//! time, block, role and hold checks as the one-chair availability finder.
//! A search never reserves a time. The appointment form still books it.
use super::*;
use chrono::Datelike;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{object, optional};

pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/compare-openings.js",
            asset(
                "text/javascript",
                include_str!("../../static/compare-openings.js"),
            ),
        )
        .route(
            "/compare-openings.css",
            asset(
                "text/css",
                include_str!("../../static/compare-openings.css"),
            ),
        )
        .route("/api/scheduling/compare", post(search))
}
fn office_key(
    pid: i64,
    room: &str,
    day: NaiveDate,
    placement: Option<&Value>,
    office: Option<&Value>,
) -> String {
    sha256_hex(
        &json!([
            pid,
            room,
            day,
            placement.map(|x| &x["id"]),
            office.map(|x| (&x["id"], &x["revision"]))
        ])
        .to_string(),
    )
}
/// An appointment opened from a result can keep the same room and date
/// while staff edit the visit length, procedures or provider. Never silently
/// switch the patient, date or office since staff reviewed the opening.
pub(crate) fn recheck(c: &Connection, v: &mut Value) -> ApiResult<()> {
    let Some(expected) = v
        .as_object_mut()
        .and_then(|m| m.remove("expected_search_office"))
    else {
        return Ok(());
    };
    let pid = integer(v, "patient_id")?;
    let start = timestamp(v, "start")?;
    let room = text(v, "operatory")?;
    let links = list(c, "room_placements")?;
    let at = office::placement(&links, room, start.date())?;
    let site = office::visit_site(c, v)?;
    let current = office_key(pid, room, start.date(), at, site.as_ref());
    if expected != current || start <= Local::now().naive_local() {
        return Err(conflict(
            "The patient, room, date or office changed, or this time passed. Compare openings again.",
        ));
    }
    let dated = list(c, "schedules")?;
    let rules = list(c, "recurring_schedules")?;
    let windows = relevant_windows(v, &dated, &rules, start.date(), timestamp(v, "end")?.date())?;
    available(
        v,
        &windows,
        true,
        secondary_configured(v, &dated, &rules),
        &links,
    )
}
fn clock(v: &Value, k: &str, default: i64) -> ApiResult<i64> {
    let s = optional(v, k)?;
    if s.is_empty() {
        return Ok(default);
    }
    let t = NaiveTime::parse_from_str(s, "%H:%M")
        .map_err(|_| bad("Choose an opening time in HH:MM format."))?;
    if t.format("%H:%M").to_string() != s {
        return Err(bad("Use a two-digit hour and minute."));
    }
    Ok((t - NaiveTime::MIN).num_minutes())
}
fn choices(v: &Value, key: &str, low: i64, high: i64) -> ApiResult<BTreeSet<i64>> {
    let options = v[key]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("Check office or weekday selections."))?;
    options
        .iter()
        .map(|x| {
            x.as_i64()
                .filter(|n| (low..=high).contains(n))
                .ok_or_else(|| bad("Check the selected office or weekday."))
        })
        .collect()
}
struct Range {
    from: NaiveDate,
    to: NaiveDate,
    after: i64,
    by: i64,
    length: i64,
    step: i64,
    offset: usize,
    days: BTreeSet<i64>,
    sites: BTreeSet<i64>,
}
impl Range {
    fn read(v: &Value) -> ApiResult<Self> {
        let from = canonical_day(text(v, "date_from")?)?;
        let to = canonical_day(text(v, "date_to")?)?;
        if from < Local::now().date_naive()
            || !(0..=13).contains(&(to - from).num_days())
            || to.succ_opt().is_none()
        {
            return Err(bad(
                "Choose up to 14 calendar days starting today or later.",
            ));
        }
        let after = clock(v, "start_after", 0)?;
        let by = clock(v, "finish_by", 1440)?;
        let length = integer(v, "duration_minutes")?;
        let step = integer(v, "step_minutes")?;
        if !(5..=720).contains(&length)
            || length % 5 != 0
            || by - after < length
            || !matches!(step, 5 | 10 | 15 | 20 | 30 | 60)
        {
            return Err(bad(
                "Choose a 5–720 minute visit in 5-minute steps that fits your daily hours.",
            ));
        }
        let offset = integer(v, "offset")?;
        if !(0..=100_000).contains(&offset) {
            return Err(bad("Choose a valid page."));
        }
        Ok(Self {
            from,
            to,
            after,
            by,
            length,
            step,
            offset: offset as usize,
            days: choices(v, "days", 1, 7)?,
            sites: choices(v, "site_ids", 0, i64::MAX)?,
        })
    }
}
fn enabled(catalog: &[Value], name: &str) -> bool {
    catalog.is_empty()
        || catalog
            .iter()
            .any(|a| a["active"] == true && a["name"] == name)
}
#[derive(Default)]
struct Results {
    // One template per staffed room and provider. Retain only the
    // timestamp and index for each alternative start until pagination.
    templates: Vec<Value>,
    list: Vec<(NaiveDateTime, i64, usize)>,
    by_office: BTreeMap<i64, Value>,
    considered: usize,
}
fn compare(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "patient_id",
            "date_from",
            "date_to",
            "days",
            "start_after",
            "finish_by",
            "site_ids",
            "provider",
            "operatory",
            "secondary_provider",
            "step_minutes",
            "duration_minutes",
            "offset",
        ],
    )?;
    let q = Range::read(v)?;
    let pid = integer(v, "patient_id")?;
    let patient = record(c, "patients", pid)?;
    if !matches!(
        patient["status"].as_str(),
        None | Some("active" | "prospective")
    ) {
        return Err(conflict("Choose a current patient to compare openings."));
    }
    let doctor = optional(v, "provider")?;
    let second = optional(v, "secondary_provider")?;
    let room = optional(v, "operatory")?;
    if !second.is_empty() && second == doctor {
        return Err(bad("Choose two different providers."));
    }
    let providers = list(c, "providers")?;
    let rooms = list(c, "operatories")?;
    for (name, items) in [(room, &rooms), (doctor, &providers), (second, &providers)] {
        if !name.is_empty() && !enabled(items, name) {
            return Err(conflict("Refresh your provider and room choices."));
        }
    }
    let sites = list(c, "office_sites")?
        .into_iter()
        .filter(|s| s["active"] == true)
        .map(|s| Ok((integer(&s, "id")?, s)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    if q.sites.iter().any(|id| *id != 0 && !sites.contains_key(id)) {
        return Err(conflict(
            "Check the selected offices. One is no longer active.",
        ));
    }
    let links = list(c, "room_placements")?;
    let dated = list(c, "schedules")?;
    let rules = list(c, "recurring_schedules")?;
    let windows = expanded(&dated, &rules, q.from, q.to)?;
    let travel = travel::Plan::load(c)?;
    let closures = closures::Closures::load(c)?;
    let all = list(c, "appointments")?
        .into_iter()
        .chain(openings::reservations(c)?)
        .filter(active)
        .collect::<Vec<_>>();
    let now = Local::now().naive_local();
    let mut out = Results::default();
    for n in 0..=(q.to - q.from).num_days() {
        let day = q.from + Duration::days(n);
        if !q.days.is_empty()
            && !q
                .days
                .contains(&i64::from(day.weekday().number_from_monday()))
        {
            continue;
        }
        let midnight = day.and_time(NaiveTime::MIN);
        let first = midnight + Duration::minutes(q.after);
        let last = midnight + Duration::minutes(q.by);
        let mut day_rules = vec![];
        let mut pairs = BTreeSet::new();
        for s in &windows {
            if !overlap(timestamp(s, "start")?, timestamp(s, "end")?, first, last) {
                continue;
            }
            day_rules.push(s);
            let p = text(s, "provider")?;
            let place = text(s, "operatory")?;
            if s["kind"] == "working"
                && (doctor.is_empty() || doctor == p)
                && (room.is_empty() || room == place)
                && p != second
                && enabled(&providers, p)
                && enabled(&rooms, place)
            {
                pairs.insert((p, place));
            }
        }
        let mut day_bookings = vec![];
        for a in &all {
            let start = timestamp(a, "start")?;
            let end = timestamp(a, "end")?;
            if travel.near(start, end, first, last) {
                day_bookings.push((a, start, end));
            }
        }
        for (provider, operatory) in pairs {
            let at = office::placement(&links, operatory, day)?;
            let id = at.and_then(|l| l["site_id"].as_i64()).unwrap_or(0);
            let site = sites.get(&id);
            if id > 0 && site.is_none() || !q.sites.is_empty() && !q.sites.contains(&id) {
                continue;
            }
            let preview = json!({"provider":provider,"secondary_provider":second,"operatory":operatory,"patient_id":pid,"is_hygiene":false,"pattern":"","pattern_secondary":""});
            let secondary = secondary_configured(&preview, &dated, &rules);
            let constraints: Vec<_> = day_rules
                .iter()
                .copied()
                .filter(|r| {
                    r["operatory"] == operatory
                        || r["provider"] == provider
                        || !second.is_empty() && r["provider"] == second
                })
                .cloned()
                .collect();
            let conflicts: Vec<_> = day_bookings
                .iter()
                .copied()
                .filter(|(a, _, _)| {
                    a["patient_id"] == pid
                        || a["operatory"] == operatory
                        || shares_provider(a, &preview)
                })
                .collect();
            let fingerprint = office_key(pid, operatory, day, at, site);
            let location = site
                .map(|s| json!({"id":id,"name":s["name"],"code":s["code"],"address":s["address"]}))
                .unwrap_or(Value::Null);
            let summary = out
                .by_office
                .entry(id)
                .or_insert_with(|| json!({"site_id":id,"office":location,"count":0}));
            let mut template = preview.clone();
            template["office"] = location.clone();
            template["site_id"] = json!(id);
            template["expected_search_office"] = json!(fingerprint);
            let index = out.templates.len();
            out.templates.push(template);
            let mut minutes = q.after;
            while minutes + q.length <= q.by {
                let start = midnight + Duration::minutes(minutes);
                minutes += q.step;
                if start <= now {
                    continue;
                }
                out.considered += 1;
                if out.considered > 75_000 {
                    return Err(bad(
                        "Narrow the date range or choose an office, room or provider.",
                    ));
                }
                let end = start + Duration::minutes(q.length);
                let mut draft = preview.clone();
                draft["start"] = json!(start.format("%Y-%m-%dT%H:%M").to_string());
                draft["end"] = json!(end.format("%Y-%m-%dT%H:%M").to_string());
                if closures.covers(operatory, start, end)?
                    || available(&draft, &constraints, true, secondary, &links).is_err()
                {
                    continue;
                }
                let mut busy = false;
                for &(a, left, right) in &conflicts {
                    if travel.missing(a, &draft)?.is_some()
                        || overlap(start, end, left, right)
                            && (a["patient_id"] == pid
                                || a["operatory"] == operatory
                                || providers_overlap(a, &draft)?)
                    {
                        busy = true;
                        break;
                    }
                }
                if busy {
                    continue;
                }
                summary["count"] = json!(integer(summary, "count")? + 1);
                if summary["first"]["start"]
                    .as_str()
                    .is_none_or(|s| draft["start"].as_str().is_some_and(|d| d < s))
                {
                    draft["office"] = location.clone();
                    draft["site_id"] = json!(id);
                    draft["expected_search_office"] = json!(fingerprint);
                    summary["first"] = draft;
                }
                out.list.push((start, id, index));
            }
        }
    }
    out.list.sort_unstable();
    let total = out.list.len();
    let slots: Vec<_> = out
        .list
        .into_iter()
        .skip(q.offset)
        .take(30)
        .map(|(start, _, index)| {
            let mut slot = out.templates[index].clone();
            slot["start"] = json!(start.format("%Y-%m-%dT%H:%M").to_string());
            slot["end"] = json!(
                (start + Duration::minutes(q.length))
                    .format("%Y-%m-%dT%H:%M")
                    .to_string()
            );
            slot
        })
        .collect();
    let mut offices: Vec<_> = out.by_office.into_values().collect();
    offices.sort_by_key(|x| x["first"]["start"].as_str().unwrap_or("99999").to_string());
    Ok(
        json!({"total":total,"offset":q.offset,"limit":30,"slots":slots,"offices":offices,"patient_id":pid}),
    )
}
async fn search(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(compare(&c, &v)?))
}
