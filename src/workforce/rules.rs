//! Private rate presets for fictional time-card estimates. Each approval
//! retains the rate table and its calculation, even if a later rule changes.
use super::*;
use chrono::{Datelike, Timelike};
use std::collections::BTreeMap;

pub(super) const RULES: &str = "staff_time_rules";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/time-rules.js",
            asset(
                "text/javascript",
                include_str!("../../static/time-rules.js"),
            ),
        )
        .route("/api/workforce/rules", post(directory))
        .route("/api/workforce/rules/set", post(set))
        .route("/api/workforce/rules/preview", post(preview))
}
#[derive(serde::Deserialize, serde::Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Rates {
    rate_cents: i64,
    overtime_cents: i64,
    daily_minutes: i64,
    weekly_minutes: i64,
    week_start: i64,
    early_minutes: i64,
    late_minutes: i64,
    differential_cents: i64,
    weekend_cents: i64,
}
impl Rates {
    fn parse(d: &Value) -> ApiResult<Self> {
        let r: Self = serde_json::from_value(d.clone())
            .map_err(|_| bad("Check every time limit and hourly rate."))?;
        if !(1..=7).contains(&r.week_start)
            || !(0..=1440).contains(&r.daily_minutes)
            || !(0..=10080).contains(&r.weekly_minutes)
            || !(0..=1439).contains(&r.early_minutes)
            || !(1..=1440).contains(&r.late_minutes)
            || r.early_minutes > r.late_minutes
        {
            return Err(bad(
                "Check the day, week and early or late limits. Use zero to turn off an hours threshold.",
            ));
        }
        if !(0..=100_000_000).contains(&r.rate_cents)
            || [r.overtime_cents, r.differential_cents, r.weekend_cents]
                .into_iter()
                .any(|v| v != 0 && !(r.rate_cents..=100_000_000).contains(&v))
        {
            return Err(bad("Enter valid rates at or above the base hourly rate."));
        }
        if (r.overtime_cents > 0) != (r.daily_minutes > 0 || r.weekly_minutes > 0)
            || (r.differential_cents > 0) != (r.early_minutes > 0 || r.late_minutes < 1440)
        {
            return Err(bad(
                "Include a rate for each enabled threshold and remove unused rates.",
            ));
        }
        Ok(r)
    }
    fn start(&self, day: NaiveDate) -> ApiResult<NaiveDate> {
        let distance =
            (i64::from(day.weekday().number_from_monday()) - self.week_start).rem_euclid(7);
        day.checked_sub_signed(Duration::days(distance))
            .ok_or_else(|| bad("Check week start date."))
    }
}
fn admin(h: &HeaderMap) -> ApiResult<()> {
    origin(h)?;
    if actor()?.role != "admin" {
        return Err(forbidden());
    }
    Ok(())
}
fn latest(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut rules = BTreeMap::new();
    for row in list(c, RULES)? {
        rules.insert(integer(&row, "staff_id")?, row);
    }
    Ok(rules)
}
fn effective(c: &Connection, staff: i64) -> ApiResult<Value> {
    let rows = latest(c)?;
    let active = |id| rows.get(&id).filter(|r| r["active"] == true);
    active(staff)
        .or_else(|| active(0))
        .cloned()
        .ok_or_else(|| bad("Set a practice or personal time rule first."))
}
async fn directory(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    admin(&h)?;
    object(&v, &[])?;
    let c = lock(&db)?;
    let mut people = team::directory(&c)?;
    people.retain(|m| m["role"] != "read_only");
    let mut rows = list(&c, RULES)?;
    rows.reverse();
    Ok(Json(json!({"staff":people,"history":rows})))
}
async fn set(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    admin(&h)?;
    object(
        &v,
        &[
            "staff_id",
            "request_id",
            "previous_id",
            "confirm",
            "reason",
            "rates",
            "active",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, RULES, &v)?;
    if let Some(r) = prior {
        return Ok((StatusCode::OK, Json(r)));
    }
    let staff = integer(&v, "staff_id")?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose an active or retired rule."))?;
    let rows = latest(&tx)?;
    let current = rows.get(&staff);
    let name = if staff == 0 {
        "Practice default".to_string()
    } else {
        if active
            && !team::directory(&tx)?
                .iter()
                .any(|m| m["id"] == staff && m["role"] != "read_only")
        {
            return Err(bad("Choose an active team member who records time."));
        }
        staff_name(&tx, staff, active)?
    };
    if current.map(|r| &r["id"]).unwrap_or(&Value::Null) != &v["previous_id"] {
        return Err(conflict(
            "This time rule changed. Reload the current settings before saving.",
        ));
    }
    let settings = if active {
        Some(Rates::parse(&v["rates"])?)
    } else {
        if current.is_none_or(|r| r["active"] != true) || !v["rates"].is_null() {
            return Err(bad("Choose an active rule to retire."));
        }
        None
    };
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Keep the explanation within 500 characters."));
    }
    let row = workflow::create(
        &tx,
        RULES,
        json!({"staff_id":staff,"name":name,"rates":settings,"active":active,"previous_id":v["previous_id"],
      "reason":reason,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(row)))
}

#[derive(Default, serde::Serialize)]
struct Breakdown {
    ordinary_seconds: i64,
    overtime_seconds: i64,
    differential_seconds: i64,
    weekend_seconds: i64,
    paid_leave_seconds: i64,
    qualifying_daily_seconds: i64,
    qualifying_weekly_seconds: i64,
    multiple_seconds: i64,
}
impl Breakdown {
    fn total(&self) -> i64 {
        self.ordinary_seconds
            + self.overtime_seconds
            + self.differential_seconds
            + self.weekend_seconds
            + self.paid_leave_seconds
    }
    fn gross(&self, r: &Rates) -> i64 {
        ((self.ordinary_seconds + self.paid_leave_seconds) * r.rate_cents
            + self.overtime_seconds * r.overtime_cents
            + self.differential_seconds * r.differential_cents
            + self.weekend_seconds * r.weekend_cents
            + 1800)
            / 3600
    }
    fn add(&mut self, other: &Self) {
        self.ordinary_seconds += other.ordinary_seconds;
        self.overtime_seconds += other.overtime_seconds;
        self.differential_seconds += other.differential_seconds;
        self.weekend_seconds += other.weekend_seconds;
        self.qualifying_daily_seconds += other.qualifying_daily_seconds;
        self.qualifying_weekly_seconds += other.qualifying_weekly_seconds;
        self.multiple_seconds += other.multiple_seconds;
    }
}
struct Accumulator<'a> {
    rates: &'a Rates,
    day: i64,
    week: i64,
    buckets: Breakdown,
}
impl Accumulator<'_> {
    // Work up to the next minute or threshold. Clock-in date assigns the
    // entire shift to a card, day and workweek. Time-of-day rates follow
    // the local clock even when a shift crosses midnight.
    fn piece(&mut self, mut start: Stamp, mut seconds: i64) {
        let r = self.rates;
        while seconds > 0 {
            let local = start.with_timezone(&Local);
            let minute = i64::from(local.hour() * 60 + local.minute());
            let mut n = seconds.min(60 - i64::from(local.second()));
            let day = r.daily_minutes * 60 - self.day;
            let week = r.weekly_minutes * 60 - self.week;
            if day > 0 {
                n = n.min(day)
            }
            if week > 0 {
                n = n.min(week)
            }
            let daily = r.daily_minutes > 0 && day <= 0;
            let weekly = r.weekly_minutes > 0 && week <= 0;
            let late = minute < r.early_minutes || minute >= r.late_minutes;
            let weekend = local.weekday().number_from_monday() >= 6 && r.weekend_cents > 0;
            let overtime = daily || weekly;
            let b = &mut self.buckets;
            if daily {
                b.qualifying_daily_seconds += n;
            }
            if weekly {
                b.qualifying_weekly_seconds += n;
            }
            if u8::from(overtime) + u8::from(late) + u8::from(weekend) > 1 {
                b.multiple_seconds += n;
            }
            let high = [
                r.rate_cents,
                if overtime { r.overtime_cents } else { 0 },
                if weekend { r.weekend_cents } else { 0 },
                if late { r.differential_cents } else { 0 },
            ]
            .into_iter()
            .max()
            .unwrap();
            if overtime && high == r.overtime_cents {
                b.overtime_seconds += n;
            } else if weekend && high == r.weekend_cents {
                b.weekend_seconds += n;
            } else if late && high == r.differential_cents {
                b.differential_seconds += n;
            } else {
                b.ordinary_seconds += n;
            }
            self.day += n;
            self.week += n;
            seconds -= n;
            start += Duration::seconds(n);
        }
    }
    fn entry(&mut self, e: &Value) -> ApiResult<()> {
        let start = moment(e, "start")?;
        let total = (moment(e, "end")? - start).num_seconds();
        if !(0..=172800).contains(&total) {
            return Err(bad("Check the recorded shift times."));
        }
        let mut cursor = 0;
        let mut paid = 0;
        // Use the same whole-second convention as clock::totals. Apply
        // each unpaid interval's duration once, including fractional punches.
        for b in e["breaks"]
            .as_array()
            .ok_or_else(|| bad("Check breaks."))?
            .iter()
            .filter(|b| b["paid"] != true)
        {
            let a = moment(b, "start")?;
            let last = (a - start).num_seconds();
            let next = last + (moment(b, "end")? - a).num_seconds();
            if last < cursor || next < last || next > total {
                return Err(bad("Verify the unpaid breaks."));
            }
            self.piece(start + Duration::seconds(cursor), last - cursor);
            paid += last - cursor;
            cursor = next;
        }
        self.piece(start + Duration::seconds(cursor), total - cursor);
        if paid + total - cursor != integer(e, "paid_seconds")? {
            return Err(conflict("Review shift and break totals."));
        }
        Ok(())
    }
}
fn compute(c: &Connection, card: &Value) -> ApiResult<Value> {
    let staff = integer(card, "staff_id")?;
    if card["status"] != "submitted" {
        return Err(conflict("Choose a submitted time card."));
    }
    let rules = effective(c, staff)?;
    let rates = Rates::parse(&rules["rates"])?;
    let from = date(card, "from")?;
    let to = date(card, "to")?;
    let snapshot = &card["snapshot"];
    let mut by_day = BTreeMap::<NaiveDate, Vec<&Value>>::new();
    for entry in snapshot["entries"]
        .as_array()
        .ok_or_else(|| bad("Check submitted entries."))?
    {
        by_day.entry(date(entry, "day")?).or_default().push(entry);
    }
    let first = rates.start(from)?;
    let mut previous = 0;
    let mut lock_from = from;
    if rates.weekly_minutes > 0
        && first < from
        && by_day
            .keys()
            .next()
            .is_some_and(|d| *d - first < Duration::days(7))
    {
        lock_from = first;
        let last = from
            .pred_opt()
            .ok_or_else(|| bad("Check the card start."))?;
        let prior = cards::snapshot(c, staff, first, last)?;
        if prior["open"] != json!([]) || prior["pending"] != json!([]) {
            return Err(conflict(
                "Resolve open shifts and outstanding requests earlier in this workweek before applying the rule.",
            ));
        }
        previous = integer(&prior, "work_seconds")?;
    }
    let mut totals = Breakdown {
        paid_leave_seconds: integer(snapshot, "paid_leave_seconds")?,
        ..Default::default()
    };
    let mut week = first;
    let mut carry = previous;
    let mut days = vec![];
    for (day, mut entries) in by_day {
        if day < from || day > to {
            return Err(conflict("Review shift dates."));
        }
        let start = rates.start(day)?;
        if week != start {
            carry = 0;
            week = start;
        }
        entries.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
        let mut day_totals = Accumulator {
            rates: &rates,
            day: 0,
            week: carry,
            buckets: Breakdown::default(),
        };
        for e in entries {
            day_totals.entry(e)?;
        }
        carry = day_totals.week;
        totals.add(&day_totals.buckets);
        days.push(
            json!({"day":day,"from":week,"week_work_seconds":carry,"amounts":day_totals.buckets}),
        );
    }
    if totals.total() != integer(snapshot, "paid_seconds")? {
        return Err(conflict(
            "The recorded time no longer matches this estimate.",
        ));
    }
    let estimated = totals.gross(&rates);
    let token = sha256_hex(
        &json!([
            card["id"],
            card["revision"],
            rules["id"],
            lock_from,
            previous,
            totals,
            days
        ])
        .to_string(),
    );
    Ok(
        json!({"rule_id":rules["id"],"scope":rules["name"],"rates":rates,"rate_cents":rates.rate_cents,"workweek_from":lock_from,
       "prior_work_seconds":previous,"amounts":totals,"premium_seconds":totals.overtime_seconds+totals.differential_seconds+totals.weekend_seconds,
       "days":days,"estimated_cents":estimated,"stamp":token}),
    )
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    admin(&h)?;
    object(&v, &["id", "revision"])?;
    let c = lock(&db)?;
    let card = record(&c, "time_periods", integer(&v, "id")?)?;
    check_revision(&card, &v)?;
    Ok(Json(compute(&c, &card)?))
}
pub(super) fn reviewed(c: &Connection, card: &Value, v: &Value) -> ApiResult<Value> {
    object(v, &["revision", "status", "note", "confirm", "rule_stamp"])?;
    let estimate = compute(c, card)?;
    if estimate["stamp"] != v["rule_stamp"] {
        return Err(conflict(
            "The applicable rule or earlier work hours changed. Review a fresh estimate.",
        ));
    }
    Ok(estimate)
}
