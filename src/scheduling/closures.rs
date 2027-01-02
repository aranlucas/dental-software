//! Practice and office closures. Booked visits stay on the calendar until
//! staff reschedule them. New bookings and reservations respect the dated
//! office of the room and all active closure intervals.
use super::*;
use chrono::Datelike;
use std::collections::BTreeSet;
use workflow::{create, object, optional, signed_attempt};
pub(crate) const CLOSURES: &str = "office_closures";
pub(crate) const RELEASES: &str = "office_reopenings";

pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/closures.js",
            asset("text/javascript", include_str!("../../static/closures.js")),
        )
        .route(
            "/closures.css",
            asset("text/css", include_str!("../../static/closures.css")),
        )
        .route("/api/office/closures/review", post(review))
        .route("/api/office/closures/save", post(publish))
}
#[derive(Clone)]
struct Period {
    id: i64,
    site: Option<i64>,
    start: NaiveDateTime,
    end: NaiveDateTime,
    name: String,
    occurrence: usize,
}
impl Period {
    fn read(r: &Value) -> ApiResult<Vec<Period>> {
        let name = text(r, "title")?;
        let mut out = vec![];
        for (n, part) in r["periods"]
            .as_array()
            .ok_or_else(|| bad("Missing dates"))?
            .iter()
            .enumerate()
        {
            out.push(Self {
                id: r["id"].as_i64().unwrap_or_default(),
                site: r["site_id"].as_i64(),
                start: timestamp(part, "start")?,
                end: timestamp(part, "end")?,
                name: name.to_owned(),
                occurrence: n,
            });
        }
        Ok(out)
    }
    fn applies(
        &self,
        room: &str,
        start: NaiveDateTime,
        end: NaiveDateTime,
        links: &[Value],
    ) -> ApiResult<bool> {
        if !overlap(start, end, self.start, self.end) {
            return Ok(false);
        }
        if self.site.is_none() {
            return Ok(true);
        }
        Ok(
            office::placement(links, room, start.date())?.and_then(|p| p["site_id"].as_i64())
                == self.site,
        )
    }
}
pub(crate) struct Closures {
    blocks: Vec<Period>,
    links: Vec<Value>,
}
impl Closures {
    pub(crate) fn load(c: &Connection) -> ApiResult<Self> {
        let rows = list(c, CLOSURES)?;
        if rows.is_empty() {
            return Ok(Self {
                blocks: vec![],
                links: vec![],
            });
        }
        let mut blocks = vec![];
        let mut released = BTreeSet::new();
        for row in list(c, RELEASES)? {
            let id = integer(&row, "closure_id")?;
            for n in row["released"].as_array().into_iter().flatten() {
                released.insert((id, n.as_u64().unwrap_or_default() as usize));
            }
        }
        for row in rows {
            blocks.extend(
                Period::read(&row)?
                    .into_iter()
                    .filter(|b| !released.contains(&(b.id, b.occurrence))),
            );
        }
        blocks.sort_by_key(|b| b.start);
        Ok(Self {
            blocks,
            links: list(c, "room_placements")?,
        })
    }
    pub(crate) fn covers(
        &self,
        room: &str,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> ApiResult<bool> {
        for b in &self.blocks {
            if b.start >= end {
                break;
            }
            if b.applies(room, start, end, &self.links)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    // Calendar and capacity summaries use the same room-only block. A closure
    // must never block its providers at another office.
    pub(crate) fn bands(
        &self,
        rooms: &BTreeSet<String>,
        from: NaiveDate,
        to: NaiveDate,
    ) -> ApiResult<Vec<Value>> {
        let mut out = Vec::new();
        let stop = to
            .succ_opt()
            .ok_or_else(|| bad("Date outside supported range."))?
            .and_time(NaiveTime::MIN);
        for b in &self.blocks {
            let mut left = b.start.max(from.and_time(NaiveTime::MIN));
            let end = b.end.min(stop);
            while left < end {
                let day = left.date();
                let right = day.succ_opt().unwrap().and_time(NaiveTime::MIN).min(end);
                for room in rooms {
                    if !b.applies(room, left, right, &self.links)? {
                        continue;
                    }
                    if out.len() >= 20000 {
                        return Err(bad(
                            "Too many office closures. Choose a shorter date range.",
                        ));
                    }
                    out.push(json!({"source_kind":CLOSURES,"source_id":b.id,"occurrence":b.occurrence,
                      "provider":"","operatory":room,"date":day,"start":fmt(left),"end":fmt(right),"kind":"block","status":"active",
                      "reason":format!("Closed · {}",b.name)}));
                }
                left = right;
            }
        }
        Ok(out)
    }
}
pub(crate) fn check(c: &Connection, v: &Value, appointments: &[Value], id: i64) -> ApiResult<()> {
    let closures = Closures::load(c)?;
    if closures.blocks.is_empty()
        || !closures.covers(
            text(v, "operatory")?,
            timestamp(v, "start")?,
            timestamp(v, "end")?,
        )?
    {
        return Ok(());
    }
    // Permit attendance and notes for an existing, acknowledged booking. A
    // cancelled visit cannot be reactivated and a released time cannot be reused.
    if id > 0
        && appointments.iter().any(|a| {
            a["id"] == id
                && active(a)
                && [
                    "start",
                    "end",
                    "provider",
                    "secondary_provider",
                    "operatory",
                    "patient_id",
                    "is_hygiene",
                    "pattern",
                    "pattern_secondary",
                ]
                .iter()
                .all(|&k| v[k] == a[k])
        })
    {
        return Ok(());
    }
    Err(conflict(
        "This office is closed at the selected time. Choose another date, time or room.",
    ))
}
pub(crate) fn check_room(c: &Connection, placed: &Value) -> ApiResult<()> {
    let closures = Closures::load(c)?;
    if closures.blocks.is_empty() {
        return Ok(());
    }
    let first = date(placed, "effective")?;
    let now = Local::now().naive_local();
    for a in list(c, "appointments")?
        .iter()
        .filter(|a| active(a) && a["operatory"] == placed["room"])
    {
        let start = timestamp(a, "start")?;
        let end = timestamp(a, "end")?;
        if start.date() < first || end <= now {
            continue;
        }
        for b in &closures.blocks {
            if b.site.is_some() && b.applies(text(a, "operatory")?, start, end, &closures.links)? {
                return Err(conflict(
                    "This room has a visit during an office closure. Resolve the visit before assigning the room.",
                ));
            }
        }
    }
    Ok(())
}
fn fmt(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M").to_string()
}
fn time(v: &Value, k: &str) -> ApiResult<NaiveTime> {
    let raw = text(v, k)?;
    NaiveTime::parse_from_str(raw, "%H:%M")
        .ok()
        .filter(|t| t.format("%H:%M").to_string() == raw)
        .ok_or_else(|| bad("Enter a local time in hours and minutes."))
}
fn occurrences(d: &Value) -> ApiResult<Vec<Value>> {
    let count = integer(d, "years")?;
    let from = canonical_day(text(d, "from")?)?;
    let through = canonical_day(text(d, "through")?)?;
    let all = d["whole_days"]
        .as_bool()
        .ok_or_else(|| bad("Select whole days or enter both times."))?;
    if !(1..=5).contains(&count)
        || from > through
        || from < Local::now().date_naive()
        || (through - from).num_days() >= 366
        || through.year() > 9993
    {
        return Err(bad(
            "Choose 1–366 days starting today or later. Repeat for up to 5 years.",
        ));
    }
    let (open, close) = if all {
        if !optional(d, "start_time")?.is_empty() || !optional(d, "end_time")?.is_empty() {
            return Err(bad("Remove the times for an all-day closure."));
        }
        (NaiveTime::MIN, NaiveTime::MIN)
    } else {
        (time(d, "start_time")?, time(d, "end_time")?)
    };
    let mut out = Vec::new();
    let mut prior = None;
    for n in 0..count {
        let in_year = |x: NaiveDate| {
            x.with_year(x.year() + n as i32).ok_or_else(|| {
                bad("One of those dates does not exist every year. Enter each closure separately.")
            })
        };
        let first = in_year(from)?;
        let last = in_year(through)?;
        let left = first.and_time(open);
        let right = if all { last.succ_opt().unwrap() } else { last }.and_time(close);
        if left >= right || right <= Local::now().naive_local() || prior.is_some_and(|t| t > left) {
            return Err(bad(
                "End after the start and the current time. Annual closures cannot overlap.",
            ));
        }
        prior = Some(right);
        out.push(json!({"from":first,"through":last,"start":fmt(left),"end":fmt(right)}));
    }
    Ok(out)
}
fn affected(c: &Connection, periods: &[Period], links: &[Value]) -> ApiResult<Value> {
    let mut entries = vec![];
    let now = Local::now().naive_local();
    let mut appointments = 0;
    let mut holds = 0;
    for (held, rows) in [
        (false, list(c, "appointments")?),
        (true, openings::reservations(c)?),
    ] {
        for a in rows {
            if !held && (!active(&a) || a["status"] == "completed") {
                continue;
            }
            let start = timestamp(&a, "start")?;
            let end = timestamp(&a, "end")?;
            if end <= now {
                continue;
            }
            let room = text(&a, "operatory")?;
            for part in periods {
                if !part.applies(room, start, end, links)? {
                    continue;
                }
                if held {
                    holds += 1;
                } else {
                    appointments += 1;
                }
                if entries.len() >= 500 {
                    return Err(bad(
                        "Choose a shorter closure or one office at a time. The review includes more than 500 visits and held times.",
                    ));
                }
                entries.push(json!({"id":if held{Value::Null}else{a["id"].clone()},"held":held,"start":a["start"],"end":a["end"],
               "provider":a["provider"],"operatory":room,"status":a["status"],"occurrence":part.occurrence}));
                break;
            }
        }
    }
    entries.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
    Ok(json!({"appointments":appointments,"holds":holds,"entries":entries}))
}
fn closing(c: &Connection, d: &Value) -> ApiResult<Value> {
    object(
        d,
        &[
            "operation",
            "title",
            "site_id",
            "from",
            "through",
            "whole_days",
            "start_time",
            "end_time",
            "years",
        ],
    )?;
    let title = text(d, "title")?;
    if title.chars().count() > 120 || title.contains(['\n', '\r']) {
        return Err(bad(
            "Enter a short calendar label of 120 characters or less.",
        ));
    }
    let mut o = json!({"operation":"close","title":title,"periods":occurrences(d)?,"whole_days":d["whole_days"],"site_id":d["site_id"],"office":"All offices","code":""});
    if !d["site_id"].is_null() {
        let site = record(c, "office_sites", integer(d, "site_id")?)?;
        if site["active"] != true {
            return Err(conflict("Choose an active office."));
        }
        o["office"] = site["name"].clone();
        o["site_revision"] = site["revision"].clone();
        o["code"] = site["code"].clone();
    } else if d.get("site_id").is_none() {
        return Err(bad("Specify an office or select all offices."));
    }
    let periods = Period::read(&o)?;
    let current = Closures::load(c)?;
    for b in &current.blocks {
        if periods
            .iter()
            .any(|p| p.site == b.site && overlap(p.start, p.end, b.start, b.end))
        {
            return Err(conflict(
                "An existing closure for the same office selection overlaps these dates. Review existing closures first.",
            ));
        }
    }
    let links = list(c, "room_placements")?;
    let review = affected(c, &periods, &links)?;
    Ok(json!({"record":o,"affected":review}))
}
fn reopening(c: &Connection, d: &Value) -> ApiResult<Value> {
    object(d, &["operation", "closure_id", "occurrence", "remaining"])?;
    let row = record(c, CLOSURES, integer(d, "closure_id")?)?;
    let chosen = integer(d, "occurrence")?;
    let rest = d["remaining"]
        .as_bool()
        .ok_or_else(|| bad("Choose one date or the remaining dates."))?;
    let rules = Closures::load(c)?;
    let mut indices = vec![];
    let mut periods = vec![];
    let mut overlaps = 0;
    let now = Local::now().naive_local();
    for b in &rules.blocks {
        let i = b.occurrence as i64;
        if row["id"] != b.id || b.end <= now || !(chosen == i || rest && i > chosen) {
            continue;
        }
        if rules.blocks.iter().any(|p| {
            p.id != b.id
                && (p.site == b.site || p.site.is_none() || b.site.is_none())
                && overlap(p.start, p.end, b.start, b.end)
        }) {
            overlaps += 1;
        }
        indices.push(i);
        periods.push(row["periods"][b.occurrence].clone());
    }
    if indices.first() != Some(&chosen) {
        return Err(conflict(
            "This date has ended or has already been reopened.",
        ));
    }
    Ok(
        json!({"record":{"operation":"reopen","closure_id":row["id"],"released":indices,"office":row["office"],"code":row["code"],"site_id":row["site_id"],"title":row["title"],"periods":periods,"whole_days":row["whole_days"]},"overlaps":overlaps}),
    )
}
fn preview(c: &Connection, d: &Value) -> ApiResult<Value> {
    let mut out = match text(d, "operation")? {
        "close" => closing(c, d)?,
        "reopen" => reopening(c, d)?,
        _ => return Err(bad("Choose close or reopen.")),
    };
    out["stamp"] = json!(sha256_hex(&out.to_string()));
    Ok(out)
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(d): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(preview(&c, &d)?))
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(
        &v,
        &[
            "draft",
            "reason",
            "confirm",
            "keep_bookings",
            "request_id",
            "stamp",
        ],
    )?;
    let k = if v["draft"]["operation"] == "reopen" {
        RELEASES
    } else {
        CLOSURES
    };
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = signed_attempt(&tx, k, &v)?;
    if let Some(prior) = replay {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let mut view = preview(&tx, &v["draft"])?;
    if v["stamp"] != view["stamp"] {
        return Err(conflict(
            "Office settings, bookings or closures changed. Review the schedule again.",
        ));
    }
    if view["affected"]["holds"].as_u64().unwrap_or(0) > 0 {
        return Err(conflict("Release or resolve the affected holds first."));
    }
    let count = view["affected"]["appointments"]
        .as_u64()
        .unwrap_or_default();
    if count > 0 && v["keep_bookings"] != true {
        return Err(conflict(
            "Confirm that existing bookings will stay in place until staff move them.",
        ));
    }
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 1000 {
        return Err(bad("Limit the reason to 1,000 characters."));
    }
    let mut row = view["record"].take();
    row["reason"] = json!(reason);
    row["request_id"] = v["request_id"].clone();
    row["fingerprint"] = json!(fingerprint);
    if k == CLOSURES {
        row["retained_visits"] = view["affected"]["entries"].take();
    }
    let out = create(&tx, k, row)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
