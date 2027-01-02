//! Calendar workload. One provider may be published across several
//! rooms. A second of time contributes once to their available hours.
//! No patient identifiers, appointment notes, or financial data leave here.
use super::*;
use axum::extract::Query;
use chrono::NaiveTime;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/provider-load.js",
            asset(
                "text/javascript",
                include_str!("../../static/provider-load.js"),
            ),
        )
        .route("/api/insights/providers", get(run))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    from: String,
    to: String,
    site_id: Option<i64>,
}

type Time = NaiveDateTime;
type Span = (Time, Time);
const PUBLISHED: usize = 0;
const WORK: usize = 1;
const BLOCK: usize = 2;
const HELD: usize = 3;
const TREATING: usize = 4;
const VISITING: usize = 5;
const COMPLETE: usize = 6;
const BROKEN: usize = 7;
const N: usize = 8;
type Points = BTreeMap<Time, [i32; N]>;
type Days = BTreeMap<(NaiveDate, String), Points>;
type Gaps = Vec<Span>;

struct Report {
    first: Time,
    last: Time,
    chosen: Option<i64>,
    offices: Vec<Value>,
    room_blocks: BTreeMap<(NaiveDate, String), Vec<Span>>,
    days: Days,
    count: usize,
}
fn insert(points: &mut Points, (start, end): Span, idx: usize) {
    points.entry(start).or_default()[idx] += 1;
    points.entry(end).or_default()[idx] -= 1;
}
fn intervals(v: &Value) -> ApiResult<Span> {
    Ok((timestamp(v, "start")?, timestamp(v, "end")?))
}
fn combine(values: &mut Vec<Span>) {
    let mut merged = vec![];
    values.sort_unstable();
    for (a, b) in values.drain(..) {
        if let Some((_, end)) = merged.last_mut()
            && a <= *end
        {
            *end = b.max(*end);
        } else {
            merged.push((a, b));
        }
    }
    *values = merged;
}
fn subtract(points: &mut Points, (mut start, end): Span, blocks: &[Span]) {
    for &(a, b) in &blocks[blocks.partition_point(|(_, stop)| *stop <= start)..] {
        if a >= end {
            break;
        }
        if a > start {
            insert(points, (start, a), WORK);
        }
        start = b.max(start);
        if start >= end {
            return;
        }
    }
    if start < end {
        insert(points, (start, end), WORK);
    }
}
impl Report {
    fn selected(&self, room: &str, day: NaiveDate) -> ApiResult<bool> {
        let Some(id) = self.chosen else {
            return Ok(true);
        };
        Ok(office::placement(&self.offices, room, day)?
            .and_then(|r| r["site_id"].as_i64())
            .unwrap_or(0)
            == id)
    }
    fn parts(
        &mut self,
        (start, end): Span,
        mut use_part: impl FnMut(&mut Self, NaiveDate, Span) -> ApiResult<()>,
    ) -> ApiResult<()> {
        let mut left = start.max(self.first);
        let stop = end.min(self.last);
        while left < stop {
            self.count += 1;
            if self.count > 150_000 {
                return Err(bad("Choose a shorter provider workload range."));
            }
            let d = left.date();
            let right = d.succ_opt().unwrap().and_time(NaiveTime::MIN).min(stop);
            use_part(self, d, (left, right))?;
            left = right;
        }
        Ok(())
    }
    fn block(&mut self, v: &Value) -> ApiResult<()> {
        let room = text(v, "operatory")?;
        let name = v["provider"].as_str().unwrap_or("");
        self.parts(intervals(v)?, |this, d, span| {
            // A schedule block follows its provider across locations. A
            // closure has a room and no provider, so it stays with its office.
            if !name.is_empty() {
                insert(
                    this.days.entry((d, name.to_owned())).or_default(),
                    span,
                    BLOCK,
                );
            }
            this.room_blocks
                .entry((d, room.to_owned()))
                .or_default()
                .push(span);
            Ok(())
        })
    }
    fn work(&mut self, v: &Value) -> ApiResult<()> {
        let room = text(v, "operatory")?;
        let name = text(v, "provider")?;
        self.parts(intervals(v)?, |this, d, span| {
            if !this.selected(room, d)? {
                return Ok(());
            }
            let row = this.days.entry((d, name.to_owned())).or_default();
            insert(row, span, PUBLISHED);
            let blocks = this
                .room_blocks
                .get(&(d, room.to_owned()))
                .map(Vec::as_slice)
                .unwrap_or_default();
            subtract(row, span, blocks);
            Ok(())
        })
    }
    fn visit(&mut self, v: &Value, held: bool) -> ApiResult<()> {
        if v["status"] == "cancelled" {
            return Ok(());
        }
        let (a, b) = intervals(v)?;
        if a >= self.last || b <= self.first {
            return Ok(());
        }
        let room = text(v, "operatory")?;
        for provider in ["provider", "secondary_provider"]
            .into_iter()
            .filter_map(|key| v[key].as_str())
            .filter(|s| !s.is_empty())
        {
            let idx = if held {
                HELD
            } else if v["status"] == "broken" {
                BROKEN
            } else if scheduling::treating_provider(v) == provider {
                TREATING
            } else {
                VISITING
            };
            for span in scheduling::provider_segments(v, provider)? {
                self.parts(span, |this, d, span| {
                    if !this.selected(room, d)? {
                        return Ok(());
                    }
                    let row = this.days.entry((d, provider.to_owned())).or_default();
                    insert(row, span, idx);
                    if !held && v["status"] == "completed" {
                        insert(row, span, COMPLETE);
                    }
                    Ok(())
                })?;
            }
        }
        Ok(())
    }
}
#[derive(Default, serde::Serialize)]
struct Totals {
    published: i64,
    blocked: i64,
    open: i64,
    booked: i64,
    used: i64,
    outside: i64,
    treating: i64,
    visiting: i64,
    completed: i64,
    held: i64,
    free: i64,
    overlap: i64,
    broken: i64,
}
fn summarize(day: NaiveDate, provider: String, points: Points) -> Option<Value> {
    let mut t = Totals::default();
    let mut active = [0i32; N];
    let mut left = day.and_time(NaiveTime::MIN);
    let mut gaps = Gaps::new();
    for (right, changes) in points {
        let n = (right - left).num_seconds();
        let open = active[WORK] > 0 && active[BLOCK] == 0;
        let occupied = active[TREATING] + active[VISITING];
        let held = active[HELD] > 0;
        let free = open && occupied == 0 && !held;
        if active[PUBLISHED] > 0 {
            t.published += n;
        }
        if open {
            t.open += n;
        }
        if occupied > 0 {
            t.booked += n;
            if open {
                t.used += n;
            } else {
                t.outside += n;
            }
            if occupied > 1 {
                t.overlap += n;
            }
            if active[TREATING] > 0 {
                t.treating += n;
            } else {
                t.visiting += n;
            }
        } else if open && held {
            t.held += n;
        }
        if active[COMPLETE] > 0 {
            t.completed += n;
        }
        if active[BROKEN] > 0 {
            t.broken += n;
        }
        if free && n > 0 {
            t.free += n;
            if let Some((_, end)) = gaps.last_mut()
                && *end == left
            {
                *end = right;
            } else {
                gaps.push((left, right))
            }
        }
        for i in 0..N {
            active[i] += changes[i];
        }
        left = right;
    }
    t.blocked = t.published - t.open;
    if t.published + t.booked + t.broken == 0 {
        return None;
    }
    let slots: Vec<_> = gaps
        .into_iter()
        .map(|(a, b)| json!({"from":a,"to":b,"seconds":(b-a).num_seconds()}))
        .collect();
    Some(json!({"day":day,"provider":provider,"seconds":t,"gaps":slots}))
}

