//! Independent catalog and availability rules; not a vendor scheduling algorithm.
use super::*;
use axum::extract::Query;
use chrono::{Duration, NaiveTime};
use serde::Deserialize;
pub(crate) mod closures;
pub(crate) mod compare;
pub(crate) mod locations;
pub(crate) mod travel;

pub(super) fn defaults(k: &str, v: &mut Value) {
    let fields = match k {
        "providers" => json!({"active":true}),
        "operatories" => {
            json!({"active":true,"provider":"","secondary_provider":"","is_hygiene":false})
        }
        "appointments" | "appointment_queue" => {
            json!({"secondary_provider":"","is_hygiene":false,"is_mirrored":false,"pattern":"","pattern_secondary":"","time_locked":true})
        }
        "schedules" => json!({"kind":"working","status":"active","reason":""}),
        _ => json!({}),
    };
    if let Some(object) = v.as_object_mut() {
        for (key, value) in fields.as_object().unwrap() {
            object.entry(key.clone()).or_insert(value.clone());
        }
    }
}
fn canonical(s: &str) -> String {
    s.trim().to_lowercase()
}
pub(super) fn has_provider(v: &Value, provider: &str) -> bool {
    !provider.is_empty()
        && ["provider", "secondary_provider"]
            .iter()
            .any(|key| v[*key].as_str() == Some(provider))
}
pub(super) fn shares_provider(a: &Value, b: &Value) -> bool {
    ["provider", "secondary_provider"]
        .iter()
        .filter_map(|key| a[*key].as_str())
        .any(|provider| has_provider(b, provider))
}
pub(crate) fn treating_provider(v: &Value) -> &str {
    if v["is_hygiene"] == true
        && let Some(provider) = v["secondary_provider"].as_str().filter(|p| !p.is_empty())
    {
        return provider;
    }
    v["provider"].as_str().unwrap_or("")
}
fn visiting_provider(v: &Value) -> Option<&str> {
    if v["is_hygiene"] == true && treating_provider(v) != v["provider"].as_str().unwrap_or("") {
        v["provider"].as_str().filter(|p| !p.is_empty())
    } else {
        v["secondary_provider"].as_str().filter(|p| !p.is_empty())
    }
}
// Empty patterns preserve reservations made before provider-time editing existed.
// Explicit patterns are five-minute treating-role segments, not provider-ID slots.
pub(super) fn validate_patterns(v: &Value, duration_minutes: i64) -> ApiResult<()> {
    procedure_timing::validate_lock(v)?;
    for key in ["pattern", "pattern_secondary"] {
        let pattern = match v.get(key) {
            None => "",
            Some(value) => value
                .as_str()
                .ok_or_else(|| bad("Provider time must be text"))?,
        };
        if pattern.is_empty() {
            continue;
        }
        if !(5..=1440).contains(&duration_minutes)
            || duration_minutes % 5 != 0
            || pattern.len() != (duration_minutes / 5) as usize
            || !pattern.bytes().all(|symbol| matches!(symbol, b'X' | b'/'))
        {
            return Err(bad(
                "Provider time requires one X or / per five minutes of the visit",
            ));
        }
        if key == "pattern_secondary"
            && v["secondary_provider"]
                .as_str()
                .is_none_or(|p| p.is_empty())
        {
            return Err(bad("Second-provider time requires a second provider"));
        }
    }
    Ok(())
}
pub(crate) fn provider_segments(
    v: &Value,
    provider: &str,
) -> ApiResult<Vec<(NaiveDateTime, NaiveDateTime)>> {
    if !has_provider(v, provider) {
        return Ok(Vec::new());
    }
    let start = timestamp(v, "start")?;
    let end = timestamp(v, "end")?;
    validate_visit_patterns(v, start, end)?;
    let key = if provider == treating_provider(v) {
        "pattern"
    } else {
        "pattern_secondary"
    };
    let pattern = v[key].as_str().unwrap_or("");
    if pattern.is_empty() {
        return Ok(vec![(start, end)]);
    }
    let mut segments = Vec::new();
    let mut beginning = None;
    for (index, symbol) in pattern.bytes().chain(std::iter::once(b'/')).enumerate() {
        if symbol == b'X' {
            beginning.get_or_insert(index);
        } else if let Some(first) = beginning.take() {
            segments.push((
                start + Duration::minutes(first as i64 * 5),
                start + Duration::minutes(index as i64 * 5),
            ));
        }
    }
    Ok(segments)
}
fn validate_visit_patterns(v: &Value, start: NaiveDateTime, end: NaiveDateTime) -> ApiResult<()> {
    let duration = end - start;
    validate_patterns(v, duration.num_minutes())?;
    if duration != Duration::minutes(duration.num_minutes())
        && ["pattern", "pattern_secondary"]
            .iter()
            .any(|key| v[*key].as_str().is_some_and(|p| !p.is_empty()))
    {
        return Err(bad(
            "Provider-time patterns require an exact five-minute duration without leftover seconds",
        ));
    }
    Ok(())
}
pub(super) fn providers_overlap(a: &Value, b: &Value) -> ApiResult<bool> {
    if !shares_provider(a, b) {
        return Ok(false);
    }
    for key in ["provider", "secondary_provider"] {
        let Some(provider) = a[key].as_str().filter(|p| !p.is_empty()) else {
            continue;
        };
        if !has_provider(b, provider) {
            continue;
        }
        let left = provider_segments(a, provider)?;
        let right = provider_segments(b, provider)?;
        let (mut i, mut j) = (0, 0);
        while i < left.len() && j < right.len() {
            if overlap(left[i].0, left[i].1, right[j].0, right[j].1) {
                return Ok(true);
            }
            if left[i].1 <= right[j].1 {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    Ok(false)
}
fn covers_segments(
    required: &[(NaiveDateTime, NaiveDateTime)],
    mut windows: Vec<(NaiveDateTime, NaiveDateTime)>,
) -> bool {
    windows.sort_unstable();
    required.iter().all(|&(start, end)| {
        let mut covered_until = start;
        for &(a, b) in &windows {
            if a > covered_until {
                break;
            }
            if b > covered_until {
                covered_until = b;
            }
            if covered_until >= end {
                return true;
            }
        }
        false
    })
}
pub(super) fn validate_secondary(c: &Connection, v: &Value, require_active: bool) -> ApiResult<()> {
    let secondary = match v.get("secondary_provider") {
        None => "",
        Some(value) => value
            .as_str()
            .ok_or_else(|| bad("Secondary provider must be text"))?,
    };
    if secondary.len() > 500 {
        return Err(bad("Secondary provider is too long"));
    }
    for key in ["is_hygiene", "is_mirrored"] {
        if v.get(key).is_some_and(|value| !value.is_boolean()) {
            return Err(bad(&format!("{key} must be boolean")));
        }
    }
    if !secondary.is_empty() {
        if v["provider"].as_str() == Some(secondary) {
            return Err(bad("Choose different providers for a shared visit"));
        }
        catalog_for_status(c, "providers", secondary, require_active)?;
    } else if v["is_mirrored"] == true {
        return Err(bad("Mirroring requires a second provider"));
    }
    Ok(())
}
pub(super) fn catalog(c: &Connection, k: &str, name: &str) -> ApiResult<()> {
    catalog_for_status(c, k, name, true)
}
pub(super) fn catalog_for_status(
    c: &Connection,
    k: &str,
    name: &str,
    require_active: bool,
) -> ApiResult<()> {
    let rows = list(c, k)?;
    if rows.is_empty() {
        return Ok(());
    }
    if rows
        .iter()
        .any(|r| r["name"].as_str() == Some(name) && (!require_active || r["active"] == true))
    {
        Ok(())
    } else {
        Err(bad("Select an exact active provider and operatory name"))
    }
}
fn overlap(a: NaiveDateTime, b: NaiveDateTime, c: NaiveDateTime, d: NaiveDateTime) -> bool {
    a < d && b > c
}
pub(super) fn expanded(
    dated: &[Value],
    rules: &[Value],
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<Value>> {
    let mut entries = recurring::expand(rules, from, to)?;
    for row in dated {
        if row["status"] != "active" {
            continue;
        }
        let start = timestamp(row, "start")?;
        let end = timestamp(row, "end")?;
        if start.date() > to
            || end.date() < from
            || (end.date() == from && end.time() == NaiveTime::MIN)
        {
            continue;
        }
        let mut entry = row.clone();
        entry["source_kind"] = json!("schedules");
        entry["source_id"] = row["id"].clone();
        entry["date"] = json!(start.date().to_string());
        entries.push(entry);
        if entries.len() > 10000 {
            return Err(bad("Calendar exceeds 10,000 entries; narrow filters"));
        }
    }
    Ok(entries)
}
fn relevant_windows(
    v: &Value,
    dated: &[Value],
    rules: &[Value],
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<Value>> {
    let relevant = |r: &&Value| {
        r["provider"].as_str().is_some_and(|p| has_provider(v, p))
            || r["operatory"] == v["operatory"]
    };
    let dated: Vec<_> = dated.iter().filter(relevant).cloned().collect();
    let rules: Vec<_> = rules.iter().filter(relevant).cloned().collect();
    expanded(&dated, &rules, from, to)
}
// A block removes time only where it intersects a booking. Requiring
// positive working-hour coverage starts with the first active working window.
// A stand-alone holiday block must not close every other day of the calendar.
fn configured(v: &Value, dated: &[Value], rules: &[Value]) -> bool {
    let requires_provider = v["pattern"]
        .as_str()
        .is_none_or(|p| p.is_empty() || p.contains('X'));
    dated.iter().chain(rules).any(|s| {
        s["status"] == "active"
            && s["kind"] == "working"
            && ((requires_provider && s["provider"] == treating_provider(v))
                || s["operatory"] == v["operatory"])
    })
}
fn secondary_configured(v: &Value, dated: &[Value], rules: &[Value]) -> bool {
    visiting_provider(v).is_some_and(|provider| {
        !provider.is_empty()
            && dated.iter().chain(rules).any(|s| {
                s["status"] == "active" && s["kind"] == "working" && s["provider"] == provider
            })
    })
}
// A visiting provider needs working time for occupied segments, not another room.
fn secondary_coverage(v: &Value, windows: &[Value], links: &[Value]) -> ApiResult<(bool, bool)> {
    let Some(provider) = visiting_provider(v) else {
        return Ok((false, false));
    };
    let segments = provider_segments(v, provider)?;
    let mut working = Vec::new();
    let mut blocked = false;
    for s in windows {
        if s["status"] != "active" || s["provider"] != provider {
            continue;
        }
        let a = timestamp(s, "start")?;
        let b = timestamp(s, "end")?;
        if s["kind"] == "working" {
            locations::add_working(&mut working, v, s, a, b, links)?;
        }
        blocked |= s["kind"] == "block"
            && segments
                .iter()
                .any(|&(start, end)| overlap(start, end, a, b));
    }
    Ok((covers_segments(&segments, working), blocked))
}
fn coverage(v: &Value, windows: &[Value]) -> ApiResult<(bool, bool)> {
    let start = timestamp(v, "start")?;
    let end = timestamp(v, "end")?;
    let provider = treating_provider(v);
    let segments = provider_segments(v, provider)?;
    let mut provider_working = Vec::new();
    let mut room_working = Vec::new();
    let mut blocked = false;
    for s in windows {
        if s["status"] != "active" {
            continue;
        }
        let a = timestamp(s, "start")?;
        let b = timestamp(s, "end")?;
        if s["kind"] == "working" && s["operatory"] == v["operatory"] {
            room_working.push((a, b));
            if s["provider"] == provider {
                provider_working.push((a, b));
            }
        }
        if s["kind"] == "block"
            && ((s["operatory"] == v["operatory"] && overlap(start, end, a, b))
                || (s["provider"] == provider
                    && segments.iter().any(|&(x, y)| overlap(x, y, a, b))))
        {
            blocked = true;
        }
    }
    Ok((
        covers_segments(&[(start, end)], room_working)
            && covers_segments(&segments, provider_working),
        blocked,
    ))
}
fn available(
    v: &Value,
    windows: &[Value],
    has_config: bool,
    secondary_has_config: bool,
    links: &[Value],
) -> ApiResult<()> {
    let (working, blocked) = coverage(v, windows)?;
    if blocked {
        return Err(conflict("Appointment overlaps a provider or room block"));
    }
    if has_config && !working {
        return Err(conflict("Appointment is outside a matching working window"));
    }
    let (secondary_working, secondary_blocked) = secondary_coverage(v, windows, links)?;
    if secondary_blocked {
        return Err(conflict("Appointment overlaps the second provider's block"));
    }
    if secondary_has_config && !secondary_working {
        return Err(conflict(
            "Appointment is outside the second provider's working hours at this office",
        ));
    }
    Ok(())
}
pub(super) fn preserve_bookings(
    c: &Connection,
    before_dated: &[Value],
    before_rules: &[Value],
    after_dated: &[Value],
    after_rules: &[Value],
) -> ApiResult<()> {
    let links = list(c, "room_placements")?;
    for appointment in list(c, "appointments")?
        .into_iter()
        .chain(openings::reservations(c)?)
    {
        if !matches!(
            appointment["status"].as_str(),
            Some("scheduled" | "confirmed" | "arrived" | "seated")
        ) || timestamp(&appointment, "end")? <= Local::now().naive_local()
        {
            continue;
        }
        let from = timestamp(&appointment, "start")?.date();
        let to = timestamp(&appointment, "end")?.date();
        let old = relevant_windows(&appointment, before_dated, before_rules, from, to)?;
        let new = relevant_windows(&appointment, after_dated, after_rules, from, to)?;
        let (was, previously_blocked) = coverage(&appointment, &old)?;
        let (now, blocked) = coverage(&appointment, &new)?;
        let (secondary_was, _) = secondary_coverage(&appointment, &old, &links)?;
        let (secondary_now, secondary_blocked) = secondary_coverage(&appointment, &new, &links)?;
        let previously_available = !previously_blocked
            && available(
                &appointment,
                &old,
                configured(&appointment, before_dated, before_rules),
                secondary_configured(&appointment, before_dated, before_rules),
                &links,
            )
            .is_ok();
        let now_available = !blocked
            && available(
                &appointment,
                &new,
                configured(&appointment, after_dated, after_rules),
                secondary_configured(&appointment, after_dated, after_rules),
                &links,
            )
            .is_ok();
        if (was && !now)
            || (secondary_was && !secondary_now)
            || blocked
            || secondary_blocked
            || (previously_available && !now_available)
        {
            return Err(conflict(
                "Schedule change would invalidate an existing appointment",
            ));
        }
    }
    Ok(())
}
pub(super) fn validate_appointment(c: &Connection, v: &Value) -> ApiResult<()> {
    let start = timestamp(v, "start")?;
    let end = timestamp(v, "end")?;
    if start >= end || end - start > Duration::hours(24) {
        return Err(bad(
            "Appointment must last more than zero and at most 24 hours",
        ));
    }
    validate_visit_patterns(v, start, end)?;
    validate_secondary(c, v, active(v) && v["status"] != "completed")?;
    if !active(v) || v["status"] == "completed" {
        return Ok(());
    }
    catalog(c, "providers", text(v, "provider")?)?;
    catalog(c, "operatories", text(v, "operatory")?)?;
    let dated = list(c, "schedules")?;
    let rules = list(c, "recurring_schedules")?;
    let windows = relevant_windows(v, &dated, &rules, start.date(), end.date())?;
    available(
        v,
        &windows,
        configured(v, &dated, &rules),
        secondary_configured(v, &dated, &rules),
        &list(c, "room_placements")?,
    )
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value, id: i64) -> ApiResult<()> {
    match k {
        "providers" | "operatories" => {
            let name = text(v, "name")?;
            if v["active"].as_bool().is_none() {
                return Err(bad("Active must be boolean"));
            }
            if k == "providers" {
                text(v, "abbreviation")?;
            } else {
                for key in ["provider", "secondary_provider"] {
                    optional_text(v, key)?;
                    if let Some(provider) = v[key].as_str().filter(|p| !p.is_empty()) {
                        catalog_for_status(c, "providers", provider, v["active"] == true)?;
                    }
                }
                if !v["is_hygiene"].is_boolean() {
                    return Err(bad("is_hygiene must be boolean"));
                }
            }
            if list(c, k)?.iter().any(|r| {
                r["id"] != id
                    && r["name"]
                        .as_str()
                        .is_some_and(|other| canonical(other) == canonical(name))
            }) {
                return Err(conflict("Catalog name already exists"));
            }
            if id > 0 {
                let old = record(c, k, id)?;
                if (old["name"] != v["name"] || v["active"] == false)
                    && openings::reservations(c)?.iter().any(|slot| {
                        if k == "providers" {
                            has_provider(slot, old["name"].as_str().unwrap_or_default())
                        } else {
                            slot["operatory"] == old["name"]
                        }
                    })
                {
                    return Err(conflict(
                        "Release the held times before changing this resource.",
                    ));
                }
                if old["name"] != v["name"] {
                    let field = if k == "providers" {
                        "provider"
                    } else {
                        "operatory"
                    };
                    for collection in [
                        "appointments",
                        "schedules",
                        "recurring_schedules",
                        "procedures",
                        "ledger",
                        "appointment_queue",
                        "operatories",
                    ] {
                        if list(c, collection)?.iter().any(|r| {
                            r[field] == old["name"]
                                || (k == "providers" && r["secondary_provider"] == old["name"])
                        }) {
                            return Err(conflict("Referenced catalog names cannot be renamed"));
                        }
                    }
                }
            }
        }
        "schedules" => {
            catalog_for_status(
                c,
                "providers",
                text(v, "provider")?,
                v["status"] != "inactive",
            )?;
            catalog_for_status(
                c,
                "operatories",
                text(v, "operatory")?,
                v["status"] != "inactive",
            )?;
            choice(v, "kind", &["working", "block"])?;
            choice(v, "status", &["active", "inactive"])?;
            optional_text(v, "reason")?;
            let start = timestamp(v, "start")?;
            let end = timestamp(v, "end")?;
            if start >= end || end - start > Duration::hours(24) {
                return Err(bad(
                    "Schedule must last more than zero and at most 24 hours",
                ));
            }
            let previous = list(c, k)?;
            let mut schedules = previous.clone();
            schedules.retain(|s| s["id"] != id);
            schedules.push(v.clone());
            let rules = list(c, "recurring_schedules")?;
            preserve_bookings(c, &previous, &rules, &schedules, &rules)?;
        }
        _ => return Err(bad("Unknown scheduling collection")),
    }
    Ok(())
}
#[derive(Deserialize)]
pub(super) struct SlotQuery {
    pub date_from: String,
    pub date_to: String,
    pub provider: String,
    pub secondary_provider: Option<String>,
    pub is_hygiene: Option<bool>,
    pub pattern: Option<String>,
    pub pattern_secondary: Option<String>,
    pub operatory: String,
    pub patient_id: Option<i64>,
    pub duration_minutes: i64,
    pub step_minutes: Option<i64>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}
pub(super) async fn slots(
    State(db): State<Db>,
    Query(q): Query<SlotQuery>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    find_slots(&c, q).map(Json)
}
pub(super) fn find_slots(c: &Connection, q: SlotQuery) -> ApiResult<Value> {
    let from = NaiveDate::parse_from_str(&q.date_from, "%Y-%m-%d")
        .map_err(|_| bad("Invalid date_from"))?;
    let to =
        NaiveDate::parse_from_str(&q.date_to, "%Y-%m-%d").map_err(|_| bad("Invalid date_to"))?;
    if to < from || (to - from).num_days() > 13 {
        return Err(bad("Search must cover 1–14 inclusive days"));
    }
    let step = q.step_minutes.unwrap_or(15);
    let limit = q.limit.unwrap_or(100);
    let offset = q.offset.unwrap_or(0);
    if !(5..=1440).contains(&q.duration_minutes)
        || !(5..=60).contains(&step)
        || !(1..=200).contains(&limit)
    {
        return Err(bad("Invalid duration, step, or limit"));
    }
    if q.provider.trim().is_empty() || q.operatory.trim().is_empty() {
        return Err(bad("Provider and operatory required"));
    }
    catalog(c, "providers", &q.provider)?;
    catalog(c, "operatories", &q.operatory)?;
    let secondary = q.secondary_provider.as_deref().unwrap_or("").trim();
    let resources = json!({"provider":q.provider,"secondary_provider":secondary,"is_hygiene":q.is_hygiene.unwrap_or(false),"operatory":q.operatory,"pattern":q.pattern.as_deref().unwrap_or(""),"pattern_secondary":q.pattern_secondary.as_deref().unwrap_or("")});
    validate_secondary(c, &resources, true)?;
    validate_patterns(&resources, q.duration_minutes)?;
    if let Some(id) = q.patient_id {
        record(c, "patients", id)?;
    }
    let dated = list(c, "schedules")?;
    let rules = list(c, "recurring_schedules")?;
    let schedules = relevant_windows(
        &resources,
        &dated,
        &rules,
        from,
        to.checked_add_signed(Duration::days(1))
            .ok_or_else(|| bad("Date outside supported range"))?,
    )?;
    let links = list(c, "room_placements")?;
    let travel = travel::Plan::load(c)?;
    let closures = closures::Closures::load(c)?;
    let mut appointments = list(c, "appointments")?;
    appointments.extend(openings::reservations(c)?);
    let search_start = from.and_time(NaiveTime::MIN);
    let search_end = to
        .and_time(NaiveTime::MIN)
        .checked_add_signed(Duration::days(1) + Duration::minutes(q.duration_minutes))
        .ok_or_else(|| bad("Date outside supported range"))?;
    let mut bookings = Vec::new();
    for appointment in &appointments {
        if !active(appointment)
            || !(shares_provider(appointment, &resources)
                || appointment["operatory"] == q.operatory
                || q.patient_id
                    .is_some_and(|id| appointment["patient_id"] == id))
        {
            continue;
        }
        let start = timestamp(appointment, "start")?;
        let end = timestamp(appointment, "end")?;
        if travel.near(search_start, search_end, start, end) {
            bookings.push((appointment, start, end));
        }
    }
    let mut found = Vec::new();
    for day_offset in 0..=(to - from).num_days() {
        let day = from + Duration::days(day_offset);
        let mut start = day.and_time(NaiveTime::MIN);
        let day_end = start + Duration::days(1);
        while start < day_end {
            let end = start + Duration::minutes(q.duration_minutes);
            let mut candidate = resources.clone();
            candidate["start"] = json!(start.format("%Y-%m-%dT%H:%M").to_string());
            candidate["end"] = json!(end.format("%Y-%m-%dT%H:%M").to_string());
            if !closures.covers(&q.operatory, start, end)?
                && available(
                    &candidate,
                    &schedules,
                    true,
                    secondary_configured(&candidate, &dated, &rules),
                    &links,
                )
                .is_ok()
            {
                let mut occupied = false;
                for &(appointment, booked_start, booked_end) in &bookings {
                    if travel.missing(appointment, &candidate)?.is_some()
                        || overlap(start, end, booked_start, booked_end)
                            && (providers_overlap(appointment, &candidate)?
                                || appointment["operatory"] == q.operatory
                                || q.patient_id
                                    .is_some_and(|id| appointment["patient_id"] == id))
                    {
                        occupied = true;
                        break;
                    }
                }
                if !occupied {
                    found.push(candidate);
                }
            }
            start += Duration::minutes(step);
        }
    }
    let total = found.len();
    let slots: Vec<_> = found.into_iter().skip(offset).take(limit).collect();
    Ok(json!({"slots":slots,"total":total,"offset":offset,"limit":limit}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(value: ApiResult<T>) -> T {
        value.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn setup() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        ok(insert(
            &c,
            "providers",
            json!({"name":"Dr A","abbreviation":"A"}),
        ));
        ok(insert(&c, "operatories", json!({"name":"Room 1"})));
        c
    }
    fn schedule(c: &Connection, kind: &str, start: &str, end: &str) -> Value {
        ok(insert(
            c,
            "schedules",
            json!({"provider":"Dr A","operatory":"Room 1","start":start,"end":end,"kind":kind}),
        ))
    }
    fn query() -> SlotQuery {
        SlotQuery {
            date_from: "2099-01-01".into(),
            date_to: "2099-01-01".into(),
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
        }
    }
    #[tokio::test]
    async fn slots_obey_blocks_booking_boundaries_and_closed_days() {
        let c = setup();
        schedule(&c, "working", "2099-01-01T09:00", "2099-01-01T12:00");
        schedule(&c, "block", "2099-01-01T10:00", "2099-01-01T10:30");
        let p = ok(insert(&c, "patients", json!({"name":"Test"})));
        ok(insert(
            &c,
            "appointments",
            json!({"patient_id":p["id"],"provider":"Dr A","operatory":"Room 1","start":"2099-01-01T09:00","end":"2099-01-01T09:30"}),
        ));
        let db = Arc::new(Mutex::new(c));
        let Json(result) = ok(slots(State(db.clone()), Query(query())).await);
        assert_eq!(result["total"], 4);
        assert_eq!(result["slots"][0]["start"], "2099-01-01T09:30");
        assert_eq!(result["slots"][1]["start"], "2099-01-01T10:30");
        {
            let c = ok(lock(&db));
            for slot in result["slots"].as_array().unwrap() {
                assert!(validate_appointment(&c, slot).is_ok());
            }
        }
        let mut q = query();
        q.date_from = "2099-01-02".into();
        q.date_to = "2099-01-02".into();
        assert_eq!(ok(slots(State(db), Query(q)).await).0["total"], 0);
    }
    #[test]
    fn outside_hours_and_shift_edits_reject_invalid_bookings() {
        let c = setup();
        let shift = schedule(&c, "working", "2099-01-01T09:00", "2099-01-01T12:00");
        let p = ok(insert(&c, "patients", json!({"name":"Test"})));
        let mut appointment = json!({"patient_id":p["id"],"provider":"Dr A","operatory":"Room 1","start":"2099-01-01T08:30","end":"2099-01-01T09:30"});
        assert!(insert(&c, "appointments", appointment.clone()).is_err());
        appointment["start"] = json!("2099-01-01T09:00");
        ok(insert(&c, "appointments", appointment));
        let mut changed = shift.clone();
        changed["start"] = json!("2099-01-01T10:00");
        assert!(validate(&c, "schedules", &changed, shift["id"].as_i64().unwrap()).is_err());
        changed = shift.clone();
        changed["status"] = json!("inactive");
        assert!(validate(&c, "schedules", &changed, shift["id"].as_i64().unwrap()).is_err());
        assert!(validate(&c, "schedules", &shift, shift["id"].as_i64().unwrap()).is_ok());
    }
    #[test]
    fn catalog_names_unique_and_referenced_names_immutable() {
        let c = setup();
        assert!(insert(&c, "providers", json!({"name":" dr a ","abbreviation":"B"})).is_err());
        schedule(&c, "working", "2099-01-01T09:00", "2099-01-01T12:00");
        let mut provider = ok(list(&c, "providers"))[0].clone();
        let id = provider["id"].as_i64().unwrap();
        provider["name"] = json!("Dr B");
        assert!(validate(&c, "providers", &provider, id).is_err());
    }
    #[tokio::test]
    async fn malformed_search_bounds_rejected() {
        let db = Arc::new(Mutex::new(setup()));
        let mut q = query();
        q.date_to = "2099-02-01".into();
        assert!(slots(State(db.clone()), Query(q)).await.is_err());
        let mut q = query();
        q.step_minutes = Some(0);
        assert!(slots(State(db.clone()), Query(q)).await.is_err());
        let mut q = query();
        q.limit = Some(201);
        assert!(slots(State(db), Query(q)).await.is_err());
    }

    fn shared_setup() -> Connection {
        let c = setup();
        for name in ["Hyg B", "Dr C"] {
            ok(insert(
                &c,
                "providers",
                json!({"name":name,"abbreviation":name}),
            ));
        }
        for (name, dentist, hygienist, hygiene) in
            [("Room 2", "", "Hyg B", true), ("Room 3", "Dr C", "", false)]
        {
            ok(insert(
                &c,
                "operatories",
                json!({"name":name,"provider":dentist,"secondary_provider":hygienist,"is_hygiene":hygiene}),
            ));
        }
        c
    }
    fn shared_visit(patient: &Value, provider: &str, secondary: &str, room: &str) -> Value {
        json!({"patient_id":patient["id"],"provider":provider,"secondary_provider":secondary,"operatory":room,"start":"2099-01-01T10:00","end":"2099-01-01T11:00"})
    }
    #[test]
    fn shared_visits_reserve_both_providers_across_roles_but_not_mirror_rooms() {
        let c = shared_setup();
        let p = ok(insert(&c, "patients", json!({"name":"Shared visit"})));
        let other = ok(insert(&c, "patients", json!({"name":"Other patient"})));
        let mut visit = shared_visit(&p, "Dr A", "Hyg B", "Room 1");
        visit["is_mirrored"] = json!(true);
        let visit = ok(insert(&c, "appointments", visit));
        for (provider, secondary) in [
            ("Dr A", ""),
            ("Hyg B", ""),
            ("Dr C", "Dr A"),
            ("Dr C", "Hyg B"),
        ] {
            let error = insert(
                &c,
                "appointments",
                shared_visit(&other, provider, secondary, "Room 3"),
            )
            .expect_err("Both assignment slots must conflict");
            assert_eq!(error.0, StatusCode::CONFLICT);
        }
        // A display copy in Room 2 does not reserve that physical room.
        ok(insert(
            &c,
            "appointments",
            shared_visit(&other, "Dr C", "", "Room 2"),
        ));
        assert_eq!(ok(list(&c, "appointments")).len(), 2);
        assert!(ok(list(&c, "ledger")).is_empty());
        let mut adjacent = shared_visit(&p, "Dr A", "Hyg B", "Room 1");
        adjacent["start"] = json!("2099-01-01T11:00");
        adjacent["end"] = json!("2099-01-01T11:30");
        ok(insert(&c, "appointments", adjacent));
        let mut cancelled = visit.clone();
        cancelled["status"] = json!("cancelled");
        ok(save(
            &c,
            "appointments",
            visit["id"].as_i64().unwrap(),
            &cancelled,
        ));
        ok(insert(
            &c,
            "appointments",
            shared_visit(&p, "Hyg B", "Dr A", "Room 1"),
        ));
    }
    #[test]
    fn hygiene_coverage_search_and_calendar_changes_use_the_correct_treating_roles() {
        let c = shared_setup();
        let doctor_shift = schedule(&c, "working", "2099-01-01T09:00", "2099-01-01T12:00");
        let hygiene_shift = ok(insert(
            &c,
            "schedules",
            json!({"provider":"Hyg B","operatory":"Room 2","start":"2099-01-01T09:00","end":"2099-01-01T12:00"}),
        ));
        let p = ok(insert(&c, "patients", json!({"name":"Hygiene patient"})));
        let mut visit = shared_visit(&p, "Dr A", "Hyg B", "Room 2");
        visit["is_hygiene"] = json!(true);
        visit["is_mirrored"] = json!(true);
        ok(insert(&c, "appointments", visit));
        let mut q = query();
        q.secondary_provider = Some("Hyg B".into());
        q.is_hygiene = Some(true);
        q.operatory = "Room 2".into();
        let found = ok(find_slots(&c, q));
        assert_eq!(found["total"], 4);
        let starts: Vec<_> = found["slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["start"].as_str().unwrap())
            .collect();
        assert_eq!(
            starts,
            vec![
                "2099-01-01T09:00",
                "2099-01-01T09:30",
                "2099-01-01T11:00",
                "2099-01-01T11:30"
            ]
        );
        assert!(
            found["slots"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["is_hygiene"] == true && s["secondary_provider"] == "Hyg B")
        );
        // Dentist-only search also sees visits where the dentist is visiting another room.
        assert_eq!(ok(find_slots(&c, query()))["total"], 4);
        for shift in [doctor_shift, hygiene_shift] {
            let mut changed = shift.clone();
            changed["status"] = json!("inactive");
            assert_eq!(
                validate(&c, "schedules", &changed, shift["id"].as_i64().unwrap())
                    .expect_err("Cannot remove either required shift")
                    .0,
                StatusCode::CONFLICT
            );
        }
        assert!(insert(&c,"schedules",json!({"provider":"Dr A","operatory":"Room 1","kind":"block","start":"2099-01-01T10:30","end":"2099-01-01T10:45"})).is_err());
        // Working outside the actual treatment room is enough for the visiting dentist,
        // but a room closure with an unrelated provider in that other room is irrelevant.
        ok(insert(
            &c,
            "schedules",
            json!({"provider":"Dr C","operatory":"Room 1","kind":"block","start":"2099-01-01T10:30","end":"2099-01-01T10:45"}),
        ));
    }
    #[test]
    fn patterns_allow_distinct_provider_segments_but_keep_patient_and_room_exclusive() {
        let c = shared_setup();
        let p = ok(insert(
            &c,
            "patients",
            json!({"name":"First patterned patient"}),
        ));
        let other = ok(insert(
            &c,
            "patients",
            json!({"name":"Second patterned patient"}),
        ));
        let third = ok(insert(
            &c,
            "patients",
            json!({"name":"Third patterned patient"}),
        ));
        let mut a = shared_visit(&p, "Dr A", "Hyg B", "Room 1");
        a["pattern"] = json!("XXXXXX//////");
        a["pattern_secondary"] = json!("//////XXXXXX");
        let a = ok(insert(&c, "appointments", a));
        let mut b = shared_visit(&other, "Dr A", "Hyg B", "Room 2");
        b["pattern"] = json!("//////XXXXXX");
        b["pattern_secondary"] = json!("XXXXXX//////");
        let b = ok(insert(&c, "appointments", b));
        assert!(!ok(providers_overlap(&a, &b)));
        // Pattern roles switch with hygiene; the same strings then collide.
        let mut hygiene = b.clone();
        hygiene["is_hygiene"] = json!(true);
        assert!(ok(providers_overlap(&a, &hygiene)));
        // Either assignment slot matches the other's provider, and blanks retain legacy occupancy.
        for (primary, secondary) in [
            ("Dr A", ""),
            ("Hyg B", ""),
            ("Dr C", "Dr A"),
            ("Dr C", "Hyg B"),
        ] {
            assert!(ok(providers_overlap(
                &a,
                &shared_visit(&third, primary, secondary, "Room 3")
            )));
        }
        for (patient, room) in [(&p, "Room 3"), (&third, "Room 1")] {
            let mut assistant_only = shared_visit(patient, "Dr C", "", room);
            assistant_only["pattern"] = json!("////////////");
            assert_eq!(
                insert(&c, "appointments", assistant_only)
                    .expect_err("Whole patient and room intervals still conflict")
                    .0,
                StatusCode::CONFLICT
            );
        }
        let mut collision = shared_visit(&third, "Dr C", "Dr A", "Room 3");
        collision["pattern"] = json!("////////////");
        collision["pattern_secondary"] = json!("X///////////");
        assert_eq!(
            insert(&c, "appointments", collision)
                .expect_err("Five-minute overlap rejects")
                .0,
            StatusCode::CONFLICT
        );
        assert_eq!(ok(list(&c, "appointments")).len(), 2);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn patterned_coverage_requires_provider_segments_and_the_entire_actual_room() {
        let c = shared_setup();
        let dentist = schedule(&c, "working", "2099-01-01T10:30", "2099-01-01T11:00");
        let hygiene = ok(insert(
            &c,
            "schedules",
            json!({"provider":"Hyg B","operatory":"Room 2","start":"2099-01-01T10:00","end":"2099-01-01T11:00"}),
        ));
        let p = ok(insert(&c, "patients", json!({"name":"Pattern coverage"})));
        let mut a = shared_visit(&p, "Dr A", "Hyg B", "Room 2");
        a["is_hygiene"] = json!(true);
        a["pattern"] = json!("XXXXXX//////");
        a["pattern_secondary"] = json!("//////XXXXXX");
        ok(insert(&c, "appointments", a));
        for (provider, start, end) in [("Dr A", "10:00", "10:30"), ("Hyg B", "10:30", "11:00")] {
            ok(insert(
                &c,
                "schedules",
                json!({"provider":provider,"operatory":"Room 3","kind":"block","start":format!("2099-01-01T{start}"),"end":format!("2099-01-01T{end}")}),
            ));
        }
        for (provider, room, start, end) in [
            ("Hyg B", "Room 3", "10:15", "10:20"),
            ("Dr A", "Room 3", "10:30", "10:35"),
            ("Dr C", "Room 2", "10:15", "10:20"),
        ] {
            assert_eq!(insert(&c,"schedules",json!({"provider":provider,"operatory":room,"kind":"block","start":format!("2099-01-01T{start}"),"end":format!("2099-01-01T{end}")})).expect_err("Required provider or actual room cannot be blocked").0,StatusCode::CONFLICT);
        }
        let mut shortened = dentist.clone();
        shortened["end"] = json!("2099-01-01T10:45");
        assert!(validate(&c, "schedules", &shortened, dentist["id"].as_i64().unwrap()).is_err());
        // A colleague's shift keeps the physical room open during non-treating time.
        ok(insert(
            &c,
            "schedules",
            json!({"provider":"Dr C","operatory":"Room 2","start":"2099-01-01T10:30","end":"2099-01-01T11:00"}),
        ));
        let mut shortened = hygiene.clone();
        shortened["end"] = json!("2099-01-01T10:30");
        ok(validate(
            &c,
            "schedules",
            &shortened,
            hygiene["id"].as_i64().unwrap(),
        ));
        ok(save(
            &c,
            "schedules",
            hygiene["id"].as_i64().unwrap(),
            &shortened,
        ));
        // Removing the colleague's room coverage would invalidate the whole visit.
        let colleague = ok(list(&c, "schedules"))
            .into_iter()
            .find(|s| s["provider"] == "Dr C" && s["kind"] == "working")
            .unwrap();
        let mut closed = colleague.clone();
        closed["status"] = json!("inactive");
        assert!(validate(&c, "schedules", &closed, colleague["id"].as_i64().unwrap()).is_err());
    }
    #[test]
    fn pattern_search_and_validation_follow_the_same_reservations_as_booking() {
        let c = shared_setup();
        schedule(&c, "working", "2099-01-01T10:00", "2099-01-01T11:00");
        ok(insert(
            &c,
            "schedules",
            json!({"provider":"Dr A","operatory":"Room 3","start":"2099-01-01T10:00","end":"2099-01-01T11:00"}),
        ));
        let p = ok(insert(&c, "patients", json!({"name":"Occupied patient"})));
        let other = ok(insert(&c, "patients", json!({"name":"Search patient"})));
        let mut visit = shared_visit(&p, "Dr A", "", "Room 1");
        visit["pattern"] = json!("XXXXXX//////");
        ok(insert(&c, "appointments", visit.clone()));
        let mut q = query();
        q.duration_minutes = 60;
        q.operatory = "Room 3".into();
        q.patient_id = other["id"].as_i64();
        q.pattern = Some("//////XXXXXX".into());
        let found = ok(find_slots(&c, q));
        assert_eq!(found["total"], 1);
        let mut candidate = found["slots"][0].clone();
        candidate["patient_id"] = other["id"].clone();
        ok(insert(&c, "appointments", candidate));
        let mut q = query();
        q.duration_minutes = 60;
        q.operatory = "Room 3".into();
        q.pattern = Some("//////XXXXXX".into());
        assert_eq!(ok(find_slots(&c, q))["total"], 0);
        for value in [
            json!(null),
            json!(12),
            json!("X"),
            json!("xxxxxxxxxxxx"),
            json!("XXXXXX./////"),
            json!(" XXXXXXXXXXXX "),
            json!("ＸＸＸＸＸＸＸＸＸＸＸＸ"),
        ] {
            let mut invalid = visit.clone();
            invalid["pattern"] = value;
            assert_eq!(
                insert(&c, "appointments", invalid)
                    .expect_err("Malformed patterns reject before conflict checks")
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        let mut invalid = visit.clone();
        invalid["end"] = json!("2099-01-01T11:02");
        assert!(validate_patterns(&invalid, 62).is_err());
        invalid = visit;
        invalid["pattern_secondary"] = json!("////////////");
        assert!(validate_patterns(&invalid, 60).is_err());
        assert!(validate_patterns(&json!({"pattern":"","pattern_secondary":""}), 62).is_ok());
    }
    #[test]
    fn unneeded_provider_calendar_does_not_activate_an_unconfigured_room() {
        let c = shared_setup();
        let patient = ok(insert(
            &c,
            "patients",
            json!({"name":"No provider segments"}),
        ));
        let mut visit = shared_visit(&patient, "Dr A", "", "Room 1");
        visit["pattern"] = json!("////////////");
        ok(insert(&c, "appointments", visit));
        for kind in ["block", "working"] {
            ok(insert(
                &c,
                "schedules",
                json!({"provider":"Dr A","operatory":"Room 3","kind":kind,"start":"2099-01-01T10:00","end":"2099-01-01T11:00"}),
            ));
        }
        // The actual room is still occupied even though no provider is required.
        assert!(insert(&c,"schedules",json!({"provider":"Dr C","operatory":"Room 1","kind":"block","start":"2099-01-01T10:15","end":"2099-01-01T10:20"})).is_err());
    }
    #[test]
    fn separated_provider_runs_share_adjacent_working_windows_and_respect_boundary_blocks() {
        let c = shared_setup();
        // A dated first half and a recurring second half jointly cover the actual room.
        schedule(&c, "working", "2099-01-01T10:00", "2099-01-01T10:30");
        let day = NaiveDate::from_ymd_opt(2099, 1, 1).unwrap();
        use chrono::Datelike;
        let mut rule = json!({"provider":"Dr A","operatory":"Room 1","kind":"working","status":"active","date_from":"2099-01-01","date_to":"2099-01-01","weekdays":[day.weekday().number_from_monday()],"interval_weeks":1,"start_time":"10:30","end_time":"11:00","excluded_dates":[],"reason":"Later half","revision":1});
        defaults("recurring_schedules", &mut rule);
        ok(insert(&c, "recurring_schedules", rule));
        let p = ok(insert(&c, "patients", json!({"name":"Separated segments"})));
        let mut visit = shared_visit(&p, "Dr A", "", "Room 1");
        visit["pattern"] = json!("XX//XX//XX//");
        let visit = ok(insert(&c, "appointments", visit));
        assert_eq!(ok(provider_segments(&visit, "Dr A")).len(), 3);
        // The block touches both busy boundaries but only occupies an internal gap.
        ok(insert(
            &c,
            "schedules",
            json!({"provider":"Dr A","operatory":"Room 3","kind":"block","start":"2099-01-01T10:10","end":"2099-01-01T10:20"}),
        ));
        assert_eq!(insert(&c,"schedules",json!({"provider":"Dr A","operatory":"Room 3","kind":"block","start":"2099-01-01T10:19:59","end":"2099-01-01T10:20:01"})).expect_err("One-second required overlap is real").0,StatusCode::CONFLICT);
        let mut invalid = visit.clone();
        invalid["end"] = json!("2099-01-01T11:00:01");
        assert!(provider_segments(&invalid, "Dr A").is_err());
    }
    #[test]
    fn secondary_provider_input_and_catalog_references_are_validated() {
        let c = shared_setup();
        let p = ok(insert(&c, "patients", json!({"name":"Validation patient"})));
        for (key, value) in [
            ("secondary_provider", json!(null)),
            ("secondary_provider", json!("Unknown")),
            ("secondary_provider", json!("Dr A")),
            ("is_hygiene", json!("true")),
            ("is_mirrored", json!(1)),
        ] {
            let mut visit = shared_visit(&p, "Dr A", "Hyg B", "Room 1");
            visit[key] = value;
            assert_eq!(
                insert(&c, "appointments", visit)
                    .expect_err("Invalid secondary assignment")
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        let mut empty_mirror = shared_visit(&p, "Dr A", "", "Room 1");
        empty_mirror["is_mirrored"] = json!(true);
        assert!(insert(&c, "appointments", empty_mirror).is_err());
        let provider = ok(list(&c, "providers"))
            .into_iter()
            .find(|p| p["name"] == "Hyg B")
            .unwrap();
        let mut renamed = provider.clone();
        renamed["name"] = json!("New name");
        assert_eq!(
            validate(&c, "providers", &renamed, provider["id"].as_i64().unwrap())
                .expect_err("Room assignments retain provider names")
                .0,
            StatusCode::CONFLICT
        );
    }
}
