//! One chronological view over signed entries, including late corrections.
//! The visit and source evaluation stay attached to the case. No timings
//! are inferred from the schedule or used to calculate charges.
use super::*;
use std::collections::BTreeMap;
pub(super) mod administration;
pub(super) mod disposition;
pub(super) mod monitor;
mod observations;
mod order;
mod recovery;
mod report;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(observations::routes())
        .merge(recovery::routes())
        .merge(report::routes())
        .merge(disposition::routes())
        .merge(administration::routes())
        .merge(monitor::routes())
        .route("/api/surgery/time", post(sign))
        .route(
            "/surgery-time.js",
            asset(
                "text/javascript",
                include_str!("../../static/surgery-time.js"),
            ),
        )
}
pub(crate) fn guard(c: &Connection, id: i64, before: &Value, after: &Value) -> ApiResult<()> {
    if attended(after)
        && [
            "patient_id",
            "start",
            "end",
            "operatory",
            "provider",
            "office_id",
        ]
        .iter()
        .all(|k| before[*k] == after[*k])
    {
        return Ok(());
    }
    if !attended(before) {
        return Ok(());
    }
    let linked:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE kind=? AND json_extract(data,'$.appointment_id')=? AND json_extract(data,'$.timing.timeout') IS NOT NULL)",params![CASE,id],|r|r.get(0))?;
    if linked {
        return Err(conflict(
            "This visit has signed surgical documentation. Keep the patient, visit, team, room and attendance intact.",
        ));
    }
    Ok(())
}
pub(crate) fn attended(v: &Value) -> bool {
    active(v)
        && (v["status"] == "completed" || v["arrived_at"].is_string() || v["seated_at"].is_string())
}
pub(super) fn active_entries(c: &Connection, case: &Value) -> ApiResult<BTreeMap<i64, Value>> {
    let mut items = BTreeMap::new();
    for r in list(c, EVENT)?
        .into_iter()
        .filter(|r| r["case_id"] == case["id"] && r["at"].is_string())
    {
        if let Some(key) = r["supersedes_id"].as_i64() {
            items.remove(&key);
        }
        if r["void"] != true {
            items.insert(integer(&r, "id")?, r);
        }
    }
    Ok(items)
}
pub(super) fn checked_time(case: &Value, s: &str) -> ApiResult<NaiveDateTime> {
    let at = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M")
        .map_err(|_| bad("Enter the local date and time, including minutes."))?;
    let day = date(case, "visit_date")?;
    if s != at.format("%Y-%m-%dT%H:%M").to_string()
        || at > Local::now().naive_local()
        || at.date() < day
        || at.date() > day + chrono::Duration::days(1)
    {
        return Err(bad(
            "Record a past time on the visit day or the following day.",
        ));
    }
    Ok(at)
}
fn checked_patient(c: &Connection, case: &Value, v: &Value) -> ApiResult<Value> {
    let pid = integer(case, "patient_id")?;
    let p = record(c, "patients", pid)?;
    if p["status"] != "active" || v["identity"] != json!({"name":p["name"],"dob":p["dob"]}) {
        return Err(conflict(
            "Patient details changed. Review the current chart.",
        ));
    }
    if case["stage"] == "hold" || case["evaluation_id"] != v["evaluation_id"] {
        return Err(conflict(
            "Review the current surgical evaluation and any hold before recording times.",
        ));
    }
    let a = on_patient(c, pid, "appointments", integer(case, "appointment_id")?)?;
    if !attended(&a) {
        return Err(conflict(
            "Check attendance on the appointment before documenting surgical times.",
        ));
    }
    on_patient(c, pid, EVENT, integer(case, "evaluation_id")?)
}
fn verify_start(c: &Connection, e: &Value, team: &Value) -> ApiResult<String> {
    let mut snapshot = e.clone();
    snapshot["selected_services"] = e["services"].clone();
    let current = evidence::capture(c, &snapshot)?;
    if current.as_object().unwrap().iter().any(|(k, v)| e[k] != *v) {
        return Err(conflict(
            "The chart changed. Review and revise the evaluation before logging the visit.",
        ));
    }
    if e["evaluation"]["method"] == "pending" {
        return Err(conflict(
            "Review the planned anesthesia before recording the time out.",
        ));
    }
    object(
        team,
        &["surgeon", "anesthesia", "assistants", "witness", "reviewed"],
    )?;
    if team["reviewed"] != true {
        return Err(bad(
            "Confirm review of the patient, site, procedure and selected evidence.",
        ));
    }
    let mut summary = vec![format!("Surgeon · {}", input(team, "surgeon", 150, true)?)];
    for (k, label, max) in [
        ("anesthesia", "Anesthesia provider", 150),
        ("assistants", "Other team members", 1000),
        ("witness", "Review participants", 500),
    ] {
        let value = input(team, k, max, k == "witness")?;
        if !value.is_empty() {
            summary.push(format!("{label} · {value}"));
        }
    }
    Ok(summary.join("\n"))
}
const MILESTONES: [(&str, &str); 8] = [
    ("timeout", "Team time out"),
    ("anesthesia_start", "Anesthesia started"),
    ("anesthesia_end", "Anesthesia ended"),
    ("surgery_start", "Surgery started"),
    ("surgery_end", "Surgery ended"),
    ("pause", "Attendance break"),
    ("recovery", "Transfer to recovery"),
    ("note", "Timed note"),
];
fn details(c: &Connection, case: &Value, eval: &Value, v: &Value) -> ApiResult<Value> {
    let key = text(v, "action")?;
    let label = MILESTONES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, x)| *x)
        .ok_or_else(|| bad("Choose a surgical time entry."))?;
    let at = text(v, "at")?;
    let when = checked_time(case, at)?;
    let notes = input(v, "notes", 3000, matches!(key, "pause" | "note"))?;
    let mut lines = vec![format!("{} · {label}", at.replace('T', " "))];
    let mut item =
        json!({"action":key,"title":label,"at":at,"service_date":when.date(),"notes":notes});
    if key == "timeout" {
        if when.date() != date(case, "visit_date")? {
            return Err(bad("Record the team time out on the appointment date."));
        }
        let team = &v["team"];
        lines.push(verify_start(c, eval, team)?);
        item["team"] = team.clone();
    } else if !v["team"].is_null() {
        return Err(bad("Record the team on the time out."));
    }
    if key == "pause" {
        let to = text(v, "until")?;
        let end = checked_time(case, to)?;
        if end <= when {
            return Err(bad("Enter a return time after the break started."));
        }
        let minutes = (end - when).num_minutes();
        lines.push(format!(
            "Returned · {} · {minutes} min",
            to.replace('T', " ")
        ));
        item["until"] = json!(to);
        item["minutes"] = json!(minutes);
    } else if !v["until"].is_null() {
        return Err(bad("Return times are only used for breaks."));
    }
    if !notes.is_empty() {
        lines.push(notes.to_string());
    }
    item["surgery_summary"] = json!(lines.join("\n"));
    Ok(item)
}
fn change<'a>(items: &'a BTreeMap<i64, Value>, v: &Value) -> ApiResult<Option<&'a Value>> {
    if v["supersedes_id"].is_null() {
        if v["action"] == "retract" || !input(v, "reason", 1000, false)?.is_empty() {
            return Err(bad("Choose a current entry before recording a correction."));
        }
        return Ok(None);
    }
    input(v, "reason", 1000, true)?;
    let old = items
        .get(&integer(v, "supersedes_id")?)
        .ok_or_else(|| conflict("Review the current timeline entry before correcting it."))?;
    if v["action"] != "retract" && v["action"] != old["action"] {
        return Err(bad(
            "Keep the original kind of entry or retract it separately.",
        ));
    }
    Ok(Some(old))
}
fn stamp(item: &mut Value, case: &Value, v: &Value, fp: String) -> ApiResult<()> {
    item["patient_id"] = case["patient_id"].clone();
    item["appointment_id"] = case["appointment_id"].clone();
    item["case_id"] = case["id"].clone();
    item["evaluation_id"] = case["evaluation_id"].clone();
    item["identity"] = v["identity"].clone();
    item["provider"] = case["surgeon"].clone();
    item["supersedes_id"] = v["supersedes_id"].clone();
    item["reason"] = json!(input(v, "reason", 1000, false)?);
    item["fingerprint"] = json!(fp);
    item["request_id"] = v["request_id"].clone();
    Ok(())
}
fn stage(timing: &Value) -> &'static str {
    if timing.is_null() {
        "evaluation"
    } else if timing["recovery"].is_string() {
        "recovery"
    } else {
        "procedure"
    }
}
fn update(c: &Connection, case: &mut Value, timing: Value) -> ApiResult<()> {
    case["revision"] = json!(integer(case, "revision")? + 1);
    case["stage"] = json!(stage(&timing));
    case["timing"] = timing;
    save_case(c, case)
}
fn append(
    c: &Connection,
    case: &mut Value,
    mut items: BTreeMap<i64, Value>,
    mut item: Value,
) -> ApiResult<Value> {
    if let Some(id) = item["supersedes_id"].as_i64() {
        items.remove(&id);
    }
    if item["void"] != true {
        // Validate the prospective timeline before allocating a record id.
        items.insert(-1, item.clone());
    }
    let mut timing = order::build(&items)?;
    pathology::guard_timing(c, integer(case, "id")?, &timing)?;
    item["stage"] = json!(stage(&timing));
    let saved = create(c, EVENT, item)?;
    if timing["source_id"] == -1 {
        timing["source_id"] = saved["id"].clone();
    }
    update(c, case, timing)?;
    Ok(saved)
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let remove = v["action"] == "retract";
    let mut fields = vec![
        "action",
        "case_id",
        "patient_id",
        "revision",
        "evaluation_id",
        "supersedes_id",
        "reason",
        "identity",
        "request_id",
        "confirm",
    ];
    if !remove {
        fields.extend(["at", "until", "team", "notes"]);
    }
    object(&v, &fields)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let mut case = active_case(&tx, &v)?;
    let eval = checked_patient(&tx, &case, &v)?;
    let items = active_entries(&tx, &case)?;
    let previous = change(&items, &v)?;
    let mut item = if remove {
        let previous = previous.ok_or_else(|| bad("Choose an entry to retract."))?;
        json!({"title":format!("Retracted · {}",text(previous,"title")?),"action":"retract","void":true,"at":previous["at"],"service_date":previous["service_date"],
    "surgery_summary":format!("Retracted #{} · {}",previous["id"],text(previous,"title")?)})
    } else {
        details(&tx, &case, &eval, &v)?
    };
    stamp(&mut item, &case, &v, fp)?;
    let saved = append(&tx, &mut case, items, item)?;
    tx.commit()?;
    Ok(Json(saved))
}
/// Clinical assessments share the same visit, version and signature guards.
/// Validate corrections against the whole timeline inside one transaction.
fn record_observation(
    db: &Db,
    v: &Value,
    action: &str,
    additional: &[&str],
    build: impl FnOnce(&Connection, &Value, &BTreeMap<i64, Value>, Option<&Value>) -> ApiResult<Value>,
) -> ApiResult<Json<Value>> {
    let mut keys = vec![
        "case_id",
        "patient_id",
        "identity",
        "action",
        "supersedes_id",
        "evaluation_id",
        "revision",
        "reason",
        "at",
        "confirm",
        "request_id",
    ];
    keys.extend_from_slice(additional);
    object(v, &keys)?;
    if v["action"] != action {
        return Err(bad("Choose the matching type of entry."));
    }
    let mut c = lock(db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, v)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let mut case = active_case(&tx, v)?;
    checked_patient(&tx, &case, v)?;
    let items = active_entries(&tx, &case)?;
    let superseded = change(&items, v)?;
    let mut item = build(&tx, &case, &items, superseded)?;
    stamp(&mut item, &case, v, fp)?;
    let saved = append(&tx, &mut case, items, item)?;
    tx.commit()?;
    Ok(Json(saved))
}