async fn run(State(db): State<Db>, Query(q): Query<Filter>) -> ApiResult<Json<Value>> {
    let (from, to) = capacity::range(&q.from, &q.to)?;
    let (mut dated, rules, visits, holds, closures, offices, token) = {
        let c = lock(&db)?;
        if let Some(id) = q.site_id
            && id != 0
        {
            record(&c, "office_sites", id)?;
        }
        (
            list(&c, "schedules")?,
            list(&c, "recurring_schedules")?,
            list(&c, "appointments")?,
            openings::reservations(&c)?,
            scheduling::closures::Closures::load(&c)?,
            list(&c, "room_placements")?,
            auth::current_actor()
                .map(|a| changes::marker(&c, &a))
                .transpose()?,
        )
    };
    for item in &mut dated {
        scheduling::defaults("schedules", item);
    }
    let windows = scheduling::expanded(&dated, &rules, from, to)?;
    let rooms = windows
        .iter()
        .filter_map(|s| s["operatory"].as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>();
    let mut report = Report {
        first: from.and_time(NaiveTime::MIN),
        last: to.succ_opt().unwrap().and_time(NaiveTime::MIN),
        chosen: q.site_id,
        offices,
        room_blocks: BTreeMap::new(),
        days: Days::new(),
        count: 0,
    };
    for row in windows.iter().filter(|s| s["kind"] == "block") {
        report.block(row)?;
    }
    for row in closures.bands(&rooms, from, to)? {
        report.block(&row)?;
    }
    for spans in report.room_blocks.values_mut() {
        combine(spans);
    }
    for row in windows.iter().filter(|s| s["kind"] == "working") {
        report.work(row)?;
    }
    for row in &visits {
        report.visit(row, false)?;
    }
    for row in &holds {
        report.visit(row, true)?;
    }
    let rows = report
        .days
        .into_iter()
        .filter_map(|((day, p), v)| summarize(day, p, v))
        .collect::<Vec<_>>();
    Ok(Json(
        json!({"from":from,"to":to,"site_id":q.site_id,"rows":rows,"workspace_token":token}),
    ))
}
