//! Review a day or week of provider hours as a single unit before
//! repeating it. Copy the actual calendar (after recurring exceptions).
//! Materialize repeated windows as compact weekly patterns, with dated
//! exceptions for protected days. Undo only an unchanged published set.
use super::*;
use crate::scheduling::closures::Closures;
use chrono::Timelike;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, optional, signed_attempt};
pub(crate) const COPIES: &str = "schedule_copies";
pub(crate) const UNDOS: &str = "schedule_copy_reversals";
const DATED: &str = "schedules";
const RULE: &str = "recurring_schedules";
pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/schedule-copy.js",
            asset(
                "text/javascript",
                include_str!("../../static/schedule-copy.js"),
            ),
        )
        .route(
            "/schedule-copy.css",
            asset("text/css", include_str!("../../static/schedule-copy.css")),
        )
        .route("/api/office/hours/review", post(review))
        .route("/api/office/hours/apply", post(apply))
        .route("/api/office/hours/undo", post(undo))
}
type Pair = (String, String);
type ChangeKey = (String, i64);
type Assignment = (Pair, String, String, String, String);
const MAX_WINDOWS: usize = 3000;
fn key(v: &Value) -> ApiResult<Pair> {
    Ok((
        text(v, "provider")?.to_owned(),
        text(v, "operatory")?.to_owned(),
    ))
}
fn shift(day: NaiveDate, n: i64) -> ApiResult<NaiveDate> {
    day.checked_add_signed(Duration::days(n))
        .ok_or_else(|| bad("Date outside the supported calendar."))
}
fn clock(t: NaiveDateTime) -> String {
    t.format("%H:%M").to_string()
}
fn assignment(v: &Value) -> ApiResult<Assignment> {
    let left = timestamp(v, "start")?;
    let right = timestamp(v, "end")?;
    if left.date() != right.date()
        || left.second() != 0
        || right.second() != 0
        || left.nanosecond() != 0
        || right.nanosecond() != 0
    {
        return Err(bad(
            "Only same-day hours with whole minutes can be copied. Enter overnight and partial-minute shifts separately.",
        ));
    }
    Ok((
        key(v)?,
        text(v, "kind")?.to_owned(),
        clock(left),
        clock(right),
        optional(v, "reason")?.to_owned(),
    ))
}
struct Pattern {
    source: NaiveDate,
    days: i64,
    start: NaiveDate,
    end: NaiveDate,
    step: i64,
    repeats: i64,
    replace: bool,
    blocks: bool,
    provider: String,
    room: String,
    site: Option<i64>,
}
impl Pattern {
    fn read(v: &Value) -> ApiResult<Self> {
        object(
            v,
            &[
                "source",
                "target",
                "unit",
                "copies",
                "spacing",
                "provider",
                "operatory",
                "site_id",
                "mode",
                "include_blocks",
            ],
        )?;
        let source = canonical_day(text(v, "source")?)?;
        let start = canonical_day(text(v, "target")?)?;
        let days = match text(v, "unit")? {
            "day" => 1,
            "week" => 7,
            _ => return Err(bad("Choose one day or a week.")),
        };
        let spacing = integer(v, "spacing")?;
        let repeats = integer(v, "copies")?;
        if !(1..=52).contains(&repeats)
            || !(1..=12).contains(&spacing)
            || start < Local::now().date_naive()
            || source.year() < 1900
            || source.year() > 9997
        {
            return Err(bad(
                "Use 1–52 copies, a 1–12 unit interval, and a target of today or later.",
            ));
        }
        let step = spacing * days;
        let count = (repeats - 1) * step + days;
        let end = shift(start, count - 1)?;
        if count > 366 || end.year() > 9998 || source <= end && shift(source, days - 1)? >= start {
            return Err(bad(
                "Use a target period up to 366 days, outside the source dates.",
            ));
        }
        choice(v, "mode", &["fill", "replace"])?;
        let site = if v["site_id"].is_null() {
            None
        } else {
            Some(integer(v, "site_id")?)
        };
        Ok(Self {
            source,
            start,
            end,
            days,
            step,
            repeats,
            replace: v["mode"] == "replace",
            blocks: v["include_blocks"]
                .as_bool()
                .ok_or_else(|| bad("Choose whether to copy blocks."))?,
            provider: optional(v, "provider")?.to_owned(),
            room: optional(v, "operatory")?.to_owned(),
            site,
        })
    }
    fn accepts(&self, v: &Value) -> bool {
        (self.blocks || v["kind"] == "working")
            && (self.provider.is_empty() || v["provider"] == self.provider)
            && (self.room.is_empty() || v["operatory"] == self.room)
    }
}
fn site(links: &[Value], room: &str, day: NaiveDate) -> ApiResult<Option<i64>> {
    Ok(office::placement(links, room, day)?.and_then(|l| l["site_id"].as_i64()))
}
fn closed(closures: &Closures, room: &str, day: NaiveDate) -> ApiResult<bool> {
    closures.covers(
        room,
        day.and_time(NaiveTime::MIN),
        shift(day, 1)?.and_time(NaiveTime::MIN),
    )
}
fn unit(a: &Assignment) -> Value {
    let ((provider, room), kind, start, end, reason) = a;
    json!({"provider":provider,"operatory":room,"kind":kind,"start_time":start,"end_time":end,"reason":reason})
}
fn pattern_for(c: &Connection, a: &Assignment, days: &BTreeSet<NaiveDate>) -> ApiResult<Value> {
    let min = *days.first().ok_or_else(|| bad("Missing copy dates"))?;
    let max = *days.last().unwrap();
    let weekdays = days
        .iter()
        .map(|d| d.weekday().number_from_monday())
        .collect::<BTreeSet<_>>();
    let mut excluded = vec![];
    for offset in 0..=(max - min).num_days() {
        let day = shift(min, offset)?;
        if !days.contains(&day) && weekdays.contains(&day.weekday().number_from_monday()) {
            excluded.push(day);
        }
    }
    let mut r = unit(a);
    r["status"] = json!("active");
    r["revision"] = json!(1);
    r["date_from"] = json!(min);
    r["date_to"] = json!(max);
    r["weekdays"] = json!(weekdays);
    r["interval_weeks"] = json!(1);
    r["excluded_dates"] = json!(excluded);
    fields(c, &r)?;
    Ok(r)
}
// One decision per provider, chair and target date. Replacing a morning
// and afternoon for the same day is evaluated together.
type DayKey = (Pair, NaiveDate);
#[derive(Default)]
struct Change {
    windows: BTreeMap<Assignment, BTreeSet<NaiveDate>>,
    removed: BTreeMap<ChangeKey, BTreeSet<NaiveDate>>,
    actions: Vec<Value>,
    skipped: Vec<Value>,
    warnings: usize,
    removals: usize,
    size: usize,
}
fn warning(v: &Value, other: &Value) -> bool {
    (v["operatory"] == other["operatory"] || v["provider"] == other["provider"])
        && (v["provider"] != other["provider"]
            || v["operatory"] != other["operatory"]
            || other["kind"] == "block")
        && v["start_time"].as_str() < other["end_time"].as_str()
        && v["end_time"].as_str() > other["start_time"].as_str()
}
fn prepare(c: &Connection, q: &Pattern, dated: &[Value], rules: &[Value]) -> ApiResult<Change> {
    let links = list(c, "room_placements")?;
    let closures = Closures::load(c)?;
    let site_id = q.site;
    if let Some(id) = site_id
        && record(c, "office_sites", id)?["active"] != true
    {
        return Err(conflict("Choose an active office."));
    }
    let source = scheduling::expanded(dated, rules, q.source, shift(q.source, q.days - 1)?)?;
    let mut chosen: BTreeMap<DayKey, BTreeSet<Assignment>> = BTreeMap::new();
    let mut batch = Change::default();
    for window in source.iter().filter(|v| q.accepts(v)) {
        let day = timestamp(window, "start")?.date();
        if day < q.source {
            continue;
        }
        let pair = key(window)?;
        let owner = site(&links, &pair.1, day)?;
        if site_id.is_some() && owner != site_id {
            continue;
        }
        let a = assignment(window)?;
        if closed(&closures, &pair.1, day)? {
            batch.skipped.push(
                json!({"date":day,"provider":pair.0,"operatory":pair.1,"why":"Source closure"}),
            );
            continue;
        }
        chosen.entry((pair, day)).or_default().insert(a);
    }
    if chosen.is_empty() {
        return Err(bad(
            "No matching hours to copy. Check the source dates, room, provider and closures.",
        ));
    }
    let count: usize = chosen.values().map(|v| v.len()).sum();
    if count > 160 || count * q.repeats as usize > MAX_WINDOWS {
        return Err(bad(
            "Copy up to 160 source intervals and 3,000 resulting intervals at once. Narrow the selection.",
        ));
    }
    let mut existing: BTreeMap<NaiveDate, Vec<&Value>> = BTreeMap::new();
    let target = scheduling::expanded(dated, rules, q.start, q.end)?;
    for row in &target {
        let first = timestamp(row, "start")?.date();
        let end = timestamp(row, "end")?;
        existing.entry(first).or_default().push(row);
        if end.date() != first && end.time() != NaiveTime::MIN {
            existing.entry(end.date()).or_default().push(row);
        }
    }
    let now = Local::now().naive_local();
    let mut added: BTreeMap<NaiveDate, Vec<Value>> = BTreeMap::new();
    for copy in 0..q.repeats {
        for ((pair, day), members) in &chosen {
            let date = shift(q.start, copy * q.step + (*day - q.source).num_days())?;
            let owner = site(&links, &pair.1, date)?;
            let old = existing.get(&date).map(Vec::as_slice).unwrap_or_default();
            let same = old
                .iter()
                .copied()
                .filter(|v| q.accepts(v) && v["provider"] == pair.0 && v["operatory"] == pair.1)
                .collect::<Vec<_>>();
            let new = members.iter().map(unit).collect::<Vec<_>>();
            let mut entry = json!({"provider":pair.0,"operatory":pair.1,"site_id":owner,"source":day,"date":date});
            let reason = if site(&links, &pair.1, *day)? != owner {
                Some("Room changed office")
            } else if closed(&closures, &pair.1, date)? {
                Some("Target closure")
            } else if old.iter().any(|r| {
                (r["operatory"] == pair.1 || r["provider"] == pair.0) && assignment(r).is_err()
            }) {
                Some("Overnight or partial-minute target hours")
            } else if !q.replace && !same.is_empty() {
                Some("Existing hours")
            } else if date == now.date()
                && (members.iter().any(|a| a.2 <= clock(now))
                    || same
                        .iter()
                        .any(|v| timestamp(v, "start").is_ok_and(|t| t <= now)))
            {
                Some("Already started")
            } else {
                None
            };
            if let Some(reason) = reason {
                entry["why"] = json!(reason);
                batch.skipped.push(entry);
                continue;
            }
            let mut replaced = vec![];
            for v in &same {
                let assignment = assignment(v)?;
                let k = (text(v, "source_kind")?.to_owned(), integer(v, "source_id")?);
                batch.removed.entry(k).or_default().insert(date);
                replaced.push(unit(&assignment));
                batch.removals += 1;
            }
            if batch.removals > MAX_WINDOWS {
                return Err(bad(
                    "Reduce the dates or select fewer rooms before replacing more than 3,000 time intervals.",
                ));
            }
            entry["new"] = json!(new);
            entry["replaced"] = json!(replaced);
            batch.actions.push(entry);
            added.entry(date).or_default().extend(new);
            for a in members {
                batch.size += 1;
                batch.windows.entry(a.clone()).or_default().insert(date);
            }
        }
    }
    // A second pass compares each addition against the complete, proposed
    // day. Hours scheduled for replacement are no longer conflicts.
    for entry in &mut batch.actions {
        let d = date(entry, "date")?;
        let (p, r) = key(entry)?;
        let new = entry["new"]
            .as_array()
            .ok_or_else(|| bad("Missing provider hours"))?;
        let mut warnings = vec![];
        for w in existing
            .get(&d)
            .into_iter()
            .flatten()
            .copied()
            .filter(|a| a["provider"] == p || a["operatory"] == r)
        {
            let k = (text(w, "source_kind")?.to_owned(), integer(w, "source_id")?);
            if batch.removed.get(&k).is_some_and(|v| v.contains(&d)) {
                continue;
            }
            let mut other = unit(&assignment(w)?);
            if new.iter().any(|a| warning(a, &other)) {
                other["existing"] = json!(true);
                warnings.push(other);
            }
        }
        for other in added.get(&d).into_iter().flatten() {
            if (other["provider"] != p || other["operatory"] != r)
                && new.iter().any(|a| warning(a, other))
            {
                warnings.push(other.clone());
            }
        }
        if warnings.len() > 160 {
            return Err(bad(
                "More than 160 overlapping hours for one resource. Narrow the selection.",
            ));
        }
        if !warnings.is_empty() {
            batch.warnings += 1;
        }
        entry["overlaps"] = json!(warnings);
    }
    if batch.size == 0 && batch.skipped.is_empty() {
        return Err(bad("Select hours to copy."));
    }
    batch
        .actions
        .sort_by(|a, b| a["date"].as_str().cmp(&b["date"].as_str()));
    Ok(batch)
}
// Retain only the fields needed to restore the prior status or exclusions.
// Any later change to a touched record prevents automatic undo.
struct Update {
    kind: &'static str,
    before: Value,
    after: Value,
}
struct Proposal {
    changed: Vec<Update>,
    additions: Vec<Value>,
    report: Value,
}
fn prepare_change(c: &Connection, d: &Value) -> ApiResult<Proposal> {
    let spec = Pattern::read(d)?;
    let dated = list(c, DATED)?;
    let rules = list(c, RULE)?;
    let change = prepare(c, &spec, &dated, &rules)?;
    let mut after_dated = dated.clone();
    let mut after_rules = rules.clone();
    let mut changed = vec![];
    for ((kind, id), days) in change.removed {
        let (kind, target) = if kind == DATED {
            (DATED, &mut after_dated)
        } else {
            (RULE, &mut after_rules)
        };
        let row = target
            .iter_mut()
            .find(|r| r["id"] == id)
            .ok_or_else(|| conflict("Refresh the source schedules."))?;
        let before = row.clone();
        if kind == DATED {
            row["status"] = json!("inactive");
        } else {
            let excluded = row["excluded_dates"]
                .as_array_mut()
                .ok_or_else(|| bad("Invalid recurring hours"))?;
            excluded.extend(days.iter().map(|d| json!(d)));
            row["revision"] = json!(
                integer(&before, "revision")?
                    .checked_add(1)
                    .ok_or_else(|| bad("Revision limit reached"))?
            );
            fields(c, row)?;
        }
        changed.push(Update {
            kind,
            before,
            after: row.clone(),
        });
    }
    let additions = change
        .windows
        .iter()
        .map(|(a, days)| pattern_for(c, a, days))
        .collect::<ApiResult<Vec<_>>>()?;
    after_rules.extend(additions.iter().cloned());
    scheduling::preserve_bookings(c, &dated, &rules, &after_dated, &after_rules)?;
    let report = json!({"source":spec.source,"source_end":shift(spec.source,spec.days-1)?,"from":spec.start,"through":spec.end,
        "dates":change.actions,"skipped":change.skipped,"added":change.size,"replaced":change.removals,"overlapping_days":change.warnings,"patterns":additions.len()});
    let keys = changed
        .iter()
        .map(|u| (&u.kind, &u.before))
        .collect::<Vec<_>>();
    let stamp = sha256_hex(&json!([d, &report, keys]).to_string());
    let mut report = report;
    report["stamp"] = json!(stamp);
    Ok(Proposal {
        changed,
        additions,
        report,
    })
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(d): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(prepare_change(&c, &d)?.report))
}
fn reason(v: &Value) -> ApiResult<&str> {
    let reason = text(v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Keep the reason within 500 characters."));
    }
    Ok(reason)
}
fn fingerprint(v: &Value) -> String {
    sha256_hex(&v.to_string())
}
fn persist(c: &Connection, kind: &str, r: &Value, action: &str) -> ApiResult<()> {
    let id = integer(r, "id")?;
    save(c, kind, id, r)?;
    audit(c, action, kind, id)
}
type Receipt = ApiResult<(StatusCode, Json<Value>)>;
async fn apply(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Receipt {
    origin(&h)?;
    object(
        &v,
        &[
            "draft",
            "stamp",
            "confirm",
            "confirm_overlaps",
            "confirm_replace",
            "reason",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, COPIES, &v)?;
    if let Some(r) = replay {
        return Ok((StatusCode::OK, Json(r)));
    }
    let p = prepare_change(&tx, &v["draft"])?;
    if p.report["stamp"] != v["stamp"] {
        return Err(conflict("Calendar changed. Review the dates again."));
    }
    if p.additions.is_empty() {
        return Err(bad("There are no new hours to publish."));
    }
    if p.report["overlapping_days"] != 0 && v["confirm_overlaps"] != true {
        return Err(bad(
            "Review overlapping provider and room assignments first.",
        ));
    }
    if !p.changed.is_empty() && v["confirm_replace"] != true {
        return Err(bad("Confirm replacement of the listed hours."));
    }
    let why = reason(&v)?;
    let mut created = vec![];
    let mut edited = vec![];
    for change in p.changed {
        persist(&tx, change.kind, &change.after, "copy-exception")?;
        edited.push(
            json!({"kind":change.kind,"id":change.after["id"],"hash":fingerprint(&change.after),
         "old_status":change.before["status"],"old_exclusions":change.before["excluded_dates"]}),
        );
    }
    for mut r in p.additions {
        r["recorded_by"] = json!(auth::actor_snapshot());
        let out = persist_new(&tx, RULE, r)?;
        created.push(json!({"id":out["id"],"hash":fingerprint(&out)}));
    }
    let report = p.report;
    let out = create(
        &tx,
        COPIES,
        json!({"draft":v["draft"],"created_rules":created,"edited":edited,
       "from":report["from"],"through":report["through"],"added":report["added"],"overlapping_days":report["overlapping_days"],
       "replaced":report["replaced"],"skipped":report["skipped"].as_array().map(Vec::len),"reason":why,
       "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
async fn undo(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Receipt {
    origin(&h)?;
    object(&v, &["copy_id", "confirm", "reason", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, UNDOS, &v)?;
    if let Some(row) = replay {
        return Ok((StatusCode::OK, Json(row)));
    }
    let copy = record(&tx, COPIES, integer(&v, "copy_id")?)?;
    if list(&tx, UNDOS)?.iter().any(|r| r["copy_id"] == copy["id"]) {
        return Err(conflict("This schedule copy was already undone."));
    }
    if date(&copy, "from")? < Local::now().date_naive() {
        return Err(conflict(
            "The copied dates already started. Adjust future exceptions directly.",
        ));
    }
    let before = list(&tx, DATED)?;
    let rules = list(&tx, RULE)?;
    let mut dated = before.clone();
    let mut after = rules.clone();
    for (k, created) in [("created_rules", true), ("edited", false)] {
        for item in copy[k].as_array().into_iter().flatten() {
            let (kind, records) = if item["kind"] == DATED {
                (DATED, &mut dated)
            } else {
                (RULE, &mut after)
            };
            let row = records
                .iter_mut()
                .find(|r| r["id"] == item["id"])
                .ok_or_else(|| conflict("A copied schedule no longer exists."))?;
            if fingerprint(row) != item["hash"] {
                return Err(conflict(
                    "A schedule in this copy changed. Review it directly instead of undoing the copy.",
                ));
            }
            row["status"] = if created {
                json!("inactive")
            } else {
                item["old_status"].clone()
            };
            if kind == RULE {
                if !created {
                    row["excluded_dates"] = item["old_exclusions"].clone();
                }
                row["revision"] = json!(
                    integer(row, "revision")?
                        .checked_add(1)
                        .ok_or_else(|| bad("Revision limit reached"))?
                );
                fields(&tx, row)?;
            } else {
                for (key, kind) in [("provider", "providers"), ("operatory", "operatories")] {
                    scheduling::catalog(&tx, kind, text(row, key)?)?;
                }
            }
            persist(&tx, kind, row, "undo-copy")?;
        }
    }
    scheduling::preserve_bookings(&tx, &before, &rules, &dated, &after)?;
    let out = create(
        &tx,
        UNDOS,
        json!({"copy_id":copy["id"],"request_id":v["request_id"],"fingerprint":fp,"reason":reason(&v)?}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
