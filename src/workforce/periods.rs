//! Planned pay dates are scheduling aids. Cards remain individual,
//! reviewed snapshots and retain their original dates after corrections.
use super::*;
use chrono::{Datelike, Months, Weekday};
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, signed_attempt};
pub(crate) const SERIES: &str = "pay_period_series";
pub(crate) const REMOVAL: &str = "pay_period_withdrawals";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/pay-periods.js",
            asset(
                "text/javascript",
                include_str!("../../static/pay-periods.js"),
            ),
        )
        .route("/api/workforce/periods/review", post(review))
        .route("/api/workforce/periods/publish", post(publish))
        .route("/api/workforce/periods/team", post(team))
}
type Key = (i64, i64);
fn key(v: &Value) -> ApiResult<Key> {
    Ok((integer(v, "series_id")?, integer(v, "number")?))
}
pub(super) fn calendar(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut out = vec![];
    let mut withdrawn = BTreeSet::new();
    for row in list(c, REMOVAL)? {
        for part in row["dates"].as_array().into_iter().flatten() {
            withdrawn.insert(key(part)?);
        }
    }
    for series in list(c, SERIES)? {
        let id = integer(&series, "id")?;
        for value in series["dates"].as_array().into_iter().flatten() {
            if withdrawn.contains(&(id, integer(value, "number")?)) {
                continue;
            }
            let mut item = value.clone();
            item["series_id"] = json!(id);
            out.push(item);
        }
    }
    out.sort_by(|a, b| a["from"].as_str().cmp(&b["from"].as_str()));
    Ok(out)
}
pub(super) fn chosen(c: &Connection, v: &Value) -> ApiResult<Value> {
    let expected = &v["pay_period"];
    if expected.is_null() {
        return Ok(Value::Null);
    }
    let list = calendar(c)?;
    let part = list
        .iter()
        .find(|p| p["from"] == v["from"] && p["to"] == v["to"] && *p == expected)
        .ok_or_else(|| {
            conflict("The pay period changed. Refresh the time card and review the dates.")
        })?;
    Ok(part.clone())
}
fn step(day: NaiveDate, n: i64) -> ApiResult<NaiveDate> {
    day.checked_add_signed(Duration::days(n))
        .ok_or_else(|| bad("Pay date outside supported range."))
}
fn next_month(day: NaiveDate) -> ApiResult<NaiveDate> {
    day.with_day(1)
        .and_then(|d| d.checked_add_months(Months::new(1)))
        .ok_or_else(|| bad("Check the pay period dates."))
}
fn generate(v: &Value) -> ApiResult<Vec<Value>> {
    if v["cycle"] == "single" {
        object(v, &["operation", "from", "to", "pay_date", "cycle"])?;
        let (from, to) = period(text(v, "from")?, text(v, "to")?)?;
        let pay_date = canonical_day(text(v, "pay_date")?)?;
        if !(1900..=9990).contains(&from.year()) || !(0..=45).contains(&(pay_date - to).num_days())
        {
            return Err(bad(
                "Choose a supported start and a pay date from period end through 45 days later.",
            ));
        }
        return Ok(vec![
            json!({"number":1,"from":from,"to":to,"pay_date":pay_date,"adjusted":false,"cycle":"single"}),
        ]);
    }
    object(
        v,
        &[
            "operation",
            "from",
            "cycle",
            "count",
            "after",
            "weekend",
            "pay_weekday",
            "split_day",
        ],
    )?;
    let mut from = canonical_day(text(v, "from")?)?;
    let count = integer(v, "count")?;
    let after = integer(v, "after")?;
    if !(1900..=9990).contains(&from.year())
        || !(1..=53).contains(&count)
        || !(0..=45).contains(&after)
    {
        return Err(bad(
            "Choose 1–53 periods, a supported start and a pay delay of 0–45 days.",
        ));
    }
    let cycle = text(v, "cycle")?;
    let split = if cycle == "twice_monthly" {
        let n = integer(v, "split_day")?;
        if !(1..=27).contains(&n) || ![1, n + 1].contains(&(from.day() as i64)) {
            return Err(bad(
                "Start on the first of the month or the day after the split. Choose a split day from 1–27.",
            ));
        }
        n as u32
    } else {
        if !v["split_day"].is_null() {
            return Err(bad("Only a twice-monthly calendar uses a split day."));
        }
        0
    };
    choice(v, "weekend", &["keep", "previous", "next"])?;
    let target = match v.get("pay_weekday") {
        None | Some(Value::Null) => None,
        Some(_) => {
            let n = integer(v, "pay_weekday")?;
            if !(1..=7).contains(&n) || after != 0 || v["weekend"] != "keep" {
                return Err(bad(
                    "For a specific weekday, choose day 1–7 without a delay or weekend change.",
                ));
            }
            Some(n)
        }
    };
    let mut dates = Vec::new();
    for n in 1..=count {
        let next = match cycle {
            "weekly" => step(from, 7)?,
            "biweekly" => step(from, 14)?,
            "monthly" if from.day() == 1 => next_month(from)?,
            "monthly" => return Err(bad("Monthly periods start on the first.")),
            "twice_monthly" if from.day() == 1 => from.with_day(split + 1).unwrap(),
            "twice_monthly" => next_month(from)?,
            _ => return Err(bad("Choose a supported pay frequency.")),
        };
        let to = step(next, -1)?;
        let delay = target.map_or(after, |n| {
            (n - i64::from(to.weekday().number_from_monday()) - 1).rem_euclid(7) + 1
        });
        let planned = step(to, delay)?;
        let delta = match (planned.weekday(), text(v, "weekend")?) {
            (Weekday::Sat, "next") => 2,
            (Weekday::Sun, "next") => 1,
            (Weekday::Sat, "previous") => -1,
            (Weekday::Sun, "previous") => -2,
            _ => 0,
        };
        let payday = step(planned, delta)?;
        if payday < to {
            return Err(bad(
                "The weekend adjustment puts a pay date before period end. Increase the delay or choose the next weekday.",
            ));
        }
        dates.push(json!({"number":n,"cycle":cycle,"from":from,"to":to,"pay_date":payday,"adjusted":payday!=planned}));
        from = next;
    }
    Ok(dates)
}
fn selection(c: &Connection, d: &Value) -> ApiResult<Vec<Value>> {
    object(d, &["operation", "series_id", "number", "remaining"])?;
    let (id, part) = key(d)?;
    let rest = d["remaining"]
        .as_bool()
        .ok_or_else(|| bad("Choose one pay period or this and later periods."))?;
    let dates = calendar(c)?
        .into_iter()
        .filter(|r| {
            r["series_id"] == id
                && (r["number"] == part || rest && r["number"].as_i64().is_some_and(|n| n > part))
        })
        .collect::<Vec<_>>();
    if dates.first().is_none_or(|r| r["number"] != part) {
        return Err(conflict("This pay period is no longer available."));
    }
    Ok(dates)
}
fn preview(c: &Connection, d: &Value) -> ApiResult<Value> {
    choice(d, "operation", &["publish", "withdraw"])?;
    let withdrawing = d["operation"] == "withdraw";
    let dates = if withdrawing {
        selection(c, d)?
    } else {
        generate(d)?
    };
    let active = calendar(c)?;
    let cards = list(c, "time_periods")?;
    let mut matching = vec![];
    let mut overlaps = vec![];
    for part in &dates {
        let from = date(part, "from")?;
        let to = date(part, "to")?;
        if !withdrawing {
            for prior in &active {
                if hits(prior, from, to)? {
                    return Err(conflict(
                        "Dates overlap a published pay period. Review the calendar or withdraw unused dates first.",
                    ));
                }
            }
        }
        for card in cards
            .iter()
            .filter(|r| matches!(r["status"].as_str(), Some("approved" | "submitted")))
        {
            if !hits(card, from, to)? {
                continue;
            }
            let line = json!({"id":card["id"],"status":card["status"],"from":card["from"],"to":card["to"],"number":part["number"]});
            if part["from"] == card["from"] && part["to"] == card["to"] {
                matching.push(line);
            } else {
                overlaps.push(line);
            }
        }
    }
    let stamp = sha256_hex(&json!([&d, &dates, &matching, &overlaps]).to_string());
    Ok(
        json!({"dates":dates,"stamp":stamp,"matching":matching,"overlaps":overlaps,"operation":d["operation"],
        "blocked":withdrawing&&(!matching.is_empty()||!overlaps.is_empty())}),
    )
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(d): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    if actor()?.role != "admin" {
        return Err(forbidden());
    }
    let c = lock(&db)?;
    Ok(Json(preview(&c, &d)?))
}
async fn publish(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    if actor()?.role != "admin" {
        return Err(forbidden());
    }
    object(
        &v,
        &[
            "draft",
            "request_id",
            "stamp",
            "reason",
            "confirm",
            "acknowledge_cards",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let k = if v["draft"]["operation"] == "withdraw" {
        REMOVAL
    } else {
        SERIES
    };
    let (fp, prior) = signed_attempt(&tx, k, &v)?;
    if let Some(prior) = prior {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let view = preview(&tx, &v["draft"])?;
    if view["stamp"] != v["stamp"] {
        return Err(conflict(
            "The calendar or time cards changed. Review the current dates.",
        ));
    }
    if view["blocked"] == true {
        return Err(conflict(
            "A submitted or approved time card overlaps these dates. Keep the period in the calendar.",
        ));
    }
    if view["overlaps"] != json!([]) && v["acknowledge_cards"] != true {
        return Err(bad("Acknowledge the time cards with overlapping dates."));
    }
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Keep the reason within 500 characters."));
    }
    let out = create(
        &tx,
        k,
        json!({"draft":v["draft"],"dates":view["dates"],"reason":reason,
         "matching":view["matching"],"overlaps":view["overlaps"],"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
#[derive(Default)]
struct Review {
    active: bool,
    work: i64,
    leave: i64,
    shifts: i64,
    open: usize,
    pending: usize,
    entries: usize,
    cards: Vec<Value>,
    recent: Option<Value>,
}
impl Review {
    fn status(&self, ended: bool) -> &str {
        if self.cards.iter().any(|c| c["match"] != true) {
            return "other_dates";
        }
        if let Some(card) = self.cards.first() {
            return if card["status"] == "approved" {
                "approved"
            } else {
                "submitted"
            };
        }
        if self.open > 0 || self.pending > 0 {
            return "resolve";
        }
        if !ended {
            return "upcoming";
        }
        if self.entries == 0 {
            return if self.shifts > 0 { "missing" } else { "empty" };
        }
        if let Some(r) = &self.recent
            && r["status"] == "returned"
        {
            return "returned";
        }
        if let Some(r) = &self.recent
            && r["status"] == "reopened"
        {
            return "reopened";
        }
        "ready"
    }
}
fn team_view(c: &Connection, selected: &Value) -> ApiResult<Vec<Value>> {
    let mut people = BTreeMap::<i64, Review>::new();
    for member in crate::team::directory(c)? {
        if member["role"] != "read_only" {
            people.entry(integer(&member, "id")?).or_default().active = true;
        }
    }
    let start = date(selected, "from")?;
    let end = date(selected, "to")?;
    for kind in [
        "staff_shifts",
        "staff_leave",
        "time_changes",
        "time_entries",
        "time_periods",
    ] {
        for row in list(c, kind)? {
            let id = integer(&row, "staff_id")?;
            match kind {
                "staff_shifts" if row["status"] == "scheduled" && in_range(&row, start, end)? => {
                    people.entry(id).or_default().shifts += integer(&row, "duration_seconds")?;
                }
                "staff_leave" if hits(&row, start, end)? => {
                    if row["status"] == "requested" {
                        people.entry(id).or_default().pending += 1;
                    }
                    if row["status"] == "approved" {
                        let days = (date(&row, "to")?.min(end) - date(&row, "from")?.max(start))
                            .num_days()
                            + 1;
                        let report = people.entry(id).or_default();
                        report.leave += days * integer(&row, "paid_minutes_per_day")? * 60;
                        report.entries += 1;
                    }
                }
                "time_changes"
                    if row["status"] == "requested"
                        && (in_range(&row, start, end)?
                            || !row["proposed"].is_null()
                                && in_range(&row["proposed"], start, end)?) =>
                {
                    people.entry(id).or_default().pending += 1;
                }
                "time_entries" if row["status"] != "void" && in_range(&row, start, end)? => {
                    let report = people.entry(id).or_default();
                    if clock::running(&row) {
                        report.open += 1;
                    } else {
                        report.work += integer(&row, "paid_seconds")?;
                        report.entries += 1;
                    }
                }
                "time_periods" if hits(&row, start, end)? => {
                    let exact = row["from"] == selected["from"] && row["to"] == selected["to"];
                    let check = json!({"id":row["id"],"from":row["from"],"to":row["to"],"match":exact,"status":row["status"]});
                    if matches!(row["status"].as_str(), Some("approved" | "submitted")) {
                        people.entry(id).or_default().cards.push(check);
                    } else if exact {
                        people.entry(id).or_default().recent = Some(check);
                    }
                }
                _ => {}
            }
        }
    }
    let mut result = vec![];
    let ended = end <= Local::now().date_naive();
    for (id, item) in people {
        result.push(json!({"staff_id":id,"name":staff_name(c,id,false)?,"active":item.active,
          "scheduled_seconds":item.shifts,"work_seconds":item.work,"leave_seconds":item.leave,
          "open":item.open,"pending":item.pending,"status":item.status(ended),"cards":item.cards,"recent":item.recent}));
    }
    result.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(result)
}
async fn team(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    if actor()?.role != "admin" {
        return Err(forbidden());
    }
    object(&v, &["period"])?;
    let c = lock(&db)?;
    let calendar = calendar(&c)?;
    let today = Local::now().date_naive().to_string();
    let selected = if v["period"].is_null() {
        calendar
            .iter()
            .rfind(|v| v["from"].as_str().is_some_and(|d| d <= today.as_str()))
            .or_else(|| calendar.first())
    } else {
        Some(
            calendar
                .iter()
                .find(|d| *d == &v["period"])
                .ok_or_else(|| {
                    conflict("The selected pay period changed. Refresh the calendar.")
                })?,
        )
    };
    let members = selected
        .map(|period| team_view(&c, period))
        .transpose()?
        .unwrap_or_default();
    let mut history = vec![];
    for (k, action) in [(SERIES, "published"), (REMOVAL, "withdrew")] {
        for row in list(&c, k)? {
            let terms = row["dates"]
                .as_array()
                .ok_or_else(|| bad("Check the saved calendar"))?;
            history.push(json!({"id":row["id"],"dates":terms.len(),"from":terms.first().map(|x| &x["from"]),"to":terms.last().map(|x|&x["to"]),
           "who":row["recorded_by"]["name"],"action":action,"reason":row["reason"],"created_at":row["created_at"]}));
        }
    }
    history.sort_by_key(|r| std::cmp::Reverse(r["id"].as_i64()));
    Ok(Json(
        json!({"periods":calendar,"selected":selected,"team":members,"history":history}),
    ))
}
