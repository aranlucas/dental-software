//! Weekly resource calendars expanded on demand, without materialized database rows.
use super::*;
pub(crate) mod copy;
use axum::extract::Query;
use chrono::{Datelike, Duration, NaiveTime};
use serde::Deserialize;
use std::collections::HashSet;
pub(super) fn defaults(k: &str, v: &mut Value) {
    if k != "recurring_schedules" {
        return;
    }
    if let Some(object) = v.as_object_mut() {
        for(key,value)in json!({"kind":"working","status":"active","reason":"","interval_weeks":1,"excluded_dates":[]}).as_object().unwrap(){object.entry(key.clone()).or_insert(value.clone());}
    }
}
fn time(v: &Value, key: &str) -> ApiResult<NaiveTime> {
    let value = text(v, key)?;
    if value.len() != 5 {
        return Err(bad("Times must use HH:MM"));
    }
    NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| bad("Invalid local time"))
}
fn occurs(rule: &Value, day: NaiveDate, exclude: bool) -> ApiResult<bool> {
    let first = date(rule, "date_from")?;
    let last = date(rule, "date_to")?;
    if day < first || day > last {
        return Ok(false);
    }
    let anchor = first
        .checked_sub_signed(Duration::days(first.weekday().num_days_from_monday() as i64))
        .ok_or_else(|| bad("Date outside supported range"))?;
    let interval = integer(rule, "interval_weeks")?;
    if interval < 1 {
        return Err(bad("Invalid recurrence interval"));
    }
    let weekday = day.weekday().number_from_monday() as i64;
    let weekday_match = rule["weekdays"]
        .as_array()
        .is_some_and(|days| days.iter().any(|d| d.as_i64() == Some(weekday)));
    let week = (day - anchor).num_days() / 7;
    Ok(weekday_match
        && week % interval == 0
        && (!exclude
            || !rule["excluded_dates"]
                .as_array()
                .is_some_and(|dates| dates.iter().any(|d| d.as_str() == Some(&day.to_string())))))
}
pub(super) fn expand(rules: &[Value], from: NaiveDate, to: NaiveDate) -> ApiResult<Vec<Value>> {
    let mut result = Vec::new();
    for rule in rules {
        if rule["status"] != "active" {
            continue;
        }
        let first = from.max(date(rule, "date_from")?);
        let last = to.min(date(rule, "date_to")?);
        if first > last {
            continue;
        }
        for offset in 0..=(last - first).num_days() {
            let day = first + Duration::days(offset);
            if occurs(rule, day, true)? {
                if result.len() >= 10000 {
                    return Err(bad("Calendar exceeds 10,000 entries; narrow filters"));
                }
                result.push(json!({"source_kind":"recurring_schedules","source_id":rule["id"],"date":day.to_string(),"start":format!("{day}T{}",text(rule,"start_time")?),"end":format!("{day}T{}",text(rule,"end_time")?),"provider":rule["provider"],"operatory":rule["operatory"],"kind":rule["kind"],"reason":rule["reason"],"status":"active"}));
            }
        }
    }
    Ok(result)
}
fn fields(c: &Connection, v: &Value) -> ApiResult<()> {
    scheduling::catalog_for_status(
        c,
        "providers",
        text(v, "provider")?,
        v["status"] != "inactive",
    )?;
    scheduling::catalog_for_status(
        c,
        "operatories",
        text(v, "operatory")?,
        v["status"] != "inactive",
    )?;
    choice(v, "kind", &["working", "block"])?;
    choice(v, "status", &["active", "inactive"])?;
    optional_text(v, "reason")?;
    let first = date(v, "date_from")?;
    let last = date(v, "date_to")?;
    if last < first || (last - first).num_days() > 3659 {
        return Err(bad("Recurring date range must cover 1–3660 inclusive days"));
    }
    if time(v, "start_time")? >= time(v, "end_time")? {
        return Err(bad(
            "Recurring windows must end after start on the same day",
        ));
    }
    let interval = integer(v, "interval_weeks")?;
    if !(1..=12).contains(&interval) {
        return Err(bad("Interval must be 1–12 weeks"));
    }
    let days = v["weekdays"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 7)
        .ok_or_else(|| bad("Select 1–7 weekdays"))?;
    let mut seen = HashSet::new();
    for day in days {
        let day = day
            .as_i64()
            .filter(|n| (1..=7).contains(n))
            .ok_or_else(|| bad("Weekdays must be integers 1–7"))?;
        if !seen.insert(day) {
            return Err(bad("Duplicate weekday"));
        }
    }
    let exclusions = v["excluded_dates"]
        .as_array()
        .filter(|a| a.len() <= 366)
        .ok_or_else(|| bad("Excluded dates must be an array of at most 366"))?;
    let mut seen = HashSet::new();
    for value in exclusions {
        let s = value
            .as_str()
            .ok_or_else(|| bad("Excluded dates must be text"))?;
        let day =
            NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| bad("Invalid excluded date"))?;
        if s != day.to_string() || !seen.insert(day) || !occurs(v, day, false)? {
            return Err(bad("Exclusions must be unique dates on this recurrence"));
        }
    }
    if integer(v, "revision")? < 1 {
        return Err(bad("Revision must be positive"));
    }
    Ok(())
}
/// The first matching hours activate enforcement for both the room and
/// provider. Validate all initial pairs together to avoid an artificial gap
/// while a second room for the same provider is still being added.
pub(super) fn initial_hours(c: &Connection, mut rules: Vec<Value>) -> ApiResult<()> {
    let before = list(c, "recurring_schedules")?;
    if !before.is_empty() {
        return Err(conflict(
            "Working hours already exist. Refresh the setup guide.",
        ));
    }
    for rule in &mut rules {
        normalize(rule);
        defaults("recurring_schedules", rule);
        rule["revision"] = json!(1);
        fields(c, rule)?;
    }
    let dated = list(c, "schedules")?;
    scheduling::preserve_bookings(c, &dated, &before, &dated, &rules)?;
    for rule in rules {
        persist_new(c, "recurring_schedules", rule)?;
    }
    Ok(())
}
pub(super) fn validate(c: &Connection, v: &Value, id: i64) -> ApiResult<()> {
    fields(c, v)?;
    let before = list(c, "recurring_schedules")?;
    let mut after = before.clone();
    after.retain(|r| r["id"] != id);
    after.push(v.clone());
    let dated = list(c, "schedules")?;
    scheduling::preserve_bookings(c, &dated, &before, &dated, &after)
}
pub(super) async fn create(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    if !v.is_object() {
        return Err(bad("Expected object"));
    }
    defaults("recurring_schedules", &mut v);
    v["revision"] = json!(1);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let result = insert(&tx, "recurring_schedules", v)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
pub(super) async fn update(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut patch);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut rule = record(&tx, "recurring_schedules", id)?;
    if integer(&patch, "revision")? != integer(&rule, "revision")? {
        return Err(conflict("Recurring schedule changed; reload before saving"));
    }
    for key in [
        "provider",
        "operatory",
        "kind",
        "status",
        "reason",
        "date_from",
        "date_to",
        "weekdays",
        "interval_weeks",
        "start_time",
        "end_time",
        "excluded_dates",
    ] {
        if let Some(value) = patch.get(key) {
            rule[key] = value.clone();
        }
    }
    rule["revision"] = json!(
        integer(&rule, "revision")?
            .checked_add(1)
            .ok_or_else(|| bad("Revision limit reached"))?
    );
    validate(&tx, &rule, id)?;
    save(&tx, "recurring_schedules", id, &rule)?;
    audit(&tx, "update", "recurring_schedules", id)?;
    tx.commit()?;
    Ok(Json(rule))
}
#[derive(Deserialize)]
pub(super) struct CalendarQuery {
    pub date_from: String,
    pub date_to: String,
    pub provider: Option<String>,
    pub operatory: Option<String>,
}
pub(super) async fn calendar(
    State(db): State<Db>,
    Query(q): Query<CalendarQuery>,
) -> ApiResult<Json<Value>> {
    let from = NaiveDate::parse_from_str(&q.date_from, "%Y-%m-%d")
        .map_err(|_| bad("Invalid date_from"))?;
    let to =
        NaiveDate::parse_from_str(&q.date_to, "%Y-%m-%d").map_err(|_| bad("Invalid date_to"))?;
    if to < from || (to - from).num_days() > 30 {
        return Err(bad("Calendar range must cover 1–31 inclusive days"));
    }
    let c = lock(&db)?;
    let filter = |v: &Value| match (&q.provider, &q.operatory) {
        (Some(provider), Some(room)) if v["kind"] == "block" => {
            v["provider"] == *provider || v["operatory"] == *room
        }
        _ => {
            q.provider.as_ref().is_none_or(|p| v["provider"] == *p)
                && q.operatory.as_ref().is_none_or(|p| v["operatory"] == *p)
        }
    };
    let dated: Vec<_> = list(&c, "schedules")?.into_iter().filter(&filter).collect();
    let rules: Vec<_> = list(&c, "recurring_schedules")?
        .into_iter()
        .filter(&filter)
        .collect();
    let mut entries = scheduling::expanded(&dated, &rules, from, to)?;
    let mut rooms = std::collections::BTreeSet::new();
    if let Some(room) = &q.operatory {
        rooms.insert(room.clone());
    } else {
        for v in entries.iter().filter(|v| v["kind"] == "working") {
            rooms.insert(text(v, "operatory")?.to_string());
        }
        if q.provider.is_none() {
            for r in list(&c, "operatories")?
                .into_iter()
                .filter(|r| r["active"] == true)
            {
                rooms.insert(text(&r, "name")?.to_owned());
            }
            for r in list(&c, "appointments")?.into_iter().filter(active) {
                rooms.insert(text(&r, "operatory")?.to_owned());
            }
        }
    }
    let closures = scheduling::closures::Closures::load(&c)?;
    entries.extend(closures.bands(&rooms, from, to)?);
    entries.sort_by_key(|e| {
        (
            e["start"].as_str().unwrap_or("").to_string(),
            e["source_id"].as_i64().unwrap_or(0),
        )
    });
    Ok(Json(
        json!({"date_from":from.to_string(),"date_to":to.to_string(),"total_entries":entries.len(),"entries":entries}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn base() -> Value {
        json!({"provider":"Dr A","operatory":"Room 1","kind":"working","status":"active","reason":"Regular hours","date_from":"2026-01-07","date_to":"2026-01-25","weekdays":[1,3,7],"interval_weeks":2,"start_time":"09:00","end_time":"12:00","excluded_dates":[],"revision":1})
    }
    fn db() -> Db {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        Arc::new(Mutex::new(c))
    }
    #[test]
    fn expansion_uses_monday_anchor_alternate_weeks_and_inclusive_end() {
        let rule = base();
        let expanded = ok(expand(
            std::slice::from_ref(&rule),
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        ));
        let dates: Vec<_> = expanded
            .iter()
            .map(|e| e["date"].as_str().unwrap())
            .collect();
        assert_eq!(
            dates,
            vec![
                "2026-01-07",
                "2026-01-11",
                "2026-01-19",
                "2026-01-21",
                "2026-01-25"
            ]
        );
        let mut excluded = rule;
        excluded["excluded_dates"] = json!(["2026-01-11"]);
        assert_eq!(
            ok(expand(
                &[excluded],
                NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 1, 31).unwrap()
            ))
            .len(),
            4
        );
    }
    #[tokio::test]
    async fn malformed_rules_and_stale_revision_rejected() {
        let db = db();
        for (key, value) in [
            ("weekdays", json!([1, 1])),
            ("interval_weeks", json!(0)),
            ("excluded_dates", json!(["2026-01-12"])),
            ("excluded_dates", json!(["2026-1-7"])),
            ("end_time", json!("08:00")),
            ("start_time", json!("9:00")),
            ("date_to", json!("2040-01-01")),
        ] {
            let mut v = base();
            v[key] = value;
            assert!(
                create(State(db.clone()), HeaderMap::new(), Json(v))
                    .await
                    .is_err()
            );
        }
        let (_, Json(rule)) = ok(create(State(db.clone()), HeaderMap::new(), Json(base())).await);
        let id = rule["id"].as_i64().unwrap();
        let _ = ok(update(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"reason":"Updated"})),
        )
        .await);
        assert!(
            update(
                State(db),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"reason":"Stale"}))
            )
            .await
            .is_err()
        );
    }
    #[tokio::test]
    async fn appointments_protected_across_recurring_and_dated_replacements() {
        let db = db();
        let day = Local::now().date_naive() + Duration::days(365);
        let mut rule = base();
        rule["date_from"] = json!(day.to_string());
        rule["date_to"] = json!((day + Duration::days(30)).to_string());
        rule["weekdays"] = json!([1, 2, 3, 4, 5, 6, 7]);
        rule["interval_weeks"] = json!(1);
        let (_, Json(rule)) = ok(create(State(db.clone()), HeaderMap::new(), Json(rule)).await);
        let rid = rule["id"].as_i64().unwrap();
        let patient = {
            let c = ok(lock(&db));
            ok(insert(&c, "patients", json!({"name":"Test"})))
        };
        let booking = json!({"patient_id":patient["id"],"provider":"Dr A","operatory":"Room 1","start":format!("{day}T10:00"),"end":format!("{day}T10:30")});
        {
            let c = ok(lock(&db));
            ok(insert(&c, "appointments", booking));
        }
        for patch in [
            json!({"revision":1,"status":"inactive"}),
            json!({"revision":1,"end_time":"09:30"}),
            json!({"revision":1,"excluded_dates":[day.to_string()]}),
        ] {
            assert!(
                update(State(db.clone()), Path(rid), HeaderMap::new(), Json(patch))
                    .await
                    .is_err()
            );
        }
        let replacement = {
            let c = ok(lock(&db));
            assert!(insert(&c,"schedules",json!({"provider":"Dr A","operatory":"Other room","kind":"block","start":format!("{day}T10:00"),"end":format!("{day}T10:30")})).is_err());
            ok(insert(
                &c,
                "schedules",
                json!({"provider":"Dr A","operatory":"Room 1","start":format!("{day}T09:00"),"end":format!("{day}T12:00")}),
            ))
        };
        let _ = ok(update(
            State(db.clone()),
            Path(rid),
            HeaderMap::new(),
            Json(json!({"revision":1,"status":"inactive"})),
        )
        .await);
        let c = ok(lock(&db));
        let mut changed = replacement.clone();
        changed["status"] = json!("inactive");
        assert!(
            scheduling::validate(
                &c,
                "schedules",
                &changed,
                replacement["id"].as_i64().unwrap()
            )
            .is_err()
        );
    }
    #[tokio::test]
    async fn slots_and_booking_share_recurrence_and_holiday_blocks() {
        let db = db();
        let day = Local::now().date_naive() + Duration::days(366);
        let mut rule = base();
        rule["date_from"] = json!(day.to_string());
        rule["date_to"] = json!(day.to_string());
        rule["weekdays"] = json!([day.weekday().number_from_monday()]);
        rule["interval_weeks"] = json!(1);
        let _ = ok(create(State(db.clone()), HeaderMap::new(), Json(rule)).await);
        {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "schedules",
                json!({"provider":"Dr A","operatory":"Room 1","kind":"block","start":format!("{day}T10:00"),"end":format!("{day}T11:00")}),
            ));
        }
        let Json(slots) = ok(scheduling::slots(
            State(db.clone()),
            Query(scheduling::SlotQuery {
                date_from: day.to_string(),
                date_to: day.to_string(),
                provider: "Dr A".into(),
                secondary_provider: None,
                is_hygiene: None,
                pattern: None,
                pattern_secondary: None,
                operatory: "Room 1".into(),
                patient_id: None,
                duration_minutes: 30,
                step_minutes: Some(30),
                offset: None,
                limit: None,
            }),
        )
        .await);
        assert_eq!(slots["total"], 4);
        {
            let c = ok(lock(&db));
            for slot in slots["slots"].as_array().unwrap() {
                assert!(scheduling::validate_appointment(&c, slot).is_ok());
            }
            let after = day + Duration::days(1);
            assert!(scheduling::validate_appointment(&c,&json!({"provider":"Dr A","operatory":"Room 1","start":format!("{after}T09:00"),"end":format!("{after}T09:30")})).is_err());
        }
        let Json(calendar) = ok(calendar(
            State(db),
            Query(CalendarQuery {
                date_from: day.to_string(),
                date_to: day.to_string(),
                provider: None,
                operatory: None,
            }),
        )
        .await);
        assert_eq!(calendar["total_entries"], 2);
    }
    #[test]
    fn recurrence_crosses_year_and_leap_day_correctly() {
        let mut rule = base();
        rule["date_from"] = json!("2027-12-31");
        rule["date_to"] = json!("2028-03-01");
        rule["weekdays"] = json!([1, 2, 3, 4, 5, 6, 7]);
        rule["interval_weeks"] = json!(1);
        let entries = ok(expand(
            &[rule],
            NaiveDate::from_ymd_opt(2028, 2, 28).unwrap(),
            NaiveDate::from_ymd_opt(2028, 3, 1).unwrap(),
        ));
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[1]["date"], "2028-02-29");
    }
    #[tokio::test]
    async fn calendar_includes_resource_wide_blocks_but_not_other_working_rooms() {
        let db = db();
        {
            let c = ok(lock(&db));
            for (provider, room, kind) in [
                ("Dr A", "Room 1", "working"),
                ("Dr A", "Room 2", "working"),
                ("Dr A", "Room 2", "block"),
                ("Dr B", "Room 1", "block"),
            ] {
                ok(insert(
                    &c,
                    "schedules",
                    json!({"provider":provider,"operatory":room,"kind":kind,"start":"2099-01-01T09:00","end":"2099-01-01T10:00"}),
                ));
            }
        }
        let Json(result) = ok(calendar(
            State(db),
            Query(CalendarQuery {
                date_from: "2099-01-01".into(),
                date_to: "2099-01-01".into(),
                provider: Some("Dr A".into()),
                operatory: Some("Room 1".into()),
            }),
        )
        .await);
        assert_eq!(result["total_entries"], 3);
        assert_eq!(
            result["entries"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["kind"] == "block")
                .count(),
            2
        );
    }
    #[tokio::test]
    async fn inactive_catalog_allows_retiring_rules_and_dated_windows() {
        let db = db();
        let (provider, dated) = {
            let c = ok(lock(&db));
            let p = ok(insert(
                &c,
                "providers",
                json!({"name":"Dr A","abbreviation":"A"}),
            ));
            let dated = ok(insert(
                &c,
                "schedules",
                json!({"provider":"Dr A","operatory":"Room 1","start":"2099-01-01T09:00","end":"2099-01-01T10:00"}),
            ));
            (p, dated)
        };
        let (_, Json(rule)) = ok(create(State(db.clone()), HeaderMap::new(), Json(base())).await);
        {
            let c = ok(lock(&db));
            let mut p = provider.clone();
            p["active"] = json!(false);
            ok(save(&c, "providers", p["id"].as_i64().unwrap(), &p));
            let mut d = dated.clone();
            d["status"] = json!("inactive");
            assert!(scheduling::validate(&c, "schedules", &d, d["id"].as_i64().unwrap()).is_ok());
        }
        assert!(
            update(
                State(db),
                Path(rule["id"].as_i64().unwrap()),
                HeaderMap::new(),
                Json(json!({"revision":1,"status":"inactive"}))
            )
            .await
            .is_ok()
        );
    }
    #[tokio::test]
    async fn first_calendar_cannot_invalidate_preexisting_unrestricted_booking() {
        let db = db();
        let day = Local::now().date_naive() + Duration::days(365);
        {
            let c = ok(lock(&db));
            let p = ok(insert(&c, "patients", json!({"name":"Legacy booking"})));
            ok(insert(
                &c,
                "appointments",
                json!({"patient_id":p["id"],"provider":"Dr A","operatory":"Room 1","start":format!("{day}T10:00"),"end":format!("{day}T10:30")}),
            ));
            assert!(insert(&c,"schedules",json!({"provider":"Dr A","operatory":"Room 1","start":format!("{day}T08:00"),"end":format!("{day}T09:00")})).is_err());
        }
        let mut rule = base();
        rule["date_from"] = json!(day.to_string());
        rule["date_to"] = json!(day.to_string());
        rule["weekdays"] = json!([day.weekday().number_from_monday()]);
        rule["end_time"] = json!("09:30");
        assert!(
            create(State(db), HeaderMap::new(), Json(rule))
                .await
                .is_err()
        );
    }
}
