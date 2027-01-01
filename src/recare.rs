//! Procedure-triggered, versioned recall types. Enrollment snapshots are local
//! to each open cycle. Disabled or scheduled recalls are never rescheduled here.
use super::*;
use chrono::{Days, Months};
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, create, object, on_patient, optional, past_day, transition};

const TYPES: &str = "recare_types";
const HISTORY: &str = "recare_events";
const BATCH: &str = "recare_batches";
pub(super) const RECORDS: &[&str] = &[TYPES, HISTORY, BATCH];
pub(super) const GLOBAL: &[&str] = &[TYPES, BATCH];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/recare.js",
            asset("text/javascript", include_str!("../static/recare.js")),
        )
        .route(
            "/recare.css",
            asset("text/css", include_str!("../static/recare.css")),
        )
        .route("/api/recare/types", post(set_type))
        .route("/api/recare/types/{id}/archive", post(archive))
        .route("/api/recare/enroll", post(enroll))
        .route("/api/recare/preview", post(preview))
        .route("/api/recare/apply", post(apply))
}
fn interval(v: &Value) -> ApiResult<()> {
    let m = integer(v, "interval_months")?;
    let d = integer(v, "interval_days")?;
    let minutes = integer(v, "duration_minutes")?;
    if !(0..=120).contains(&m)
        || !(0..=366).contains(&d)
        || m + d == 0
        || !(15..=180).contains(&minutes)
        || minutes % 5 != 0
    {
        return Err(bad(
            "Choose a repeat period of 1 day or more and a 15–180 minute appointment in five-minute steps",
        ));
    }
    Ok(())
}
fn due(day: NaiveDate, v: &Value) -> ApiResult<NaiveDate> {
    let months = integer(v, "interval_months")?;
    let days = integer(v, "interval_days")?;
    day.checked_add_months(Months::new(months as u32))
        .and_then(|date| date.checked_add_days(Days::new(days as u64)))
        .ok_or_else(|| bad("Next due date outside supported range"))
}
fn note(v: &Value) -> ApiResult<&str> {
    let note = text(v, "note")?;
    if note.len() > 1000 {
        return Err(bad("Shorten the note to 1,000 bytes"));
    }
    Ok(note)
}
fn root(v: &Value) -> &Value {
    if v["root_id"].is_null() {
        &v["id"]
    } else {
        &v["root_id"]
    }
}
fn active_type(c: &Connection, v: &Value) -> ApiResult<Value> {
    let t = record(c, TYPES, integer(v, "type_id")?)?;
    if t["status"] != "active" {
        return Err(conflict(
            "This recall type changed. Refresh and choose the active version.",
        ));
    }
    Ok(t)
}
async fn set_type(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "name",
            "codes",
            "automatic",
            "duration_minutes",
            "interval_months",
            "interval_days",
            "previous_id",
            "revision",
            "request_id",
        ],
    )?;
    let name = text(&v, "name")?;
    interval(&v)?;
    let entries = v["codes"]
        .as_array()
        .filter(|entries| entries.len() <= 40)
        .ok_or_else(|| bad("Enter up to 40 trigger codes"))?;
    let mut codes = BTreeSet::new();
    for code in entries {
        let key = code.as_str().unwrap_or_default().trim().to_uppercase();
        if key.is_empty()
            || key.len() > 80
            || key.chars().any(char::is_whitespace)
            || !codes.insert(key)
        {
            return Err(bad(
                "Use distinct procedure codes, each up to 80 bytes without spaces",
            ));
        }
    }
    if name.chars().count() > 80
        || !v["automatic"].is_boolean()
        || v["automatic"] == true && codes.is_empty()
    {
        return Err(bad(
            "Use a short type name and choose trigger codes for automatic recalls",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, TYPES, &v)? {
        return Ok(Json(prior));
    }
    let mut base = Value::Null;
    if !v["previous_id"].is_null() {
        let mut previous = record(&tx, TYPES, integer(&v, "previous_id")?)?;
        check_revision(&previous, &v)?;
        if previous["status"] != "active" || previous["name"] != name {
            return Err(conflict(
                "Revise the current type with the same name. Use a separate type for a new name.",
            ));
        }
        base = root(&previous).clone();
        transition(
            &tx,
            TYPES,
            &mut previous,
            json!({"status":"replaced","note":"Settings revised"}),
        )?;
    } else if !v["revision"].is_null() {
        return Err(bad("Choose a previous type before revising"));
    }
    if list(&tx, TYPES)?.iter().any(|t| {
        t["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
            && root(t) != &base
    }) {
        return Err(conflict("This recall type name is already in use"));
    }
    let item = create(
        &tx,
        TYPES,
        json!({
         "name":name,"codes":codes,"automatic":v["automatic"],"duration_minutes":v["duration_minutes"],"interval_months":v["interval_months"],
         "interval_days":v["interval_days"],"root_id":base,"status":"active","events":[],"request":v
        }),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
async fn archive(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["note", "revision"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, TYPES, id)?;
    check_revision(&item, &v)?;
    if item["status"] != "active" {
        return Err(conflict("Type is no longer active"));
    }
    transition(
        &tx,
        TYPES,
        &mut item,
        json!({"status":"archived","note":note(&v)?}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
fn eligible(c: &Connection, pid: i64) -> ApiResult<Value> {
    let p = record(c, "patients", pid)?;
    if !matches!(p["status"].as_str(), Some("active" | "prospective") | None) {
        return Err(conflict("Choose an active patient"));
    }
    Ok(p)
}
fn matches_type(r: &Value, t: &Value) -> bool {
    r["kind"].as_str().is_some_and(|k| {
        k.trim()
            .eq_ignore_ascii_case(t["name"].as_str().unwrap_or_default())
    })
}
fn enrollments(c: &Connection, t: &Value) -> ApiResult<BTreeMap<i64, Value>> {
    let mut latest = BTreeMap::new();
    for mut r in list(c, "recalls")? {
        if !matches_type(&r, t) || r["status"] == "completed" {
            continue;
        }
        recalls::defaults(&mut r);
        let pid = integer(&r, "patient_id")?;
        if r["status"] != "disabled"
            || latest
                .get(&pid)
                .is_none_or(|v: &Value| v["status"] == "disabled")
        {
            latest.insert(pid, r);
        }
    }
    Ok(latest)
}
fn snapshot(t: &Value, values: &Value, last: Option<NaiveDate>, protect: bool) -> Value {
    let custom = ["interval_months", "interval_days", "duration_minutes"]
        .iter()
        .any(|k| values[*k] != t[*k]);
    json!({"type_id":t["id"],"root_id":root(t),"interval_months":values["interval_months"],"interval_days":values["interval_days"],"duration_minutes":values["duration_minutes"],"last_date":last,"custom":custom,"protect":protect})
}
fn log(
    c: &Connection,
    r: &Value,
    before: &Value,
    action: &str,
    source: &Value,
    note: &str,
) -> ApiResult<()> {
    create(
        c,
        HISTORY,
        json!({"patient_id":r["patient_id"],"recall_id":r["id"],"kind":r["kind"],"before":before,"due_date":r["due_date"],"recare":r["recare"],"action":action,"procedure_id":source,"note":note}),
    )?;
    Ok(())
}
fn store(c: &Connection, mut r: Value) -> ApiResult<Value> {
    let Some(id) = r["id"].as_i64() else {
        return insert(c, "recalls", r);
    };
    r["revision"] = json!(integer(&r, "revision")? + 1);
    recalls::validate(c, &r, id)?;
    save(c, "recalls", id, &r)?;
    audit(c, "recare", "recalls", id)?;
    Ok(r)
}
async fn enroll(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "type_id",
            "patient_id",
            "recall_id",
            "revision",
            "interval_months",
            "interval_days",
            "duration_minutes",
            "last_date",
            "due_date",
            "protect",
            "note",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let note = note(&v)?;
    let protect = v["protect"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to protect the next date"))?;
    interval(&v)?;
    let last = if optional(&v, "last_date")?.is_empty() {
        None
    } else {
        Some(past_day(&v, "last_date")?)
    };
    let target = match optional(&v, "due_date")? {
        "" => due(
            last.ok_or_else(|| bad("Enter a last visit or a due date"))?,
            &v,
        )?,
        s => canonical_day(s)?,
    };
    if last.is_some_and(|d| target <= d) {
        return Err(bad("Due date must be after the last service"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    eligible(&tx, pid)?;
    let t = active_type(&tx, &v)?;
    let previous = enrollments(&tx, &t)?.remove(&pid);
    let mut r = if let Some(prev) = previous {
        if prev["id"] != v["recall_id"] || prev["status"] == "scheduled" {
            return Err(conflict(
                "Review the existing recall or change its scheduled appointment first",
            ));
        }
        check_revision(&prev, &v)?;
        prev
    } else {
        if !v["recall_id"].is_null() || !v["revision"].is_null() {
            return Err(conflict("The existing recall changed"));
        }
        json!({"patient_id":pid,"kind":t["name"]})
    };
    let before = r["due_date"].clone();
    r["recare"] = snapshot(&t, &v, last, protect);
    r["due_date"] = json!(target);
    r["interval_months"] = v["interval_months"].clone();
    r["status"] = json!("due");
    let r = store(&tx, r)?;
    log(&tx, &r, &before, "manual", &Value::Null, note)?;
    tx.commit()?;
    Ok(Json(r))
}

pub(super) fn edited(c: &Connection, before: &Value, r: &mut Value) -> ApiResult<()> {
    if !before["recare"].is_object() {
        return Ok(());
    }
    if before["kind"] != r["kind"] || before["interval_months"] != r["interval_months"] {
        return Err(conflict(
            "Use the Recall center to change the repeat interval. A type name cannot be changed on an enrolled recall.",
        ));
    }
    if before["due_date"] != r["due_date"] {
        if let Some(last) = before["recare"]["last_date"].as_str()
            && canonical_day(last)? >= date(r, "due_date")?
        {
            return Err(bad("Due date must be after the last service"));
        }
        r["recare"]["protect"] = json!(true);
    }
    log(
        c,
        r,
        &before["due_date"],
        text(r, "status")?,
        &Value::Null,
        "Recall edited",
    )
}

// Complete exactly one cycle, using the saved interval even if the type has
// since been edited or archived. A booking retains its original instructions.
pub(super) fn advance(
    c: &Connection,
    r: &mut Value,
    day: NaiveDate,
    source: &Value,
    settings: Option<&Value>,
) -> ApiResult<()> {
    let id = integer(r, "id")?;
    let mut meta = settings.unwrap_or(&r["recare"]).clone();
    let target = due(day, &meta)?;
    meta["last_date"] = json!(day);
    meta["protect"] = json!(false);
    r["status"] = json!("completed");
    r["completed_date"] = json!(day);
    r["revision"] = json!(integer(r, "revision")? + 1);
    save(c, "recalls", id, r)?;
    let next = insert(
        c,
        "recalls",
        json!({"patient_id":r["patient_id"],"kind":r["kind"],"previous_recall_id":id,
 "due_date":target,"interval_months":meta["interval_months"],"recare":meta}),
    )?;
    r["next_recall_id"] = next["id"].clone();
    save(c, "recalls", id, r)?;
    audit(c, "complete", "recalls", id)?;
    let action = if source.is_null() {
        "appointment"
    } else {
        "trigger"
    };
    log(
        c,
        &next,
        &r["due_date"],
        action,
        source,
        "Next recall created",
    )
}

fn code_matches(t: &Value, p: &Value) -> bool {
    p["code"].as_str().is_some_and(|s| {
        t["codes"].as_array().is_some_and(|a| {
            a.iter().any(|code| {
                code.as_str()
                    .is_some_and(|k| k.eq_ignore_ascii_case(s.trim()))
            })
        })
    })
}
fn protected(c: &Connection, r: &Value, t: &Value) -> ApiResult<Option<&'static str>> {
    if r["status"] == "scheduled" {
        return Ok(Some("Already booked"));
    }
    if r["status"] == "disabled" {
        return Ok(Some("Disabled"));
    }
    if &r["recare"]["root_id"] != root(t) {
        return Ok(Some("Manual recall. Link the type first."));
    }
    if r["recare"]["protect"] == true {
        return Ok(Some("Date protected"));
    }
    for proc in r["procedure_ids"].as_array().into_iter().flatten() {
        let p = record(
            c,
            "procedures",
            proc.as_i64()
                .ok_or_else(|| bad("Invalid recall procedure"))?,
        )?;
        if p["status"] != "completed" {
            return Ok(Some("Linked treatment outstanding"));
        }
    }
    Ok(None)
}
fn first_cycle(
    c: &Connection,
    t: &Value,
    pid: i64,
    day: NaiveDate,
    procedure_id: &Value,
    action: &str,
) -> ApiResult<Value> {
    let item = insert(
        c,
        "recalls",
        json!({"patient_id":pid,"kind":t["name"],"interval_months":t["interval_months"],"due_date":due(day,t)?,"recare":snapshot(t,t,Some(day),false)}),
    )?;
    log(
        c,
        &item,
        &Value::Null,
        action,
        procedure_id,
        "First recall after completed treatment",
    )?;
    Ok(item)
}
pub(super) fn completed(c: &Connection, p: &Value) -> ApiResult<()> {
    let day = Local::now().date_naive();
    let pid = integer(p, "patient_id")?;
    for t in list(c, TYPES)?
        .into_iter()
        .filter(|t| t["status"] == "active" && t["automatic"] == true && code_matches(t, p))
    {
        match eligible(c, pid) {
            Ok(_) => {}
            Err(e) if e.0 == StatusCode::CONFLICT => continue,
            Err(e) => return Err(e),
        }
        if let Some(mut r) = enrollments(c, &t)?.remove(&pid) {
            if protected(c, &r, &t)?.is_some()
                || r["recare"]["last_date"]
                    .as_str()
                    .is_some_and(|d| d >= day.to_string().as_str())
            {
                continue;
            }
            advance(c, &mut r, day, &p["id"], None)?;
        } else {
            first_cycle(c, &t, pid, day, &p["id"], "trigger")?;
        }
    }
    Ok(())
}
fn comparison(c: &Connection, t: &Value) -> ApiResult<Value> {
    let mut recent = BTreeMap::<i64, (NaiveDate, i64)>::new();
    for p in list(c, "procedures")? {
        if p["status"] != "completed" || !code_matches(t, &p) {
            continue;
        }
        let Some(stamp) = p["completed_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        else {
            continue;
        };
        let candidate = (stamp.with_timezone(&Local).date_naive(), integer(&p, "id")?);
        recent
            .entry(integer(&p, "patient_id")?)
            .and_modify(|old| *old = (*old).max(candidate))
            .or_insert(candidate);
    }
    let existing = enrollments(c, t)?;
    let mut suggestions = vec![];
    let mut excluded = vec![];
    for p in list(c, "patients")? {
        let pid = integer(&p, "id")?;
        let current = existing.get(&pid);
        let last = recent.get(&pid).copied();
        let Some(r) = current.or_else(|| last.map(|_| &Value::Null)) else {
            continue;
        };
        let reason = if !matches!(p["status"].as_str(), None | Some("active" | "prospective")) {
            Some("Inactive patient")
        } else if current.is_some() {
            protected(c, r, t)?
        } else {
            None
        };
        if let Some(reason) = reason {
            excluded.push(json!({"patient_id":pid,"reason":reason}));
            continue;
        }
        let recorded = r["recare"]["last_date"]
            .as_str()
            .map(canonical_day)
            .transpose()?;
        let Some(day) = recorded.max(last.map(|(d, _)| d)) else {
            excluded.push(json!({"patient_id":pid,"reason":"No previous service date"}));
            continue;
        };
        let recent_service = last.is_some_and(|(date, _)| Some(date) > recorded);
        if current.is_some()
            && !recent_service
            && (r["recare"]["type_id"] == t["id"] || r["recare"]["custom"] == true)
        {
            continue;
        }
        let values = if r["recare"]["custom"] == true {
            &r["recare"]
        } else {
            t
        };
        let action = if current.is_none() {
            "enroll"
        } else if recent_service {
            "advance"
        } else {
            "recalculate"
        };
        suggestions.push(json!({"patient_id":pid,"name":p["name"],"recall_id":r["id"],"previous_due":r["due_date"],"revision":r["revision"],
     "type_id":t["id"],"last_date":day,"procedure_id":last.filter(|(d,_)|*d==day).map(|(_,id)|id),"due_date":due(day,values)?,
     "action":action,"recare":snapshot(t,values,Some(day),false)}));
    }
    Ok(json!({"suggestions":suggestions,"excluded":excluded}))
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["type_id"])?;
    let c = lock(&db)?;
    let t = active_type(&c, &v)?;
    Ok(Json(comparison(&c, &t)?))
}
async fn apply(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["type_id", "rows", "confirm", "request_id"])?;
    let selected = v["rows"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 100)
        .ok_or_else(|| bad("Select 1–100 patients"))?;
    if v["confirm"] != true {
        return Err(bad("Review selected recalls before applying"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, BATCH, &v)? {
        return Ok(Json(prior));
    }
    let t = active_type(&tx, &v)?;
    let data = comparison(&tx, &t)?;
    let available = data["suggestions"].as_array().unwrap();
    let mut used = BTreeSet::new();
    for row in selected {
        if !used.insert(integer(row, "patient_id")?) || !available.contains(row) {
            return Err(conflict(
                "These recall suggestions changed or were repeated. Review them again.",
            ));
        }
    }
    for row in selected {
        let pid = integer(row, "patient_id")?;
        let day = date(row, "last_date")?;
        if row["action"] == "enroll" {
            first_cycle(&tx, &t, pid, day, &row["procedure_id"], "enroll")?;
            continue;
        }
        let mut r = on_patient(&tx, pid, "recalls", integer(row, "recall_id")?)?;
        if row["action"] == "advance" {
            advance(&tx, &mut r, day, &row["procedure_id"], Some(&row["recare"]))?;
        } else {
            r["recare"] = row["recare"].clone();
            r["interval_months"] = row["recare"]["interval_months"].clone();
            r["due_date"] = row["due_date"].clone();
            let updated = store(&tx, r)?;
            log(
                &tx,
                &updated,
                &row["previous_due"],
                "recalculate",
                &row["procedure_id"],
                "Reviewed type settings",
            )?;
        }
    }
    let batch = create(
        &tx,
        BATCH,
        json!({"request":v,"type_id":t["id"],"count":selected.len()}),
    )?;
    tx.commit()?;
    Ok(Json(batch))
}
