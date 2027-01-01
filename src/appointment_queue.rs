//! Undated scheduling intent remains distinct from the booked appointment.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Details {
    patient_id: i64,
    reason: String,
    duration_minutes: i64,
    provider: String,
    #[serde(default)]
    secondary_provider: String,
    #[serde(default)]
    is_hygiene: bool,
    #[serde(default)]
    is_mirrored: bool,
    #[serde(default)]
    pattern: String,
    #[serde(default)]
    pattern_secondary: String,
    #[serde(default, deserialize_with = "present_string")]
    timing_token: Option<String>,
    #[serde(default, deserialize_with = "super::present_bool")]
    time_locked: Option<bool>,
    operatory: String,
    priority: String,
    procedure_ids: Vec<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    revision: i64,
    details: Details,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Book {
    revision: i64,
    start: String,
    provider: String,
    secondary_provider: Option<String>,
    is_hygiene: Option<bool>,
    is_mirrored: Option<bool>,
    #[serde(default, deserialize_with = "present_string")]
    pattern: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    pattern_secondary: Option<String>,
    #[serde(default, deserialize_with = "super::present_bool")]
    time_locked: Option<bool>,
    operatory: String,
}
fn present_string<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Close {
    revision: i64,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Unschedule {
    expected: Value,
    reason: String,
}
fn detail_value(q: Details) -> Value {
    let mut value = json!({"patient_id":q.patient_id,"reason":q.reason.trim(),"duration_minutes":q.duration_minutes,"provider":q.provider.trim(),"secondary_provider":q.secondary_provider.trim(),"is_hygiene":q.is_hygiene,"is_mirrored":q.is_mirrored,"pattern":q.pattern,"pattern_secondary":q.pattern_secondary,"operatory":q.operatory.trim(),"priority":q.priority,"procedure_ids":q.procedure_ids});
    if let Some(token) = q.timing_token {
        value["timing_token"] = json!(token);
    }
    if let Some(locked) = q.time_locked {
        value["time_locked"] = json!(locked);
    }
    value
}
fn pending(v: &Value) -> bool {
    matches!(v["status"].as_str(), Some("planned" | "unscheduled"))
}
pub(super) fn validate(c: &Connection, v: &Value) -> ApiResult<()> {
    procedure_timing::validate_lock(v)?;
    record(c, "patients", integer(v, "patient_id")?)?;
    if text(v, "reason")?.len() > 2000 || !(5..=1440).contains(&integer(v, "duration_minutes")?) {
        return Err(bad(
            "Provide a visit reason up to 2000 bytes and duration 5–1440 minutes",
        ));
    }
    choice(v, "priority", &["normal", "asap"])?;
    choice(
        v,
        "status",
        &["planned", "unscheduled", "scheduled", "completed", "closed"],
    )?;
    if integer(v, "revision")? < 1 {
        return Err(bad("Invalid queue revision"));
    }
    if pending(v) {
        sequences::guard_assignment(c, v, v["id"].as_i64())?;
        scheduling::catalog_for_status(c, "providers", text(v, "provider")?, false)?;
        scheduling::catalog_for_status(c, "operatories", text(v, "operatory")?, false)?;
    }
    scheduling::validate_secondary(c, v, false)?;
    scheduling::validate_patterns(v, integer(v, "duration_minutes")?)?;
    let ids = v["procedure_ids"]
        .as_array()
        .filter(|x| x.len() <= 100)
        .ok_or_else(|| bad("Select at most 100 procedures"))?;
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        let id = id.as_i64().ok_or_else(|| bad("Invalid procedure ID"))?;
        if !seen.insert(id) {
            return Err(bad("Duplicate procedure"));
        }
        let p = record(c, "procedures", id)?;
        if p["patient_id"] != v["patient_id"] {
            return Err(bad("Procedure belongs to another patient"));
        }
        if pending(v) && !matches!(p["status"].as_str(), Some("planned" | "accepted")) {
            let retained = v["id"]
                .as_i64()
                .and_then(|id| record(c, "appointment_queue", id).ok())
                .is_some_and(|old| {
                    old["procedure_ids"]
                        .as_array()
                        .is_some_and(|ids| ids.contains(&json!(id)))
                });
            if p["status"] != "completed" || (!retained && v["source_appointment_id"].is_null()) {
                return Err(bad("New queued treatment must be planned or accepted"));
            }
        }
    }
    Ok(())
}
pub(super) fn progress(c: &Connection, v: &Value) -> ApiResult<Value> {
    let ids = v["procedure_ids"]
        .as_array()
        .ok_or_else(|| bad("Invalid queued procedures"))?;
    let mut completed = 0;
    let mut completed_ids = Vec::new();
    let mut remaining = Vec::new();
    let mut unavailable = 0;
    for id in ids {
        let p = record(
            c,
            "procedures",
            id.as_i64().ok_or_else(|| bad("Invalid procedure ID"))?,
        )?;
        match p["status"].as_str() {
            Some("completed") => {
                completed += 1;
                completed_ids.push(id.clone());
            }
            Some("planned" | "accepted") => remaining.push(id.clone()),
            _ => unavailable += 1,
        }
    }
    Ok(
        json!({"total":ids.len(),"completed":completed,"remaining":remaining.len(),"unavailable":unavailable,"remaining_procedure_ids":remaining,"completed_procedure_ids":completed_ids}),
    )
}
pub(super) fn treatment_completed(c: &Connection, procedure_id: i64) -> ApiResult<()> {
    for mut item in list(c, "appointment_queue")? {
        if !matches!(
            item["status"].as_str(),
            Some("planned" | "unscheduled" | "scheduled")
        ) || !item["procedure_ids"]
            .as_array()
            .is_some_and(|ids| ids.contains(&json!(procedure_id)))
        {
            continue;
        }
        let p = progress(c, &item)?;
        if item["completed_procedure_ids"] == p["completed_procedure_ids"] {
            continue;
        }
        item["completed_procedure_ids"] = p["completed_procedure_ids"].clone();
        if p["total"].as_u64().is_some_and(|n| n > 0) && p["completed"] == p["total"] {
            item["status"] = json!("completed");
            item["completed_at"] = json!(Utc::now().to_rfc3339());
            item["completion_basis"] = json!("all_attached_treatment");
            event(
                c,
                &mut item,
                "treatment_completed",
                "All attached procedures completed; calendar visit unchanged",
            )?;
        } else {
            event(
                c,
                &mut item,
                "treatment_progress",
                "Attached treatment completed; remaining visit duration unchanged",
            )?;
        }
    }
    Ok(())
}
fn revision(v: &Value, expected: i64) -> ApiResult<()> {
    if v["revision"] != expected {
        return Err(conflict("Queue entry changed; reload before saving"));
    }
    Ok(())
}
// Search and booking transfer saved intent; changed patterns/providers require manual timing.
fn transfer_timing(prior: &Value, effective: &mut Value, requested: Option<bool>) -> ApiResult<()> {
    procedure_timing::validate_lock(prior)?;
    let was_locked = prior["time_locked"].as_bool().unwrap_or(true);
    let changed = [
        "pattern",
        "pattern_secondary",
        "provider",
        "secondary_provider",
    ]
    .iter()
    .any(|key| {
        prior[*key].as_str().unwrap_or("").trim() != effective[*key].as_str().unwrap_or("").trim()
    });
    if requested == Some(false) && was_locked {
        return Err(conflict("Edit queued visit to unlock timing"));
    }
    if requested == Some(false) && changed {
        return Err(conflict(
            "Edit queued visit to recalculate automatic timing",
        ));
    }
    effective["time_locked"] = json!(changed || requested.unwrap_or(was_locked));
    Ok(())
}
fn history_snapshot(v: &Value) -> Value {
    json!({"status":v["status"],"reason":v["reason"],"duration_minutes":v["duration_minutes"],"provider":v["provider"],"secondary_provider":v["secondary_provider"],"is_hygiene":v["is_hygiene"],"is_mirrored":v["is_mirrored"],"pattern":v["pattern"],"pattern_secondary":v["pattern_secondary"],"time_locked":v["time_locked"],"operatory":v["operatory"],"priority":v["priority"],"procedure_ids":v["procedure_ids"],"appointment_id":v["appointment_id"],"source_appointment_id":v["source_appointment_id"]})
}
fn event(c: &Connection, v: &mut Value, action: &str, reason: &str) -> ApiResult<()> {
    defaults("appointment_queue", v);
    let actor = auth::actor_snapshot();
    let revision = integer(v, "revision")?
        .checked_add(1)
        .ok_or_else(|| bad("Revision limit"))?;
    let snapshot = history_snapshot(v);
    let history = v["history"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid queue history"))?;
    if history.len() >= 1000 {
        return Err(bad("Queue history limit reached"));
    }
    history.push(json!({"action":action,"reason":reason,"actor":actor,"at":Utc::now().to_rfc3339(),"revision":revision,"snapshot":snapshot}));
    v["revision"] = json!(revision);
    let id = integer(v, "id")?;
    save(c, "appointment_queue", id, v)?;
    audit(c, action, "appointment_queue", id)
}
pub(super) fn create_item(
    c: &Connection,
    mut v: Value,
    status: &str,
    source: Option<i64>,
) -> ApiResult<Value> {
    defaults("appointment_queue", &mut v);
    v["status"] = json!(status);
    v["revision"] = json!(1);
    v["appointment_id"] = Value::Null;
    v["source_appointment_id"] = json!(source);
    if source.is_none() {
        procedure_timing::validate_save(c, &mut v, None)?;
    } else {
        // Unscheduling transfers already saved intent without rederiving it.
        validate(c, &v)?;
    }
    let actor = auth::actor_snapshot();
    v["history"] = json!([{"action":"create","at":Utc::now().to_rfc3339(),"actor":actor,"revision":1,"snapshot":history_snapshot(&v)}]);
    insert(c, "appointment_queue", v)
}
pub(super) async fn create(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Details>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let item = create_item(&tx, detail_value(q), "planned", None)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
pub(super) async fn edit(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Edit>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, "appointment_queue", id)?;
    defaults("appointment_queue", &mut item);
    revision(&item, q.revision)?;
    if !pending(&item) {
        return Err(conflict("Only pending queue entries can be edited"));
    }
    let prior = item.clone();
    let details = detail_value(q.details);
    if details["patient_id"] != item["patient_id"] {
        return Err(bad("Queue patient cannot change"));
    }
    for (key, value) in details.as_object().unwrap() {
        item[key] = value.clone();
    }
    sequences::protect_case(&tx, &prior, &item)?;
    procedure_timing::validate_save(&tx, &mut item, Some(&prior))?;
    validate(&tx, &item)?;
    let treatment = progress(&tx, &item)?;
    if treatment["total"].as_u64().is_some_and(|n| n > 0)
        && treatment["completed"] == treatment["total"]
    {
        item["status"] = json!("completed");
        item["completion_basis"] = json!("all_attached_treatment");
        item["completed_at"] = json!(Utc::now().to_rfc3339());
    }
    item["completed_procedure_ids"] = treatment["completed_procedure_ids"].clone();
    event(&tx, &mut item, "edit", "Updated scheduling intent")?;
    tx.commit()?;
    Ok(Json(item))
}
pub(super) async fn close(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Close>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if q.reason.trim().is_empty() || q.reason.len() > 2000 {
        return Err(bad("Closing requires a reason up to 2000 bytes"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, "appointment_queue", id)?;
    revision(&item, q.revision)?;
    if !pending(&item) {
        return Err(conflict("Only pending queue entries can be closed"));
    }
    item["status"] = json!("closed");
    event(&tx, &mut item, "close", q.reason.trim())?;
    tx.commit()?;
    Ok(Json(item))
}
pub(super) async fn book(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Book>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (item, appointment) = book_slot(&tx, id, q)?;
    tx.commit()?;
    Ok(Json(json!({"entry":item,"appointment":appointment})))
}
pub(super) fn book_opening(tx: &Connection, item: &Value, visit: &Value) -> ApiResult<Value> {
    let input = Book {
        revision: integer(item, "revision")?,
        start: text(visit, "start")?.into(),
        provider: text(visit, "provider")?.into(),
        operatory: text(visit, "operatory")?.into(),
        secondary_provider: None,
        is_hygiene: None,
        is_mirrored: None,
        pattern: None,
        pattern_secondary: None,
        time_locked: None,
    };
    book_slot(tx, integer(item, "id")?, input).map(|(_, a)| a)
}
fn book_slot(tx: &Connection, id: i64, q: Book) -> ApiResult<(Value, Value)> {
    let mut item = record(tx, "appointment_queue", id)?;
    defaults("appointment_queue", &mut item);
    revision(&item, q.revision)?;
    if !pending(&item) {
        return Err(conflict("Queue entry is not awaiting scheduling"));
    }
    let prior = item.clone();
    // Selected booking resources can replace inactive preferences.
    item["provider"] = json!(q.provider.trim());
    item["operatory"] = json!(q.operatory.trim());
    if let Some(secondary_provider) = q.secondary_provider {
        item["secondary_provider"] = json!(secondary_provider.trim());
    }
    if let Some(is_hygiene) = q.is_hygiene {
        item["is_hygiene"] = json!(is_hygiene);
    }
    if let Some(is_mirrored) = q.is_mirrored {
        item["is_mirrored"] = json!(is_mirrored);
    }
    if let Some(pattern) = q.pattern {
        item["pattern"] = json!(pattern);
    }
    if let Some(pattern_secondary) = q.pattern_secondary {
        item["pattern_secondary"] = json!(pattern_secondary);
    }
    transfer_timing(&prior, &mut item, q.time_locked)?;
    validate(tx, &item)?;
    let start = timestamp(&json!({"start":q.start}), "start")?;
    let end = start
        .checked_add_signed(chrono::Duration::minutes(integer(
            &item,
            "duration_minutes",
        )?))
        .ok_or_else(|| bad("Appointment end outside range"))?;
    let remaining = progress(tx, &item)?["remaining_procedure_ids"].clone();
    let appointment = insert(
        tx,
        "appointments",
        json!({"patient_id":item["patient_id"],"start":start.format("%Y-%m-%dT%H:%M").to_string(),"end":end.format("%Y-%m-%dT%H:%M").to_string(),"provider":item["provider"],"secondary_provider":item["secondary_provider"],"is_hygiene":item["is_hygiene"],"is_mirrored":item["is_mirrored"],"pattern":item["pattern"],"pattern_secondary":item["pattern_secondary"],"time_locked":item["time_locked"],"operatory":item["operatory"],"reason":item["reason"],"priority":item["priority"],"procedure_ids":remaining,"queue_id":id}),
    )?;
    item["status"] = json!("scheduled");
    item["appointment_id"] = appointment["id"].clone();
    event(tx, &mut item, "book", "Booked queued visit")?;
    Ok((item, appointment))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    revision: i64,
    date_from: String,
    date_to: String,
    provider: Option<String>,
    secondary_provider: Option<String>,
    is_hygiene: Option<bool>,
    is_mirrored: Option<bool>,
    #[serde(default, deserialize_with = "present_string")]
    pattern: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    pattern_secondary: Option<String>,
    #[serde(default, deserialize_with = "super::present_bool")]
    time_locked: Option<bool>,
    operatory: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}
pub(super) async fn slots(
    State(db): State<Db>,
    Path(id): Path<i64>,
    axum::extract::Query(q): axum::extract::Query<Search>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let mut entry = record(&c, "appointment_queue", id)?;
    defaults("appointment_queue", &mut entry);
    revision(&entry, q.revision)?;
    if !pending(&entry) {
        return Err(conflict("Only pending visits can search for booking slots"));
    }
    validate(&c, &entry)?;
    let provider = q.provider.unwrap_or(text(&entry, "provider")?.into());
    let secondary_provider = q
        .secondary_provider
        .unwrap_or_else(|| entry["secondary_provider"].as_str().unwrap_or("").into())
        .trim()
        .to_owned();
    let operatory = q.operatory.unwrap_or(text(&entry, "operatory")?.into());
    let mut effective = entry.clone();
    effective["provider"] = json!(provider);
    effective["secondary_provider"] = json!(secondary_provider);
    if let Some(is_hygiene) = q.is_hygiene {
        effective["is_hygiene"] = json!(is_hygiene);
    }
    if let Some(is_mirrored) = q.is_mirrored {
        effective["is_mirrored"] = json!(is_mirrored);
    }
    if let Some(pattern) = q.pattern {
        effective["pattern"] = json!(pattern);
    }
    if let Some(pattern_secondary) = q.pattern_secondary {
        effective["pattern_secondary"] = json!(pattern_secondary);
    }
    transfer_timing(&entry, &mut effective, q.time_locked)?;
    scheduling::validate_secondary(&c, &effective, true)?;
    scheduling::validate_patterns(&effective, integer(&entry, "duration_minutes")?)?;
    let mut result = scheduling::find_slots(
        &c,
        scheduling::SlotQuery {
            date_from: q.date_from,
            date_to: q.date_to,
            provider: provider.clone(),
            secondary_provider: Some(secondary_provider.clone()),
            is_hygiene: effective["is_hygiene"].as_bool(),
            pattern: effective["pattern"].as_str().map(str::to_owned),
            pattern_secondary: effective["pattern_secondary"].as_str().map(str::to_owned),
            operatory: operatory.clone(),
            patient_id: Some(integer(&entry, "patient_id")?),
            duration_minutes: integer(&entry, "duration_minutes")?,
            step_minutes: Some(15),
            offset: q.offset,
            limit: q.limit,
        },
    )?;
    if let Some(slots) = result["slots"].as_array_mut() {
        for slot in slots {
            let mut assigned = effective.clone();
            assigned["provider"] = slot["provider"].clone();
            assigned["secondary_provider"] = slot["secondary_provider"].clone();
            transfer_timing(&effective, &mut assigned, None)?;
            slot["time_locked"] = assigned["time_locked"].clone();
        }
    }
    result["entry"] = json!({"id":id,"revision":q.revision,"patient_id":entry["patient_id"],"duration_minutes":entry["duration_minutes"],"reason":entry["reason"],"provider":provider,"secondary_provider":secondary_provider,"is_hygiene":effective["is_hygiene"],"is_mirrored":effective["is_mirrored"],"pattern":effective["pattern"],"pattern_secondary":effective["pattern_secondary"],"time_locked":effective["time_locked"],"operatory":operatory});
    Ok(Json(result))
}
// A cancelled/broken linked visit returns its intent to the unscheduled queue.
pub(super) fn appointment_updated(c: &Connection, a: &Value) -> ApiResult<()> {
    let mut appointment = a.clone();
    defaults("appointments", &mut appointment);
    let a = &appointment;
    let Some(id) = a["queue_id"].as_i64() else {
        return Ok(());
    };
    let mut item = record(c, "appointment_queue", id)?;
    if item["status"] != "scheduled" || item["appointment_id"] != a["id"] {
        return Ok(());
    }
    match a["status"].as_str() {
        Some("cancelled" | "broken") => {
            for key in [
                "reason",
                "provider",
                "secondary_provider",
                "is_hygiene",
                "is_mirrored",
                "pattern",
                "pattern_secondary",
                "time_locked",
                "operatory",
                "priority",
                "procedure_ids",
            ] {
                item[key] = a[key].clone();
            }
            item["duration_minutes"] =
                json!((timestamp(a, "end")? - timestamp(a, "start")?).num_minutes());
            item["status"] = json!("unscheduled");
            item["source_appointment_id"] = a["id"].clone();
            item["appointment_id"] = Value::Null;
            event(
                c,
                &mut item,
                "unschedule",
                "Linked appointment cancelled or broken",
            )?;
        }
        Some("completed") => {
            item["status"] = json!("completed");
            event(c, &mut item, "complete", "Linked appointment completed")?;
        }
        _ => {}
    }
    Ok(())
}
pub(super) fn validate_link(c: &Connection, a: &Value, id: i64) -> ApiResult<()> {
    if let Some(queue_id) = a["queue_id"].as_i64().filter(|_| id > 0 && active(a)) {
        let item = record(c, "appointment_queue", queue_id)?;
        if item["appointment_id"] != id
            || !matches!(item["status"].as_str(), Some("scheduled" | "completed"))
        {
            return Err(conflict(
                "This visit no longer belongs to the scheduled queue entry",
            ));
        }
        for p in progress(c, &item)?["remaining_procedure_ids"]
            .as_array()
            .unwrap()
        {
            if !a["procedure_ids"]
                .as_array()
                .is_some_and(|ids| ids.contains(p))
            {
                return Err(bad(
                    "Unfinished queued procedures must remain attached to the booked visit",
                ));
            }
        }
    }
    Ok(())
}
pub(super) async fn unschedule(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Unschedule>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if q.reason.trim().is_empty() || q.reason.len() > 2000 {
        return Err(bad("Unscheduling requires a reason up to 2000 bytes"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut a = record(&tx, "appointments", id)?;
    defaults("appointments", &mut a);
    if auth::visible_snapshot(&a) != q.expected {
        return Err(conflict("Appointment changed; reload before unscheduling"));
    }
    if a["status"] == "completed" || a["arrived_at"].is_string() {
        return Err(conflict(
            "Completed or checked-in visits cannot be unscheduled",
        ));
    }
    if !a["recall_id"].is_null() {
        return Err(bad(
            "Cancel this recall visit to return it to the recall queue",
        ));
    }
    let mut item = if let Some(queue_id) = a["queue_id"].as_i64() {
        let item = record(&tx, "appointment_queue", queue_id)?;
        if item["appointment_id"] != id || item["status"] != "scheduled" {
            return Err(conflict("Appointment already returned to its queue"));
        }
        item
    } else {
        if list(&tx, "appointment_queue")?
            .iter()
            .any(|r| r["source_appointment_id"] == id)
        {
            return Err(conflict("Appointment already has a queue entry"));
        }
        let duration = (timestamp(&a, "end")? - timestamp(&a, "start")?).num_minutes();
        create_item(
            &tx,
            json!({"patient_id":a["patient_id"],"reason":a["reason"],"duration_minutes":duration,"provider":a["provider"],"secondary_provider":a["secondary_provider"],"is_hygiene":a["is_hygiene"],"is_mirrored":a["is_mirrored"],"pattern":a["pattern"],"pattern_secondary":a["pattern_secondary"],"time_locked":a["time_locked"],"operatory":a["operatory"],"priority":a["priority"],"procedure_ids":a["procedure_ids"]}),
            "unscheduled",
            Some(id),
        )?
    };
    for key in [
        "reason",
        "provider",
        "secondary_provider",
        "is_hygiene",
        "is_mirrored",
        "pattern",
        "pattern_secondary",
        "time_locked",
        "operatory",
        "priority",
        "procedure_ids",
    ] {
        item[key] = a[key].clone();
    }
    item["duration_minutes"] =
        json!((timestamp(&a, "end")? - timestamp(&a, "start")?).num_minutes());
    item["status"] = json!("unscheduled");
    item["source_appointment_id"] = json!(id);
    item["appointment_id"] = Value::Null;
    event(&tx, &mut item, "unschedule", q.reason.trim())?;
    a["queue_id"] = item["id"].clone();
    a["status"] = json!("cancelled");
    save(&tx, "appointments", id, &a)?;
    audit(&tx, "unschedule", "appointments", id)?;
    for p in a["procedure_ids"].as_array().unwrap() {
        let pid = p.as_i64().unwrap();
        if record(&tx, "procedures", pid)?["status"] == "completed" {
            treatment_completed(&tx, pid)?;
        }
    }
    item = record(&tx, "appointment_queue", integer(&item, "id")?)?;
    tx.commit()?;
    Ok(Json(json!({"entry":item,"appointment":a})))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn details(patient_id: i64, procedure_id: i64) -> Details {
        Details {
            patient_id,
            reason: "Planned restorative visit".into(),
            duration_minutes: 45,
            provider: "Dr. Morgan".into(),
            secondary_provider: String::new(),
            is_hygiene: false,
            is_mirrored: false,
            pattern: String::new(),
            pattern_secondary: String::new(),
            time_locked: None,
            timing_token: None,
            operatory: "Room 1".into(),
            priority: "asap".into(),
            procedure_ids: vec![procedure_id],
        }
    }
    fn fixture() -> (Db, i64, i64) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Queue patient"})));
        let pid = p["id"].as_i64().unwrap();
        let proc = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":pid,"code":"D2391","description":"Fictional restoration","fee_cents":10000,"tooth":"4","surfaces":"O"}),
        ));
        (Arc::new(Mutex::new(c)), pid, proc["id"].as_i64().unwrap())
    }
    #[tokio::test]
    async fn automatic_queue_timing_survives_transfer_and_manual_booking_patterns_lock_it() {
        let (db, pid, procedure_id) = fixture();
        {
            let c = ok(lock(&db));
            let mut procedure = ok(record(&c, "procedures", procedure_id));
            procedure["time_pattern"] = json!("/XXXXXXX/");
            ok(save(&c, "procedures", procedure_id, &procedure));
            ok(insert(
                &c,
                "schedules",
                json!({"provider":"Dr. Morgan","operatory":"Room 1","start":"2099-01-01T08:00","end":"2099-01-01T17:00"}),
            ));
        }
        let Json(preview) = ok(procedure_timing::preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(
                serde_json::from_value(json!({"patient_id":pid,"procedure_ids":[procedure_id]}))
                    .unwrap(),
            ),
        )
        .await);
        let intent = || {
            let mut d = details(pid, procedure_id);
            d.pattern = "/XXXXXXX/".into();
            d
        };
        let mut missing = intent();
        missing.time_locked = Some(false);
        assert_eq!(
            create(State(db.clone()), HeaderMap::new(), Json(missing))
                .await
                .expect_err("Unlocking nonempty treatment requires a reviewed quote")
                .0,
            StatusCode::CONFLICT
        );
        let mut reviewed = intent();
        reviewed.time_locked = Some(false);
        reviewed.timing_token = Some(preview["expected_token"].as_str().unwrap().into());
        let (_, Json(created)) =
            ok(create(State(db.clone()), HeaderMap::new(), Json(reviewed)).await);
        let id = created["id"].as_i64().unwrap();
        assert_eq!(created["time_locked"], false);
        assert_eq!(created["history"][0]["snapshot"]["time_locked"], false);
        let mut metadata = intent();
        metadata.reason = "Updated reason with unchanged timing".into();
        let Json(revised) = ok(edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Edit {
                revision: 1,
                details: metadata,
            }),
        )
        .await);
        assert_eq!(
            revised["time_locked"], false,
            "Omitted edit flag preserves automatic timing"
        );
        let mut changed = intent();
        changed.pattern = "XXXXXXXXX".into();
        assert_eq!(
            edit(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(Edit {
                    revision: 2,
                    details: changed
                })
            )
            .await
            .expect_err("Changed automatic timing requires a fresh quote")
            .0,
            StatusCode::CONFLICT
        );
        let query =
            |revision| json!({"revision":revision,"date_from":"2099-01-01","date_to":"2099-01-01"});
        let booking = |revision| json!({"revision":revision,"start":"2099-01-01T09:00","provider":"Dr. Morgan","operatory":"Room 1"});
        let Json(found) = ok(slots(
            State(db.clone()),
            Path(id),
            axum::extract::Query(serde_json::from_value(query(2)).unwrap()),
        )
        .await);
        assert_eq!(found["entry"]["time_locked"], false);
        assert!(
            found["slots"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["time_locked"] == false)
        );
        let mut provider_search = query(2);
        provider_search["secondary_provider"] = json!("Different provider");
        let Json(switched) = ok(slots(
            State(db.clone()),
            Path(id),
            axum::extract::Query(serde_json::from_value(provider_search.clone()).unwrap()),
        )
        .await);
        assert_eq!(switched["entry"]["time_locked"], true);
        provider_search["time_locked"] = json!(false);
        assert_eq!(
            slots(
                State(db.clone()),
                Path(id),
                axum::extract::Query(serde_json::from_value(provider_search).unwrap())
            )
            .await
            .err()
            .unwrap()
            .0,
            StatusCode::CONFLICT
        );
        let mut provider_book = booking(2);
        provider_book["secondary_provider"] = json!("Different provider");
        provider_book["time_locked"] = json!(false);
        assert_eq!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(serde_json::from_value(provider_book).unwrap())
            )
            .await
            .err()
            .unwrap()
            .0,
            StatusCode::CONFLICT
        );
        let mut manual_search = query(2);
        manual_search["pattern"] = json!("XXXXXXXXX");
        let Json(manual) = ok(slots(
            State(db.clone()),
            Path(id),
            axum::extract::Query(serde_json::from_value(manual_search.clone()).unwrap()),
        )
        .await);
        assert_eq!(manual["entry"]["time_locked"], true);
        manual_search["time_locked"] = json!(false);
        assert_eq!(
            slots(
                State(db.clone()),
                Path(id),
                axum::extract::Query(serde_json::from_value(manual_search).unwrap())
            )
            .await
            .expect_err("Search cannot keep altered patterns automatic")
            .0,
            StatusCode::CONFLICT
        );
        let mut invalid_book = booking(2);
        invalid_book["pattern"] = json!("XXXXXXXXX");
        invalid_book["time_locked"] = json!(false);
        assert_eq!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(serde_json::from_value(invalid_book).unwrap())
            )
            .await
            .expect_err("Booking cannot keep altered patterns automatic")
            .0,
            StatusCode::CONFLICT
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "appointment_queue", id)), revised);
            assert!(ok(list(&c, "appointments")).is_empty());
        }
        let Json(booked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(serde_json::from_value(booking(2)).unwrap()),
        )
        .await);
        let aid = booked["appointment"]["id"].as_i64().unwrap();
        assert_eq!(booked["entry"]["time_locked"], false);
        assert_eq!(booked["appointment"]["time_locked"], false);
        let _ = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), aid)),
            HeaderMap::new(),
            Json(json!({"status":"cancelled","expected_appointment":booked["appointment"]})),
        )
        .await);
        let returned = {
            let c = ok(lock(&db));
            ok(record(&c, "appointment_queue", id))
        };
        assert_eq!(returned["time_locked"], false);
        assert_eq!(
            returned["history"].as_array().unwrap().last().unwrap()["snapshot"]["time_locked"],
            false
        );
        let Json(rebooked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(serde_json::from_value(booking(returned["revision"].as_i64().unwrap())).unwrap()),
        )
        .await);
        assert_eq!(rebooked["appointment"]["time_locked"], false);
        let Json(unscheduled) = ok(unschedule(
            State(db.clone()),
            Path(rebooked["appointment"]["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(Unschedule {
                expected: rebooked["appointment"].clone(),
                reason: "Move later".into(),
            }),
        )
        .await);
        assert_eq!(unscheduled["entry"]["time_locked"], false);
        let mut manual_book = booking(unscheduled["entry"]["revision"].as_i64().unwrap());
        manual_book["pattern"] = json!("");
        let Json(manual) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(serde_json::from_value(manual_book).unwrap()),
        )
        .await);
        assert_eq!(manual["entry"]["time_locked"], true);
        assert_eq!(manual["appointment"]["time_locked"], true);
        let Json(returned) = ok(unschedule(
            State(db.clone()),
            Path(manual["appointment"]["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(Unschedule {
                expected: manual["appointment"].clone(),
                reason: "Review lock".into(),
            }),
        )
        .await);
        let revision = returned["entry"]["revision"].as_i64().unwrap();
        let mut unlock = query(revision);
        unlock["time_locked"] = json!(false);
        assert!(
            slots(
                State(db.clone()),
                Path(id),
                axum::extract::Query(serde_json::from_value(unlock).unwrap())
            )
            .await
            .expect_err("Search cannot unlock saved timing")
            .1
            .contains("Edit queued visit to unlock timing")
        );
        let mut unlock = booking(revision);
        unlock["time_locked"] = json!(false);
        assert!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(serde_json::from_value(unlock).unwrap())
            )
            .await
            .expect_err("Booking cannot unlock saved timing")
            .1
            .contains("Edit queued visit to unlock timing")
        );
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn unscheduling_unlinked_automatic_visit_and_filtering_completed_treatment_keep_saved_timing()
     {
        let (db, pid, procedure_id) = fixture();
        let visit = {
            let c = ok(lock(&db));
            let other = ok(insert(
                &c,
                "procedures",
                json!({"patient_id":pid,"code":"OTHER","description":"Fictional additional treatment","fee_cents":0}),
            ));
            ok(insert(
                &c,
                "appointments",
                json!({"patient_id":pid,"provider":"Dr. Morgan","operatory":"Room 1","start":"2099-01-01T09:00","end":"2099-01-01T09:45","pattern":"/XXXXXXX/","time_locked":false,"procedure_ids":[procedure_id,other["id"]]}),
            ))
        };
        let Json(returned) = ok(unschedule(
            State(db.clone()),
            Path(visit["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(Unschedule {
                expected: visit,
                reason: "Transfer existing timing".into(),
            }),
        )
        .await);
        let id = returned["entry"]["id"].as_i64().unwrap();
        assert_eq!(returned["entry"]["time_locked"], false);
        let _ = ok(complete(State(db.clone()), Path(procedure_id), HeaderMap::new()).await);
        let entry = {
            let c = ok(lock(&db));
            ok(record(&c, "appointment_queue", id))
        };
        let request = json!({"revision":entry["revision"],"start":"2099-01-02T09:00","provider":"Dr. Morgan","operatory":"Room 1"});
        let Json(booked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(serde_json::from_value(request).unwrap()),
        )
        .await);
        assert_eq!(booked["appointment"]["time_locked"], false);
        assert_eq!(booked["appointment"]["pattern"], "/XXXXXXX/");
        assert_eq!(
            booked["appointment"]["procedure_ids"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(
            !booked["appointment"]["procedure_ids"]
                .as_array()
                .unwrap()
                .contains(&json!(procedure_id))
        );
        assert_eq!(booked["entry"]["duration_minutes"], 45);
    }
    #[test]
    fn queue_time_lock_requires_booleans_and_omission_stays_absent_in_details() {
        let value = detail_value(details(1, 2));
        assert!(value.get("time_locked").is_none());
        for invalid in [Value::Null, json!("false"), json!(0), json!([])] {
            let mut details = value.clone();
            details["time_locked"] = invalid.clone();
            assert!(serde_json::from_value::<Details>(details).is_err());
            let mut booking =
                json!({"revision":1,"start":"2099-01-01T09:00","provider":"A","operatory":"Room"});
            booking["time_locked"] = invalid.clone();
            assert!(serde_json::from_value::<Book>(booking).is_err());
            let mut search = json!({"revision":1,"date_from":"2099-01-01","date_to":"2099-01-01"});
            search["time_locked"] = invalid;
            assert!(serde_json::from_value::<Search>(search).is_err());
        }
    }
    #[tokio::test]
    async fn reviewed_procedure_timing_applies_to_queue_without_persisting_tokens_and_rejects_stale_sources()
     {
        let (db, pid, _) = fixture();
        let procedure = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "procedures",
                json!({"patient_id":pid,"code":"DEMO-TIME","description":"Fictional timed treatment","fee_cents":12500,"time_pattern":"/XX/"}),
            ))
        };
        let procedure_id = procedure["id"].as_i64().unwrap();
        let preview_request = || {
            serde_json::from_value(json!({"patient_id":pid,"procedure_ids":[procedure_id]}))
                .unwrap()
        };
        let Json(preview) = ok(procedure_timing::preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(preview_request()),
        )
        .await);
        let reviewed = |quote: &Value| {
            let mut value = details(pid, procedure_id);
            value.duration_minutes = quote["duration_minutes"].as_i64().unwrap();
            value.pattern = quote["pattern"].as_str().unwrap().into();
            value.timing_token = Some(quote["expected_token"].as_str().unwrap().into());
            value
        };
        let mut different_duration = reviewed(&preview);
        different_duration.duration_minutes += 5;
        assert_eq!(
            create(
                State(db.clone()),
                HeaderMap::new(),
                Json(different_duration)
            )
            .await
            .expect_err("Reviewed duration cannot be changed independently")
            .0,
            StatusCode::CONFLICT
        );
        let mut different_pattern = reviewed(&preview);
        different_pattern.pattern = "XXXX".into();
        assert_eq!(
            create(State(db.clone()), HeaderMap::new(), Json(different_pattern))
                .await
                .expect_err("Reviewed pattern must match the quote")
                .0,
            StatusCode::CONFLICT
        );
        let (_, Json(created)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(reviewed(&preview)),
        )
        .await);
        let id = created["id"].as_i64().unwrap();
        assert_eq!(created["duration_minutes"], 20);
        assert_eq!(created["pattern"], "/XX/");
        assert_eq!(created["history"][0]["snapshot"]["pattern"], "/XX/");
        assert!(!created.to_string().contains("timing_token"));
        let mut revised_details = reviewed(&preview);
        revised_details.reason = "Reviewed timed visit".into();
        let Json(revised) = ok(edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Edit {
                revision: 1,
                details: revised_details,
            }),
        )
        .await);
        assert_eq!(revised["revision"], 2);
        assert!(!revised.to_string().contains("timing_token"));

        let _ = ok(procedure_timing::edit(
            State(db.clone()),
            Path(procedure_id),
            HeaderMap::new(),
            Json(
                serde_json::from_value(json!({"expected":procedure,"time_pattern":"/XXX/"}))
                    .unwrap(),
            ),
        )
        .await);
        let audit_before = {
            let c = ok(lock(&db));
            c.query_row("SELECT COUNT(*) FROM audit", [], |row| row.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!(
            create(
                State(db.clone()),
                HeaderMap::new(),
                Json(reviewed(&preview))
            )
            .await
            .expect_err("A source timing edit invalidates the create quote")
            .0,
            StatusCode::CONFLICT
        );
        assert_eq!(
            edit(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(Edit {
                    revision: 2,
                    details: reviewed(&preview)
                })
            )
            .await
            .expect_err("A current queue revision does not override a stale timing quote")
            .0,
            StatusCode::CONFLICT
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(list(&c, "appointment_queue")), vec![revised]);
            assert_eq!(
                c.query_row("SELECT COUNT(*) FROM audit", [], |row| row.get::<_, i64>(0))
                    .unwrap(),
                audit_before
            );
            assert!(ok(list(&c, "appointments")).is_empty());
            assert!(ok(list(&c, "ledger")).is_empty());
        }
        let Json(latest) = ok(procedure_timing::preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(preview_request()),
        )
        .await);
        let Json(updated) = ok(edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Edit {
                revision: 2,
                details: reviewed(&latest),
            }),
        )
        .await);
        assert_eq!(updated["revision"], 3);
        assert_eq!(updated["duration_minutes"], 25);
        assert_eq!(updated["pattern"], "/XXX/");
        assert_eq!(updated["history"][2]["snapshot"]["pattern"], "/XXX/");
        assert!(!updated.to_string().contains("timing_token"));
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "appointment_queue", id)), updated);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn queue_timing_token_is_omitted_unless_supplied_and_rejects_nonstring_values() {
        let value = detail_value(details(1, 2));
        assert!(value.get("timing_token").is_none());
        let mut supplied = details(1, 2);
        supplied.timing_token = Some("reviewed-token".into());
        assert_eq!(detail_value(supplied)["timing_token"], "reviewed-token");
        for invalid in [Value::Null, json!(false), json!(42), json!([])] {
            let mut payload = value.clone();
            payload["timing_token"] = invalid;
            assert!(serde_json::from_value::<Details>(payload).is_err());
        }
    }
    #[tokio::test]
    async fn queue_reconciliation_failure_rolls_back_procedure_and_charge() {
        let (db, pid, proc) = fixture();
        let (_, Json(entry)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(details(pid, proc)),
        )
        .await);
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER reject_queue_update BEFORE UPDATE ON records WHEN OLD.kind='appointment_queue' BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        }
        assert!(
            super::super::complete(State(db.clone()), Path(proc), HeaderMap::new())
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "procedures", proc))["status"], "planned");
        assert!(ok(list(&c, "ledger")).is_empty());
        assert_eq!(
            ok(record(
                &c,
                "appointment_queue",
                entry["id"].as_i64().unwrap()
            )),
            entry
        );
    }
    #[tokio::test]
    async fn independent_completion_reconciles_partial_plans_and_preserves_calendar_visit() {
        let (db, pid, first) = fixture();
        let second = {
            let c = ok(lock(&db));
            ok(insert(&c,"procedures",json!({"patient_id":pid,"code":"D2392","description":"Second treatment","fee_cents":20000,"tooth":"5"})))["id"].as_i64().unwrap()
        };
        let mut d = details(pid, first);
        d.procedure_ids.push(second);
        let (_, Json(entry)) = ok(create(State(db.clone()), HeaderMap::new(), Json(d)).await);
        let id = entry["id"].as_i64().unwrap();
        let (_, Json(alternative)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(details(pid, second)),
        )
        .await);
        let _ = ok(super::super::complete(State(db.clone()), Path(first), HeaderMap::new()).await);
        {
            let c = ok(lock(&db));
            let partial = ok(record(&c, "appointment_queue", id));
            assert_eq!(partial["status"], "planned");
            assert_eq!(partial["revision"], 2);
            assert_eq!(ok(progress(&c, &partial))["completed"], 1);
        }
        let booking = |revision, start: &str| Book {
            revision,
            start: start.into(),
            provider: "Dr. Morgan".into(),
            secondary_provider: None,
            is_hygiene: None,
            is_mirrored: None,
            pattern: None,
            pattern_secondary: None,
            time_locked: None,
            operatory: "Room 1".into(),
        };
        assert!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(booking(1, "2026-10-12T09:00"))
            )
            .await
            .is_err()
        );
        let Json(booked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(booking(2, "2026-10-12T09:00")),
        )
        .await);
        assert_eq!(booked["appointment"]["procedure_ids"], json!([second]));
        let aid = booked["appointment"]["id"].as_i64().unwrap();
        assert!(
            book(
                State(db.clone()),
                Path(alternative["id"].as_i64().unwrap()),
                HeaderMap::new(),
                Json(booking(1, "2026-10-13T10:00"))
            )
            .await
            .is_err()
        );
        let _ = ok(super::super::complete(State(db.clone()), Path(second), HeaderMap::new()).await);
        {
            let c = ok(lock(&db));
            assert_eq!(
                ok(record(&c, "appointment_queue", id))["status"],
                "completed"
            );
            assert_eq!(
                ok(record(
                    &c,
                    "appointment_queue",
                    alternative["id"].as_i64().unwrap()
                ))["status"],
                "completed"
            );
            assert_eq!(ok(record(&c, "appointments", aid))["status"], "scheduled");
        }
        // The still-scheduled visit can be completed later without a second charge.
        let expected_appointment = {
            let c = ok(lock(&db));
            ok(record(&c, "appointments", aid))
        };
        let _ = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), aid)),
            HeaderMap::new(),
            Json(json!({"status":"completed","expected_appointment":expected_appointment})),
        )
        .await);
        let _ = ok(super::super::complete(State(db.clone()), Path(second), HeaderMap::new()).await);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "ledger")).len(), 2);
        assert_eq!(
            ok(record(&c, "appointment_queue", id))["history"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
    }
    #[tokio::test]
    async fn queue_slots_bind_patient_duration_revision_and_booking_rechecks_conflicts() {
        let (db, pid, proc) = fixture();
        {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "schedules",
                json!({"provider":"Dr. Morgan","operatory":"Room 1","start":"2026-10-12T08:00","end":"2026-10-12T18:00"}),
            ));
        }
        let (_, Json(entry)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(details(pid, proc)),
        )
        .await);
        let id = entry["id"].as_i64().unwrap();
        let query = || Search {
            revision: 1,
            date_from: "2026-10-12".into(),
            date_to: "2026-10-12".into(),
            provider: None,
            secondary_provider: None,
            is_hygiene: None,
            is_mirrored: None,
            pattern: None,
            pattern_secondary: None,
            time_locked: None,
            operatory: None,
            offset: Some(0),
            limit: Some(2),
        };
        let Json(found) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(query())).await);
        assert_eq!(found["entry"]["patient_id"], pid);
        assert_eq!(found["entry"]["duration_minutes"], 45);
        assert_eq!(found["slots"].as_array().unwrap().len(), 2);
        assert_eq!(found["slots"][0]["start"], "2026-10-12T08:00");
        assert_eq!(found["slots"][0]["end"], "2026-10-12T08:45");
        // A different provider/room still blocks this patient's conflicting visit.
        {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "appointments",
                json!({"patient_id":pid,"provider":"Other provider","operatory":"Other room","start":"2026-10-12T08:00","end":"2026-10-12T09:00"}),
            ));
        }
        assert!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(Book {
                    revision: 1,
                    start: "2026-10-12T08:00".into(),
                    provider: "Dr. Morgan".into(),
                    secondary_provider: None,
                    is_hygiene: None,
                    is_mirrored: None,
                    pattern: None,
                    pattern_secondary: None,
                    time_locked: None,
                    operatory: "Room 1".into()
                })
            )
            .await
            .is_err()
        );
        let Json(refreshed) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(query())).await);
        assert_eq!(refreshed["slots"][0]["start"], "2026-10-12T09:00");
        let mut longer = details(pid, proc);
        longer.duration_minutes = 540;
        let _ = ok(edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Edit {
                revision: 1,
                details: longer,
            }),
        )
        .await);
        assert!(
            slots(State(db.clone()), Path(id), axum::extract::Query(query()))
                .await
                .is_err()
        );
        let mut q = query();
        q.revision = 2;
        let Json(long_slots) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(q)).await);
        assert_eq!(long_slots["slots"].as_array().unwrap().len(), 1);
        assert_eq!(long_slots["slots"][0]["end"], "2026-10-12T18:00");
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "appointments")).len(), 1);
    }
    #[tokio::test]
    async fn queue_booking_cancellation_rebooking_and_completion_preserve_links() {
        let (db, pid, proc) = fixture();
        let (_, Json(entry)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(details(pid, proc)),
        )
        .await);
        let id = entry["id"].as_i64().unwrap();
        let request = |revision, start: &str| Book {
            revision,
            start: start.into(),
            provider: "Dr. Morgan".into(),
            secondary_provider: None,
            is_hygiene: None,
            is_mirrored: None,
            pattern: None,
            pattern_secondary: None,
            time_locked: None,
            operatory: "Room 1".into(),
        };
        let Json(booked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(1, "2026-10-12T09:00")),
        )
        .await);
        let aid = booked["appointment"]["id"].as_i64().unwrap();
        assert_eq!(booked["appointment"]["end"], "2026-10-12T09:45");
        assert_eq!(booked["appointment"]["procedure_ids"], json!([proc]));
        assert!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(1, "2026-10-12T11:00"))
            )
            .await
            .is_err()
        );
        let Json(cancelled) = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), aid)),
            HeaderMap::new(),
            Json(json!({"status":"cancelled","expected_appointment":booked["appointment"]})),
        )
        .await);
        assert_eq!(cancelled["status"], "cancelled");
        {
            let c = ok(lock(&db));
            let returned = ok(record(&c, "appointment_queue", id));
            assert_eq!(returned["status"], "unscheduled");
            assert_eq!(returned["revision"], 3);
        }
        assert!(
            super::super::update(
                State(db.clone()),
                Path(("appointments".into(), aid)),
                HeaderMap::new(),
                Json(json!({"status":"scheduled","expected_appointment":cancelled}))
            )
            .await
            .is_err()
        );
        let Json(rebooked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(3, "2026-10-13T09:00")),
        )
        .await);
        let next = rebooked["appointment"]["id"].as_i64().unwrap();
        assert_ne!(aid, next);
        assert!(
            super::super::update(
                State(db.clone()),
                Path(("appointments".into(), next)),
                HeaderMap::new(),
                Json(json!({"procedure_ids":[],"expected_appointment":rebooked["appointment"]}))
            )
            .await
            .is_err()
        );
        let _ = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), next)),
            HeaderMap::new(),
            Json(json!({"status":"completed","expected_appointment":rebooked["appointment"]})),
        )
        .await);
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "appointment_queue", id))["status"],
            "completed"
        );
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
    }
    #[tokio::test]
    async fn conflicts_roll_back_and_unschedule_requires_the_reviewed_appointment() {
        let (db, pid, proc) = fixture();
        let a = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "appointments",
                json!({"patient_id":pid,"start":"2026-10-12T09:00","end":"2026-10-12T09:45","procedure_ids":[proc]}),
            ))
        };
        let (_, Json(entry)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(details(pid, proc)),
        )
        .await);
        let id = entry["id"].as_i64().unwrap();
        let result = book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Book {
                revision: 1,
                start: "2026-10-12T09:15".into(),
                provider: "Dr. Morgan".into(),
                secondary_provider: None,
                is_hygiene: None,
                is_mirrored: None,
                pattern: None,
                pattern_secondary: None,
                time_locked: None,
                operatory: "Room 1".into(),
            }),
        )
        .await;
        assert!(result.is_err());
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "appointment_queue", id)), entry);
            assert_eq!(ok(list(&c, "appointments")).len(), 1);
        }
        let aid = a["id"].as_i64().unwrap();
        let mut stale = a.clone();
        stale["reason"] = json!("Changed");
        assert!(
            unschedule(
                State(db.clone()),
                Path(aid),
                HeaderMap::new(),
                Json(Unschedule {
                    expected: stale,
                    reason: "Cannot attend".into()
                })
            )
            .await
            .is_err()
        );
        let Json(result) = ok(unschedule(
            State(db.clone()),
            Path(aid),
            HeaderMap::new(),
            Json(Unschedule {
                expected: a,
                reason: "Cannot attend".into(),
            }),
        )
        .await);
        assert_eq!(result["entry"]["status"], "unscheduled");
        assert_eq!(result["appointment"]["status"], "cancelled");
        assert_eq!(result["entry"]["procedure_ids"], json!([proc]));
        assert!(
            unschedule(
                State(db.clone()),
                Path(aid),
                HeaderMap::new(),
                Json(Unschedule {
                    expected: result["appointment"].clone(),
                    reason: "Repeat".into()
                })
            )
            .await
            .is_err()
        );
    }
    #[tokio::test]
    async fn unschedule_accepts_the_defaulted_state_snapshot_of_a_legacy_visit() {
        let (db, pid, proc) = fixture();
        let aid = {
            let c = ok(lock(&db));
            let mut a = ok(insert(
                &c,
                "appointments",
                json!({"patient_id":pid,"start":"2026-10-12T09:00","end":"2026-10-12T09:45","procedure_ids":[proc]}),
            ));
            let id = a["id"].as_i64().unwrap();
            a.as_object_mut().unwrap().remove("priority");
            a.as_object_mut().unwrap().remove("confirmation");
            ok(save(&c, "appointments", id, &a));
            id
        };
        let Json(state) = ok(super::super::state(State(db.clone())).await);
        let expected = state["appointments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == aid)
            .unwrap()
            .clone();
        assert_eq!(expected["priority"], "normal");
        assert_eq!(expected["confirmation"], "unconfirmed");
        let Json(result) = ok(unschedule(
            State(db.clone()),
            Path(aid),
            HeaderMap::new(),
            Json(Unschedule {
                expected,
                reason: "Patient requested a later visit".into(),
            }),
        )
        .await);
        assert_eq!(result["appointment"]["status"], "cancelled");
        assert_eq!(result["entry"]["priority"], "normal");
        assert_eq!(result["entry"]["procedure_ids"], json!([proc]));
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "appointments", aid)), result["appointment"]);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn generic_edit_of_legacy_visit_requires_its_current_defaulted_snapshot() {
        let (db, pid, proc) = fixture();
        let aid = {
            let c = ok(lock(&db));
            let mut a = ok(insert(
                &c,
                "appointments",
                json!({"patient_id":pid,"start":"2026-10-12T09:00","end":"2026-10-12T09:45","procedure_ids":[proc]}),
            ));
            let id = a["id"].as_i64().unwrap();
            a.as_object_mut().unwrap().remove("priority");
            a.as_object_mut().unwrap().remove("confirmation");
            ok(save(&c, "appointments", id, &a));
            id
        };
        let Json(state) = ok(super::super::state(State(db.clone())).await);
        let expected = state["appointments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == aid)
            .unwrap()
            .clone();
        assert_eq!(expected["priority"], "normal");
        assert_eq!(expected["confirmation"], "unconfirmed");
        for (patch, status) in [
            (
                json!({"reason":"Missing snapshot"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                json!({"reason":"Empty snapshot","expected_appointment":{}}),
                StatusCode::CONFLICT,
            ),
        ] {
            let error = super::super::update(
                State(db.clone()),
                Path(("appointments".into(), aid)),
                HeaderMap::new(),
                Json(patch),
            )
            .await
            .expect_err("an absent or empty snapshot must not permit an edit");
            assert_eq!(error.0, status);
        }
        let Json(changed) = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), aid)),
            HeaderMap::new(),
            Json(json!({"reason":"Another staff member changed this visit","expected_appointment":expected})),
        )
        .await);
        assert_eq!(changed["priority"], "normal");
        assert_eq!(changed["confirmation"], "unconfirmed");
        assert!(changed.get("expected_appointment").is_none());
        let error = super::super::update(
            State(db.clone()),
            Path(("appointments".into(), aid)),
            HeaderMap::new(),
            Json(json!({"status":"completed","expected_appointment":expected})),
        )
        .await
        .expect_err("the older defaulted snapshot must reject a competing visible edit");
        assert_eq!(error.0, StatusCode::CONFLICT);
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "appointments", aid)), changed);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn shared_provider_queue_search_booking_and_returns_preserve_reviewed_resources() {
        let (db, pid, proc) = fixture();
        {
            let c = ok(lock(&db));
            for (provider, operatory) in [
                ("Dr. Morgan", "Room 1"),
                ("Alex RDH", "Room 1"),
                ("Alex RDH", "Room 2"),
            ] {
                ok(insert(
                    &c,
                    "schedules",
                    json!({"provider":provider,"operatory":operatory,"start":"2099-01-01T08:00","end":"2099-01-01T12:00"}),
                ));
            }
            let other = ok(insert(&c, "patients", json!({"name":"Other patient"})));
            ok(insert(
                &c,
                "appointments",
                json!({"patient_id":other["id"],"provider":"Alex RDH","operatory":"Room 2","start":"2099-01-01T09:00","end":"2099-01-01T10:00"}),
            ));
        }
        let shared_details = || {
            let mut d = details(pid, proc);
            d.secondary_provider = "Alex RDH".into();
            d.is_hygiene = true;
            d.is_mirrored = true;
            d.pattern = "XXXXXXXXX".into();
            d.pattern_secondary = "XXXXXXXXX".into();
            d
        };
        let (_, Json(created)) =
            ok(create(State(db.clone()), HeaderMap::new(), Json(shared_details())).await);
        let id = created["id"].as_i64().unwrap();
        assert_eq!(
            created["history"][0]["snapshot"]["secondary_provider"],
            "Alex RDH"
        );
        assert_eq!(created["history"][0]["snapshot"]["is_hygiene"], true);
        assert_eq!(created["history"][0]["snapshot"]["is_mirrored"], true);
        let mut revised_details = shared_details();
        revised_details.reason = "Reviewed shared visit".into();
        let Json(revised) = ok(edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Edit {
                revision: 1,
                details: revised_details,
            }),
        )
        .await);
        assert_eq!(
            revised["history"][1]["snapshot"]["secondary_provider"],
            "Alex RDH"
        );
        let query = || Search {
            revision: 2,
            date_from: "2099-01-01".into(),
            date_to: "2099-01-01".into(),
            provider: None,
            secondary_provider: None,
            is_hygiene: None,
            is_mirrored: None,
            pattern: None,
            pattern_secondary: None,
            time_locked: None,
            operatory: None,
            offset: None,
            limit: Some(200),
        };
        let Json(found) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(query())).await);
        assert_eq!(found["entry"]["secondary_provider"], "Alex RDH");
        assert_eq!(found["entry"]["is_hygiene"], true);
        assert_eq!(found["entry"]["is_mirrored"], true);
        assert_eq!(found["entry"]["pattern"], "XXXXXXXXX");
        assert_eq!(found["entry"]["pattern_secondary"], "XXXXXXXXX");
        assert_eq!(found["slots"][0]["start"], "2099-01-01T08:00");
        assert!(
            found["slots"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["end"].as_str().unwrap() <= "2099-01-01T09:00"
                    || s["start"].as_str().unwrap() >= "2099-01-01T10:00")
        );
        let mut clear = query();
        clear.secondary_provider = Some(String::new());
        assert_eq!(
            slots(State(db.clone()), Path(id), axum::extract::Query(clear))
                .await
                .expect_err("mirroring still requires a provider")
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let mut clear = query();
        clear.secondary_provider = Some(String::new());
        clear.is_hygiene = Some(false);
        clear.is_mirrored = Some(false);
        clear.pattern = Some(String::new());
        clear.pattern_secondary = Some(String::new());
        let Json(cleared_search) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(clear)).await);
        assert_eq!(cleared_search["entry"]["secondary_provider"], "");
        assert_eq!(cleared_search["entry"]["is_hygiene"], false);
        assert_eq!(cleared_search["entry"]["is_mirrored"], false);
        assert!(
            cleared_search["slots"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["start"] == "2099-01-01T09:00")
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "appointment_queue", id)), revised);
        }
        let booking = |revision, start: &str| Book {
            revision,
            start: start.into(),
            provider: "Dr. Morgan".into(),
            secondary_provider: None,
            is_hygiene: None,
            is_mirrored: None,
            pattern: None,
            pattern_secondary: None,
            time_locked: None,
            operatory: "Room 1".into(),
        };
        assert_eq!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(booking(2, "2099-01-01T09:00"))
            )
            .await
            .expect_err("second provider is occupied in another room")
            .0,
            StatusCode::CONFLICT
        );
        let Json(booked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(booking(2, "2099-01-01T08:00")),
        )
        .await);
        let aid = booked["appointment"]["id"].as_i64().unwrap();
        for key in [
            "secondary_provider",
            "is_hygiene",
            "is_mirrored",
            "pattern",
            "pattern_secondary",
        ] {
            assert_eq!(booked["appointment"][key], revised[key]);
        }
        let _ = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), aid)),
            HeaderMap::new(),
            Json(json!({"status":"cancelled","expected_appointment":booked["appointment"]})),
        )
        .await);
        {
            let c = ok(lock(&db));
            let returned = ok(record(&c, "appointment_queue", id));
            assert_eq!(returned["revision"], 4);
            for key in [
                "secondary_provider",
                "is_hygiene",
                "is_mirrored",
                "pattern",
                "pattern_secondary",
            ] {
                assert_eq!(returned[key], revised[key]);
                assert_eq!(returned["history"][3]["snapshot"][key], revised[key]);
            }
        }
        let Json(rebooked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(booking(4, "2099-01-01T10:00")),
        )
        .await);
        for key in [
            "secondary_provider",
            "is_hygiene",
            "is_mirrored",
            "pattern",
            "pattern_secondary",
        ] {
            assert_eq!(rebooked["appointment"][key], revised[key]);
        }
        let Json(returned) = ok(unschedule(
            State(db.clone()),
            Path(rebooked["appointment"]["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(Unschedule {
                expected: rebooked["appointment"].clone(),
                reason: "Patient cannot attend".into(),
            }),
        )
        .await);
        for key in [
            "secondary_provider",
            "is_hygiene",
            "is_mirrored",
            "pattern",
            "pattern_secondary",
        ] {
            assert_eq!(returned["entry"][key], revised[key]);
        }
        let mut clear = booking(6, "2099-01-01T09:00");
        clear.secondary_provider = Some(String::new());
        clear.is_hygiene = Some(false);
        clear.is_mirrored = Some(false);
        clear.pattern = Some(String::new());
        clear.pattern_secondary = Some(String::new());
        let Json(cleared) =
            ok(book(State(db.clone()), Path(id), HeaderMap::new(), Json(clear)).await);
        for row in [&cleared["entry"], &cleared["appointment"]] {
            assert_eq!(row["secondary_provider"], "");
            assert_eq!(row["is_hygiene"], false);
            assert_eq!(row["is_mirrored"], false);
            assert_eq!(row["pattern"], "");
            assert_eq!(row["pattern_secondary"], "");
        }
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn queue_pattern_search_overrides_and_stale_booking_preserve_reviewed_intent() {
        let (db, pid, proc) = fixture();
        {
            let c = ok(lock(&db));
            for (provider, room) in [("Dr. Morgan", "Room 1"), ("Alex RDH", "Room 2")] {
                ok(insert(
                    &c,
                    "schedules",
                    json!({"provider":provider,"operatory":room,"start":"2099-01-01T08:00","end":"2099-01-01T12:00"}),
                ));
            }
            let other = ok(insert(
                &c,
                "patients",
                json!({"name":"Segmented provider visit"}),
            ));
            ok(insert(
                &c,
                "appointments",
                json!({"patient_id":other["id"],"provider":"Alex RDH","operatory":"Room 2","start":"2099-01-01T09:00","end":"2099-01-01T09:45","pattern":"///XXX///"}),
            ));
        }
        let patterned = || {
            let mut value = details(pid, proc);
            value.secondary_provider = "Alex RDH".into();
            value.pattern = "XXXXXXXXX".into();
            value.pattern_secondary = "XXXXXXXXX".into();
            value
        };
        let (_, Json(entry)) =
            ok(create(State(db.clone()), HeaderMap::new(), Json(patterned())).await);
        let id = entry["id"].as_i64().unwrap();
        for key in ["pattern", "pattern_secondary"] {
            assert_eq!(entry["history"][0]["snapshot"][key], "XXXXXXXXX");
        }
        let query = || Search {
            revision: 1,
            date_from: "2099-01-01".into(),
            date_to: "2099-01-01".into(),
            provider: None,
            secondary_provider: None,
            is_hygiene: None,
            is_mirrored: None,
            pattern: None,
            pattern_secondary: None,
            time_locked: None,
            operatory: None,
            offset: None,
            limit: Some(200),
        };
        let has_nine = |result: &Value| {
            result["slots"]
                .as_array()
                .unwrap()
                .iter()
                .any(|slot| slot["start"] == "2099-01-01T09:00")
        };
        let Json(full) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(query())).await);
        assert!(!has_nine(&full));
        let mut selected = query();
        selected.pattern_secondary = Some("XXX///XXX".into());
        let Json(open) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(selected)).await);
        assert!(has_nine(&open));
        assert_eq!(open["entry"]["pattern_secondary"], "XXX///XXX");
        assert!(
            open["slots"]
                .as_array()
                .unwrap()
                .iter()
                .all(|slot| slot["pattern_secondary"] == "XXX///XXX")
        );
        let mut cleared = query();
        cleared.pattern = Some(String::new());
        cleared.pattern_secondary = Some(String::new());
        let Json(clear) =
            ok(slots(State(db.clone()), Path(id), axum::extract::Query(cleared)).await);
        assert!(
            !has_nine(&clear),
            "Clearing a pattern restores full-interval occupancy"
        );
        assert_eq!(clear["entry"]["pattern"], "");
        assert_eq!(clear["entry"]["pattern_secondary"], "");
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "appointment_queue", id)), entry);
        }
        let mut changed = patterned();
        changed.pattern_secondary = "XXX///XXX".into();
        let Json(revised) = ok(edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Edit {
                revision: 1,
                details: changed,
            }),
        )
        .await);
        let booking = |revision| Book {
            revision,
            start: "2099-01-01T09:00".into(),
            provider: "Dr. Morgan".into(),
            secondary_provider: None,
            is_hygiene: None,
            is_mirrored: None,
            pattern: None,
            pattern_secondary: None,
            time_locked: None,
            operatory: "Room 1".into(),
        };
        assert_eq!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(booking(1))
            )
            .await
            .expect_err("Changed provider time invalidates the older queue revision")
            .0,
            StatusCode::CONFLICT
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "appointment_queue", id)), revised);
            assert_eq!(ok(list(&c, "appointments")).len(), 1);
        }
        let Json(booked) = ok(book(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(booking(2)),
        )
        .await);
        assert_eq!(booked["appointment"]["pattern"], "XXXXXXXXX");
        assert_eq!(booked["appointment"]["pattern_secondary"], "XXX///XXX");
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn queue_patterns_reject_invalid_symbols_lengths_durations_and_types() {
        let (db, pid, proc) = fixture();
        for (duration, pattern, secondary, second_provider) in [
            (45, "XXXXXXXX", "", ""),
            (46, "XXXXXXXXX", "", ""),
            (45, "XXXXXXXXx", "", ""),
            (45, "XXXXXXXXé", "", ""),
            (45, " XXXXXXXX", "", ""),
            (45, "", "XXXXXXXXX", ""),
            (45, "XXXXXXXXX", "XXXXXXXX", "Alex RDH"),
        ] {
            let mut value = details(pid, proc);
            value.duration_minutes = duration;
            value.pattern = pattern.into();
            value.pattern_secondary = secondary.into();
            value.secondary_provider = second_provider.into();
            assert_eq!(
                create(State(db.clone()), HeaderMap::new(), Json(value))
                    .await
                    .expect_err("Malformed provider-time intent must reject before saving")
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        let details = json!({"patient_id":pid,"reason":"Queued visit","duration_minutes":45,"provider":"Dr. Morgan","operatory":"Room 1","priority":"normal","procedure_ids":[proc]});
        let book = json!({"revision":1,"start":"2099-01-01T09:00","provider":"Dr. Morgan","operatory":"Room 1"});
        let search = json!({"revision":1,"date_from":"2099-01-01","date_to":"2099-01-01"});
        for key in ["pattern", "pattern_secondary"] {
            for wrong in [Value::Null, json!(true), json!(1), json!([])] {
                for (kind, base) in [("details", &details), ("book", &book), ("search", &search)] {
                    let mut body = base.clone();
                    body[key] = wrong.clone();
                    assert!(
                        match kind {
                            "details" => serde_json::from_value::<Details>(body).is_err(),
                            "book" => serde_json::from_value::<Book>(body).is_err(),
                            _ => serde_json::from_value::<Search>(body).is_err(),
                        },
                        "{kind} must reject explicit invalid {key}"
                    );
                }
            }
        }
        let c = ok(lock(&db));
        assert!(ok(list(&c, "appointment_queue")).is_empty());
        assert!(ok(list(&c, "appointments")).is_empty());
    }
    #[tokio::test]
    async fn legacy_queue_booking_defaults_absent_secondary_preferences() {
        let (db, pid, proc) = fixture();
        let (_, Json(entry)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(details(pid, proc)),
        )
        .await);
        let id = entry["id"].as_i64().unwrap();
        {
            let c = ok(lock(&db));
            let mut legacy = entry.clone();
            for key in [
                "secondary_provider",
                "is_hygiene",
                "is_mirrored",
                "pattern",
                "pattern_secondary",
            ] {
                legacy.as_object_mut().unwrap().remove(key);
            }
            ok(save(&c, "appointment_queue", id, &legacy));
        }
        let request: Book = serde_json::from_value(json!({"revision":1,"start":"2099-01-01T09:00","provider":"Dr. Morgan","operatory":"Room 1"})).unwrap();
        let Json(booked) =
            ok(book(State(db.clone()), Path(id), HeaderMap::new(), Json(request)).await);
        for row in [&booked["entry"], &booked["appointment"]] {
            assert_eq!(row["secondary_provider"], "");
            assert_eq!(row["is_hygiene"], false);
            assert_eq!(row["is_mirrored"], false);
            assert_eq!(row["pattern"], "");
            assert_eq!(row["pattern_secondary"], "");
        }
    }
    #[tokio::test]
    async fn queue_validation_rejects_cross_patient_completed_and_stale_edits() {
        let (db, pid, proc) = fixture();
        let other = {
            let c = ok(lock(&db));
            ok(insert(&c, "patients", json!({"name":"Other"})))["id"]
                .as_i64()
                .unwrap()
        };
        assert!(
            create(
                State(db.clone()),
                HeaderMap::new(),
                Json(details(other, proc))
            )
            .await
            .is_err()
        );
        let (_, Json(entry)) = ok(create(
            State(db.clone()),
            HeaderMap::new(),
            Json(details(pid, proc)),
        )
        .await);
        let id = entry["id"].as_i64().unwrap();
        assert!(
            edit(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(Edit {
                    revision: 0,
                    details: details(pid, proc)
                })
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            ok(complete_procedure(&c, proc, None));
        }
        assert!(
            book(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(Book {
                    revision: 1,
                    start: "2026-10-12T09:00".into(),
                    provider: "Dr. Morgan".into(),
                    secondary_provider: None,
                    is_hygiene: None,
                    is_mirrored: None,
                    pattern: None,
                    pattern_secondary: None,
                    time_locked: None,
                    operatory: "Room 1".into()
                })
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        let completed = ok(record(&c, "appointment_queue", id));
        assert_eq!(completed["status"], "completed");
        assert_eq!(completed["completion_basis"], "all_attached_treatment");
        let revision = completed["revision"].clone();
        ok(complete_procedure(&c, proc, None));
        assert_eq!(
            ok(record(&c, "appointment_queue", id))["revision"],
            revision
        );
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
    }
}
