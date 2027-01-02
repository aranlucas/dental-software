use super::*;
use axum::extract::Query;
use chrono::{Duration, NaiveTime};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    from: String,
    to: String,
}
pub(super) fn range(from: &str, to: &str) -> ApiResult<(NaiveDate, NaiveDate)> {
    let start = canonical_day(from)?;
    let end = canonical_day(to)?;
    if start > end
        || (end - start).num_days() > 365
        || start.year() < 1900
        || end.year() > 9998
        || end.succ_opt().is_none()
    {
        return Err(bad("Choose a range of 1–366 days"));
    }
    Ok((start, end))
}
const WORK: usize = 0;
const BLOCK: usize = 1;
const VISIT: usize = 2;
type Times = BTreeMap<NaiveDateTime, [i32; 3]>;
type Calendar = BTreeMap<(NaiveDate, String), Times>;
/// Split long intervals at midnight. Counters union overlapping schedules,
/// keep room blocks separate, and count a booked second at most once.
fn add(
    cal: &mut Calendar,
    v: &Value,
    column: usize,
    from: NaiveDate,
    to: NaiveDate,
    count: &mut usize,
) -> ApiResult<()> {
    let room = text(v, "operatory")?;
    let mut start = timestamp(v, "start")?.max(from.and_time(NaiveTime::MIN));
    let end = timestamp(v, "end")?.min(to.succ_opt().unwrap().and_time(NaiveTime::MIN));
    while start < end {
        if *count >= 100_000 {
            return Err(bad("Too many visits for this range. Choose fewer days."));
        }
        *count += 1;
        let until = end.min((start.date() + Duration::days(1)).and_time(NaiveTime::MIN));
        let events = cal.entry((start.date(), room.to_owned())).or_default();
        events.entry(start).or_default()[column] += 1;
        events.entry(until).or_default()[column] -= 1;
        start = until;
    }
    Ok(())
}
fn summarize(date: NaiveDate, room: String, entries: Times) -> Value {
    let mut totals = [0i64; 5];
    let mut active = [0i32; 3];
    let mut prior = date.and_time(NaiveTime::MIN);
    let mut gaps: Vec<(NaiveDateTime, NaiveDateTime)> = vec![];
    for (point, changes) in entries {
        let sec = (point - prior).num_seconds();
        let open = active[WORK] > 0 && active[BLOCK] == 0;
        let busy = active[VISIT] > 0;
        for (idx, applies) in [
            open,
            active[BLOCK] > 0 && active[WORK] > 0,
            busy,
            open && busy,
            busy && !open,
        ]
        .into_iter()
        .enumerate()
        {
            if applies {
                totals[idx] += sec;
            }
        }
        if open && !busy && sec > 0 {
            if let Some(last) = gaps.last_mut().filter(|pair| pair.1 == prior) {
                last.1 = point;
            } else {
                gaps.push((prior, point));
            }
        }
        for n in 0..3 {
            active[n] += changes[n];
        }
        prior = point;
    }
    let ts = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S").to_string();
    let openings = gaps
        .into_iter()
        .map(|(a, b)| json!({"from":ts(a),"to":ts(b),"seconds":(b-a).num_seconds()}))
        .collect::<Vec<_>>();
    json!({"day":date,"room":room,"open":totals[0],"blocked":totals[1],"booked":totals[2],"used":totals[3],"outside":totals[4],"openings":openings})
}
pub(super) async fn run(State(db): State<Db>, Query(q): Query<Filter>) -> ApiResult<Json<Value>> {
    let (from, to) = range(&q.from, &q.to)?;
    let mut cal = Calendar::new();
    let mut count = 0;
    let (mut dated, rules, appointments, reservations, closures, workspace_token) = {
        let c = lock(&db)?;
        (
            list(&c, "schedules")?,
            list(&c, "recurring_schedules")?,
            list(&c, "appointments")?,
            openings::reservations(&c)?,
            scheduling::closures::Closures::load(&c)?,
            auth::current_actor()
                .map(|actor| changes::marker(&c, &actor))
                .transpose()?,
        )
    };
    for r in &mut dated {
        scheduling::defaults("schedules", r);
    }
    for s in scheduling::expanded(&dated, &rules, from, to)? {
        add(
            &mut cal,
            &s,
            if s["kind"] == "block" { BLOCK } else { WORK },
            from,
            to,
            &mut count,
        )?;
    }
    let rooms = cal.keys().map(|(_, name)| name.clone()).collect();
    for band in closures.bands(&rooms, from, to)? {
        add(&mut cal, &band, BLOCK, from, to, &mut count)?;
    }
    for reservation in reservations {
        add(&mut cal, &reservation, BLOCK, from, to, &mut count)?;
    }
    for a in appointments.iter().filter(|a| active(a)) {
        add(&mut cal, a, VISIT, from, to, &mut count)?;
    }
    let rows = cal
        .into_iter()
        .map(|((d, r), times)| summarize(d, r, times))
        .collect::<Vec<_>>();
    Ok(Json(
        json!({"from":from,"to":to,"rows":rows,"workspace_token":workspace_token}),
    ))
}
