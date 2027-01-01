//! Keep the original registration and appointment intact. Later scheduling,
//! attribution corrections and office decisions have their own signed log.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
pub(crate) const EVENT: &str = "first_visit_reviews";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/inquiry-results.js",
            asset(
                "text/javascript",
                include_str!("../../static/inquiry-results.js"),
            ),
        )
        .route(
            "/inquiry-results-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/inquiry-results-model.js"),
            ),
        )
        .route(
            "/first-visits.js",
            asset(
                "text/javascript",
                include_str!("../../static/first-visits.js"),
            ),
        )
        .route(
            "/first-visits-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/first-visits-model.js"),
            ),
        )
        .route("/api/prospects/monitor", post(review))
        .route("/api/prospects/track", post(track))
}
fn instant(row: &Value) -> ApiResult<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(text(row, "created_at")?)
        .map_err(|_| bad("Review this record’s creation time."))
}
fn brief(v: &Value) -> Value {
    json!({"id":v["id"],"provider":v["provider"],"operatory":v["operatory"],"start":v["start"],"end":v["end"],"status":v["status"],"confirmation":v["confirmation"],"created_at":v["created_at"]})
}
fn snapshot(c: &Connection, id: i64) -> ApiResult<Value> {
    let registered = record(c, MATCH, id)?;
    let pid = integer(&registered, "patient_id")?;
    let patient = record(c, "patients", pid)?;
    let source = record(c, INQUIRY, integer(&registered, "inquiry_id")?)?;
    if source["registration_id"] != id {
        return Err(conflict("Review this registration before following up."));
    }
    let mut attributed = BTreeMap::new();
    for r in list(c, MATCH)? {
        if r["patient_id"] == pid {
            attributed.insert(integer(&r, "id")?, r["appointment_id"].clone());
        }
    }
    let mut last = Value::Null;
    let mut task_ids = BTreeSet::new();
    for event in list(c, EVENT)? {
        if event["patient_id"] != pid {
            continue;
        }
        let reg = integer(&event, "registration_id")?;
        attributed.insert(reg, event["appointment_id"].clone());
        if reg == id {
            if let Some(key) = event["task_id"].as_i64() {
                task_ids.insert(key);
            }
            last = event;
        }
    }
    let selected = attributed.remove(&id).unwrap_or_default();
    let mut appointment = Value::Null;
    let used = attributed
        .values()
        .filter_map(Value::as_i64)
        .collect::<BTreeSet<_>>();
    let mut eligible = Vec::new();
    for v in list(c, "appointments")? {
        if v["patient_id"] != pid {
            continue;
        }
        if v["id"] == selected {
            appointment = brief(&v);
            continue;
        }
        if !active(&v)
            || used.contains(&integer(&v, "id")?)
            || timestamp(&v, "start")?.date() < date(&registered, "registered_on")?
        {
            continue;
        }
        if v["id"] == registered["appointment_id"] || instant(&v)? >= instant(&registered)? {
            eligible.push(brief(&v));
        }
    }
    if !selected.is_null() && appointment.is_null() {
        return Err(conflict("The appointment is missing from this chart."));
    }
    let outstanding=list(c,"tasks")?.into_iter().filter(|t|t["status"]=="open"&&t["id"].as_i64().is_some_and(|id|task_ids.contains(&id)))
        .map(|r|json!({"id":r["id"],"revision":r["revision"],"due_date":r["due_date"],"assignee":r["assignee"]})).collect::<Vec<_>>();
    let mut data = json!({"registration_id":id,"patient_id":pid,"name":patient["name"],"dob":patient["dob"],"status":patient["status"],
        "selected":appointment,"eligible":eligible,"previous_id":last["id"],"closed":last["closed"]==true,"open_tasks":outstanding,
        "owner":if last.is_null(){&source["assignee"]}else{&last["assignee"]},"next_on":last["next_on"]});
    data["digest"] = json!(sha256_hex(&data.to_string()));
    Ok(data)
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["registration_id"])?;
    let c = lock(&db)?;
    Ok(Json(snapshot(&c, integer(&v, "registration_id")?)?))
}
fn unresolved(visit: &Value) -> bool {
    visit.is_null() || matches!(visit["status"].as_str(), Some("cancelled" | "broken"))
}
async fn track(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "registration_id",
            "digest",
            "action",
            "assignee_id",
            "next_on",
            "note",
            "appointment_id",
            "appointment",
            "make_task",
            "outcome",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(saved) = replay {
        return Ok(Json(saved));
    }
    let id = integer(&v, "registration_id")?;
    let view = snapshot(&tx, id)?;
    if view["digest"] != v["digest"] {
        return Err(conflict(
            "The patient, visits, tasks or follow-up changed. Review this registration again.",
        ));
    }
    let pid = integer(&view, "patient_id")?;
    let note = compact(&v, "note", true, 500)?;
    let action = text(&v, "action")?;
    let selected = &view["selected"];
    let current_work = matches!(action, "assign" | "reopen");
    if (view["closed"] == true) != (action == "reopen") {
        return Err(conflict("Reopen a closed follow-up before changing it."));
    }
    if action != "book" && !v["appointment"].is_null()
        || action != "link" && !v["appointment_id"].is_null()
        || action != "close" && !v["outcome"].is_null()
        || !current_work
            && (!v["assignee_id"].is_null() || !v["next_on"].is_null() || v["make_task"] == true)
    {
        return Err(bad("Check the fields for this follow-up action."));
    }
    if !matches!(view["status"].as_str(), Some("active" | "prospective"))
        && !matches!(action, "close" | "unlink")
    {
        return Err(conflict(
            "Review the chart status before assigning work or a visit.",
        ));
    }
    let occupied = !unresolved(selected);
    if occupied && matches!(action, "book" | "link" | "close") {
        return Err(conflict(
            "Review the current first visit. Correct its link or change the appointment before proceeding.",
        ));
    }
    let mut visit = selected.clone();
    let mut owner_info = view["owner"].clone();
    let mut due_date = Value::Null;
    let mut task = Value::Null;
    match action {
        "book" => {
            visit = brief(&registration::appointment(&tx, pid, &v["appointment"])?);
        }
        "link" => {
            let key = integer(&v, "appointment_id")?;
            visit = view["eligible"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == key)
                .cloned()
                .ok_or_else(|| {
                    bad("Choose an unassigned visit for this patient created after registration.")
                })?;
        }
        "unlink" => {
            if selected.is_null() {
                return Err(conflict("There is no first visit link to correct."));
            }
            visit = Value::Null;
        }
        "close" => {
            choice(
                &v,
                "outcome",
                &[
                    "declined",
                    "other_office",
                    "duplicate",
                    "unreachable",
                    "no_visit",
                    "other",
                ],
            )?;
        }
        "assign" | "reopen" => {
            if selected["status"] == "completed" {
                return Err(conflict("This first visit is complete."));
            }
            owner_info = owner(&tx, &v)?;
            if let Some(staff) = owner_info["id"].as_i64()
                && !auth::permissions::inquiry_owner(&tx, staff, text(&owner_info, "role")?)?
            {
                return Err(bad("Select an owner with outreach permission."));
            }
            due_date = json!(due(&v)?);
            if v["make_task"] == true {
                if !view["open_tasks"].as_array().unwrap().is_empty() {
                    return Err(conflict(
                        "Resolve the existing first visit task before adding another.",
                    ));
                }
                task = team::create_task(
                    &tx,
                    json!({"title":"Review first visit scheduling","patient_id":pid,"assignee_id":owner_info["id"],
                   "priority":"normal","due_date":due_date,"details":"Check the chart and current appointment before following up. Verify contact permissions."}),
                )?;
            }
        }
        _ => return Err(bad("Choose a first visit action.")),
    }
    let event = create(
        &tx,
        EVENT,
        json!({"registration_id":id,"patient_id":pid,"previous_id":view["previous_id"],"action":action,"closed":action=="close","outcome":v["outcome"],
        "previous_appointment":selected,"appointment_id":visit["id"],"visit":visit,"assignee":owner_info,"next_on":due_date,"task_id":task["id"],
        "note":note,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(event))
}
pub(crate) fn check_reopen(c: &Connection, task: i64) -> ApiResult<()> {
    let entries = list(c, EVENT)?;
    let Some(link) = entries.iter().find(|e| e["task_id"] == task) else {
        return Ok(());
    };
    for r in entries
        .iter()
        .filter(|e| e["registration_id"] == link["registration_id"] && e["task_id"] != task)
    {
        if let Some(other) = r["task_id"].as_i64()
            && record(c, "tasks", other)?["status"] == "open"
        {
            return Err(conflict(
                "A newer or earlier first-visit task is still open. Resolve it before reopening this one.",
            ));
        }
    }
    Ok(())
}
