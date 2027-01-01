//! Staff worklist for recall attempts and patients overdue for a return.
//! One contact per patient, even if several recall cycles are open.
use super::*;
use chrono::{Days, Months};
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, optional};
const POLICIES: &str = "return_policies";
const LOG: &str = "return_events";
const RUNS: &str = "return_batches";
pub(super) const RECORDS: &[&str] = &[POLICIES, LOG, RUNS];
pub(super) const GLOBAL: &[&str] = &[POLICIES, RUNS];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/retention.js",
            asset("text/javascript", include_str!("../static/retention.js")),
        )
        .route(
            "/retention.css",
            asset("text/css", include_str!("../static/retention.css")),
        )
        .route("/api/retention/queue", get(queue))
        .route("/api/retention/policy", post(policy))
        .route("/api/retention/record", post(record_attempts))
}
fn rules(c: &Connection) -> ApiResult<Value> {
    Ok(list(c, POLICIES)?
        .pop()
        .unwrap_or_else(|| json!({"id":null,"ahead":30,"lapsed":18,"retry":14,"limit":3})))
}
async fn policy(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["prior_id", "ahead", "lapsed", "retry", "limit"])?;
    for (k, lo, hi) in [
        ("ahead", 0, 180),
        ("lapsed", 3, 120),
        ("retry", 1, 365),
        ("limit", 1, 20),
    ] {
        if !(lo..=hi).contains(&integer(&v, k)?) {
            return Err(bad(&format!("{k} must be between {lo} and {hi}")));
        }
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if v["prior_id"] != rules(&tx)?["id"] {
        return Err(conflict("Policy changed. Refresh first."));
    }
    let rule = create(&tx, POLICIES, v)?;
    tx.commit()?;
    Ok(Json(rule))
}
fn in_force(event: &Value, day: NaiveDate) -> bool {
    matches!(event["status"].as_str(), Some("stopped" | "limit"))
        || event["next_day"]
            .as_str()
            .is_some_and(|d| d > day.to_string().as_str())
}
/// A staff pause must also stop previously prepared reminder drafts.
pub(super) fn holds(c: &Connection, day: NaiveDate) -> ApiResult<BTreeSet<i64>> {
    let mut held = BTreeSet::new();
    for item in list(c, LOG)? {
        let pause = in_force(&item, day);
        for id in item["recall_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
        {
            if pause {
                held.insert(id);
            } else {
                held.remove(&id);
            }
        }
    }
    Ok(held)
}
#[derive(Default)]
struct Timeline {
    due: Vec<Value>,
    next: Option<NaiveDateTime>,
    last: Option<(NaiveDate, i64)>,
    events: Vec<Value>,
    preferences: Value,
    contacts: Vec<Value>,
    has_cycle: bool,
    site_id: Value,
}
fn schedules(c: &Connection, now: NaiveDateTime) -> ApiResult<BTreeMap<i64, Timeline>> {
    let mut group: BTreeMap<i64, Timeline> = BTreeMap::new();
    for kind in [
        "recalls",
        "appointments",
        "patient_sites",
        LOG,
        "reminder_settings",
        "communications",
    ] {
        for row in list(c, kind)? {
            let Some(pid) = row["patient_id"].as_i64() else {
                continue;
            };
            let t = group.entry(pid).or_default();
            match kind {
                "recalls" if row["status"] == "due" => t.due.push(row),
                "recalls" if matches!(row["status"].as_str(), Some("scheduled" | "disabled")) => {
                    t.has_cycle = true
                }
                "patient_sites" if date(&row, "effective")? <= now.date() => {
                    t.site_id = row["site_id"].clone()
                }
                "appointments" if row["status"] == "completed" => {
                    let at = timestamp(&row, "start")?;
                    let day = at.date();
                    if at <= now && t.last.is_none_or(|d| d.0 <= day) {
                        t.last = Some((day, integer(&row, "id")?))
                    }
                }
                "appointments" if active(&row) && timestamp(&row, "end")? > now => {
                    let start = timestamp(&row, "start")?;
                    if t.next.is_none_or(|d| d > start) {
                        t.next = Some(start)
                    }
                }
                LOG => t.events.push(row),
                "reminder_settings" => t.preferences = row,
                "communications"
                    if row["direction"] == "outbound"
                        && row["recall_id"].is_i64()
                        && row["reminder_item_id"].is_i64() =>
                {
                    t.contacts.push(row)
                }
                _ => {}
            }
        }
    }
    Ok(group)
}
fn day_after(day: NaiveDate, count: i64) -> ApiResult<NaiveDate> {
    day.checked_add_days(Days::new(count as u64))
        .ok_or_else(|| bad("Invalid follow-up date"))
}
fn since(r: &Value) -> ApiResult<NaiveDate> {
    clinical_history::clinical_day(text(r, "created_at")?)
        .ok_or_else(|| bad("Invalid communication date"))
}
fn matches_cycle(event: &Value, ids: &BTreeSet<i64>, last: Option<i64>) -> bool {
    let recalls = event["recall_ids"].as_array().into_iter().flatten();
    if ids.is_empty() {
        return recalls.count() == 0 && event["last_visit_id"].as_i64() == last;
    }
    recalls
        .filter_map(Value::as_i64)
        .any(|id| ids.contains(&id))
}
fn worklist(c: &Connection) -> ApiResult<Value> {
    let now = Local::now().naive_local();
    let day = now.date();
    let policy = rules(c)?;
    let through = day_after(day, integer(&policy, "ahead")?)?;
    let threshold = day
        .checked_sub_months(Months::new(integer(&policy, "lapsed")? as u32))
        .ok_or_else(|| bad("Invalid lapse threshold"))?;
    let delay = integer(&policy, "retry")?;
    let limit = integer(&policy, "limit")? as usize;
    let mut schedules = schedules(c, now)?;
    let office = office::portal_contact(c)?;
    let mut sites = BTreeMap::new();
    for site in list(c, "office_sites")? {
        sites.insert(integer(&site, "id")?, site["name"].clone());
    }
    let mut items = vec![];
    for p in list(c, "patients")? {
        if !matches!(p["status"].as_str(), None | Some("active" | "inactive")) {
            continue;
        }
        let pid = integer(&p, "id")?;
        let Some(mut t) = schedules.remove(&pid) else {
            continue;
        };
        t.due
            .sort_by(|a, b| a["due_date"].as_str().cmp(&b["due_date"].as_str()));
        let lapse =
            t.last.is_some_and(|entry| entry.0 <= threshold) && t.due.is_empty() && !t.has_cycle;
        let mut due = vec![];
        let mut ids = BTreeSet::new();
        for r in t.due {
            if date(&r, "due_date")? <= through {
                ids.insert(integer(&r, "id")?);
                due.push(json!({"id":r["id"],"kind":r["kind"],"due":r["due_date"],"revision":r["revision"]}));
            }
        }
        if due.is_empty() && !lapse {
            continue;
        }
        let last_id = t.last.map(|v| v.1);
        let mut attempts = 0;
        let mut last_event = Value::Null;
        let mut last_date = None;
        let mut last_id_in_series = 0;
        let mut history = vec![];
        for event in t.events.iter().filter(|e| matches_cycle(e, &ids, last_id)) {
            if event["outcome"] == "reset" {
                attempts = 0;
                last_date = None;
                last_id_in_series = integer(event, "id")?
            }
            if event["communication_id"].is_i64() {
                attempts += 1;
                last_date = Some(since(event)?);
            }
            history.push(json!({"action":event["outcome"],"date":event["created_at"],"channel":event["channel"],"staff":event["recorded_by"]["name"],"note":event["note"],"next":event["next_day"]}));
            last_event = event.clone();
        }
        for log in &t.contacts {
            if !ids.contains(&integer(log, "recall_id")?) {
                continue;
            }
            if integer(log, "id")? > last_id_in_series {
                attempts += 1;
                let at = since(log)?;
                last_date = Some(last_date.map_or(at, |v| v.max(at)));
            }
            history.push(json!({"action":log["outcome"],"date":log["created_at"],"channel":log["channel"],"staff":log["recorded_by"]["name"],"note":"Reminder workflow"}));
        }
        history.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
        let mut next = last_date.map(|d| day_after(d, delay)).transpose()?;
        if let Some(until) = last_event["next_day"].as_str() {
            let date = canonical_day(until)?;
            // A confirmed callback can be sooner than the normal spacing.
            if last_event["outcome"] == "callback" && last_date == Some(since(&last_event)?) {
                next = Some(date)
            } else {
                next = Some(next.map_or(date, |v| v.max(date)))
            }
        }
        let mut routes = json!({});
        let mut unavailable = json!({});
        for channel in ["phone", "text", "email", "letter", "portal"] {
            match reminders::recipient(
                &p,
                &t.preferences,
                &json!({"event":"recall","channel":channel}),
                day,
            ) {
                Ok(value) => routes[channel] = json!(value),
                Err(e) => unavailable[channel] = json!(e.1),
            }
        }
        let status = if t.next.is_some() {
            "booked"
        } else if p["status"] == "inactive" {
            "inactive"
        } else if last_event["status"] == "stopped" {
            "stopped"
        } else if routes.as_object().unwrap().is_empty() {
            "blocked"
        } else if last_event["status"] == "limit"
            || attempts >= limit && last_event["outcome"] != "callback"
        {
            "limit"
        } else if next.is_some_and(|d| d > day) {
            "waiting"
        } else {
            "ready"
        };
        let site = t.site_id.as_i64().and_then(|id| sites.get(&id));
        let mut item = json!({"patient_id":pid,"site":site,"name":p["name"],"status":status,"dob":p["dob"],"primary_provider":p["primary_provider"],"preferred":p["recall_preference"],
       "reason":if lapse{"lapsed"}else{"recall"},"due":due,"recall_ids":ids,"last_visit":t.last.map(|v|v.0),"last_visit_id":last_id,"next_visit":t.next,
       "attempts":attempts,"last_attempt":last_date,"next_day":next,"latest_id":last_event["id"],"last_outcome":last_event["outcome"],"day":day,
       "preferences_id":t.preferences["id"],"policy_id":policy["id"],"routes":routes,"unavailable":unavailable,"history":history});
        item["digest"] = json!(sha256_hex(&item.to_string()));
        items.push(item);
    }
    items.sort_by(|a, b| {
        a["due"][0]["due"]
            .as_str()
            .or(a["last_visit"].as_str())
            .cmp(&b["due"][0]["due"].as_str().or(b["last_visit"].as_str()))
            .then(a["name"].as_str().cmp(&b["name"].as_str()))
    });
    Ok(
        json!({"day":day,"through":through,"threshold":threshold,"policy":policy,"rows":items,"office":office}),
    )
}
async fn queue(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    Ok(Json(worklist(&c)?))
}
async fn record_attempts(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    object(
        &v,
        &[
            "request_id",
            "rows",
            "outcome",
            "channel",
            "body",
            "note",
            "next_day",
            "assignee_id",
            "confirm",
        ],
    )?;
    let action = text(&v, "outcome")?;
    choice(
        &v,
        "outcome",
        &[
            "no_answer",
            "message_left",
            "contacted",
            "callback",
            "declined",
            "letter",
            "portal",
            "pause",
            "stop",
            "reset",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Check all the selected patients and the outcome"));
    }
    let selected = v["rows"]
        .as_array()
        .filter(|s| (1..=100).contains(&s.len()))
        .ok_or_else(|| bad("Choose 1–100 patients"))?;
    if selected.len() > 1 && !matches!(action, "letter" | "pause") {
        return Err(bad("Record this outcome on one patient at a time"));
    }
    let contact = !matches!(action, "pause" | "stop" | "reset");
    let channel = optional(&v, "channel")?;
    let note = text(&v, "note")?;
    if note.len() > 1000 {
        return Err(bad("Use a shorter outcome note"));
    }
    if contact {
        let choices: &[&str] = match action {
            "letter" => &["letter"],
            "portal" => &["portal"],
            "no_answer" | "message_left" => &["phone"],
            _ => &["phone", "text", "email"],
        };
        choice(&v, "channel", choices)?;
        if text(&v, "body")?.len() > 4000 {
            return Err(bad("Use a shorter message or record of contact"));
        }
    } else if !channel.is_empty() || !optional(&v, "body")?.is_empty() {
        return Err(bad("Administrative changes have no outgoing message"));
    }
    if action == "callback" && v["assignee_id"].is_null() {
        return Err(bad("Choose a staff member for the callback"));
    }
    if action != "callback" && !v["assignee_id"].is_null() {
        return Err(bad("Only callbacks can have an assignee"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, RUNS, &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    if action == "callback"
        && !team::directory(&tx)?.iter().any(|person| {
            person["id"] == v["assignee_id"]
                && matches!(
                    person["role"].as_str(),
                    Some("admin" | "clinician" | "receptionist")
                )
        })
    {
        return Err(bad(
            "Choose an active staff member who can record the callback",
        ));
    }
    let queue = worklist(&tx)?;
    let policy = &queue["policy"];
    let today = date(&queue, "day")?;
    let next = if matches!(action, "callback" | "pause") {
        let when = canonical_day(text(&v, "next_day")?)?;
        if when <= today {
            return Err(bad("Choose a future return date"));
        }
        Some(when)
    } else {
        if !optional(&v, "next_day")?.is_empty() {
            return Err(bad("Only callbacks and pauses have a chosen return date"));
        }
        if contact && action != "declined" {
            Some(day_after(today, integer(policy, "retry")?)?)
        } else {
            None
        }
    };
    let mut seen = BTreeSet::new();
    let mut created = vec![];
    for input in selected {
        object(input, &["patient_id", "digest"])?;
        let pid = integer(input, "patient_id")?;
        if !seen.insert(pid) {
            return Err(bad("Choose each patient once"));
        }
        let item = queue["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["patient_id"] == pid && r["digest"] == input["digest"])
            .ok_or_else(|| {
                conflict("The return list changed. Refresh and review the patient again.")
            })?;
        let status = text(item, "status")?;
        if action == "reset" {
            if !matches!(status, "waiting" | "limit" | "stopped") {
                return Err(conflict("This patient has no return hold to review"));
            }
        } else if status != "ready" {
            return Err(conflict(
                "Review current booking, consent and recent contact before recording an attempt",
            ));
        }
        let mut communication = Value::Null;
        let mut task = Value::Null;
        if contact {
            if !item["routes"][channel].is_string() {
                return Err(conflict(
                    "This channel is unavailable for the selected patient",
                ));
            }
            if action == "callback" {
                let pending = team::create_task(
                    &tx,
                    json!({"title":"Return patient call","patient_id":pid,"assignee_id":v["assignee_id"],"due_date":next,"details":"Check the return list and contact preferences before calling."}),
                )?;
                task = pending["id"].clone();
            }
            let msg = create(
                &tx,
                "communications",
                json!({"patient_id":pid,"direction":"outbound","channel":channel,
       "subject":"Dental appointment follow-up","body":v["body"],"delivery":if channel=="portal"{"in_portal"}else{"staff_recorded"},"outcome":if channel=="portal"{"posted"}else{action},
       "recall_id":item["recall_ids"][0],"task_id":task}),
            )?;
            communication = msg["id"].clone();
        }
        let status = if matches!(action, "stop" | "declined") {
            "stopped"
        } else if action == "reset" {
            "ready"
        } else if contact
            && action != "callback"
            && integer(item, "attempts")? + 1 >= integer(policy, "limit")?
        {
            "limit"
        } else {
            "waiting"
        };
        let new_day = if status == "waiting" { next } else { None };
        let entry = create(
            &tx,
            LOG,
            json!({"patient_id":pid,"prior_id":item["latest_id"],"recall_ids":item["recall_ids"],"last_visit_id":item["last_visit_id"],"reason":item["reason"],"policy":policy["id"],"channel":channel,
    "communication_id":communication,"task_id":task,"note":note,"status":status,"next_day":new_day,"outcome":action}),
        )?;
        created.push(entry["id"].clone());
    }
    let run = create(&tx, RUNS, json!({"request":v,"items":created}))?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(run)))
}
