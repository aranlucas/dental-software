//! Follow-up scheduling lives outside the signed clinical record. Links
//! refer to one signed plan. A new plan never silently adopts an old booking.
use super::*;
pub(super) const TRACK: &str = "endo_followups";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/endo/followup", post(track))
        .route(
            "/endo-review.js",
            asset(
                "text/javascript",
                include_str!("../../static/endo-review.js"),
            ),
        )
}
pub(super) fn capture(raw: &Value, entry: &mut Value) -> ApiResult<()> {
    object(
        raw,
        &[
            "period",
            "symptoms",
            "examination",
            "imaging",
            "restoration",
            "outcome",
            "findings",
            "priority",
            "report_note",
        ],
    )?;
    choice(
        raw,
        "outcome",
        &[
            "healed",
            "healing",
            "persistent",
            "uncertain",
            "unassessed",
            "other",
        ],
    )?;
    choice(raw, "priority", &["routine", "priority"])?;
    let mut details = vec![];
    for (k, label) in [
        ("period", "Review interval"),
        ("symptoms", "Symptoms"),
        ("examination", "Clinical findings"),
        ("imaging", "Imaging findings"),
        ("restoration", "Restoration"),
        ("report_note", "For the referring office"),
    ] {
        let v = bounded(
            raw,
            k,
            if k == "period" { 100 } else { 2000 },
            matches!(k, "symptoms" | "examination"),
        )?;
        if !v.is_empty() {
            details.push(format!("{label} · {v}"));
        }
    }
    let findings = bounded(raw, "findings", 2500, true)?;
    entry["review"] = raw.clone();
    entry["description"] = json!(format!("Outcome · {} · {findings}", text(raw, "outcome")?));
    entry["endo_details"] = json!(details.join("\n"));
    Ok(())
}
fn booking(c: &Connection, v: &Value, case: &Value) -> ApiResult<Value> {
    let visit = on_patient(
        c,
        integer(case, "patient_id")?,
        "appointments",
        integer(v, "appointment_id")?,
    )?;
    let day = timestamp(&visit, "start")?.date();
    if !active(&visit)
        || day <= date(case, "service_date")?
        || day < Local::now().date_naive() && visit["status"] != "completed"
    {
        return Err(bad(
            "Choose an active appointment after the signed visit, or a completed follow-up.",
        ));
    }
    if ["start", "provider", "status"]
        .iter()
        .any(|k| v[*k] != visit[*k])
    {
        return Err(conflict(
            "The selected visit changed. Reopen the review list.",
        ));
    }
    Ok(
        json!({"appointment_id":visit["id"],"start":visit["start"],"provider":visit["provider"],"status":visit["status"]}),
    )
}
fn task(c: &Connection, v: &Value, case: &Value, history: &[Value]) -> ApiResult<Value> {
    for id in history.iter().filter_map(|r| r["task_id"].as_i64()) {
        if record(c, "tasks", id)?["status"] == "open" {
            return Err(conflict("This case already has an open scheduling task."));
        }
    }
    let due = canonical_day(text(v, "due_date")?)?;
    let t = team::create_task(
        c,
        json!({"title":"Coordinate a follow-up visit","patient_id":case["patient_id"],"due_date":due,"assignee_id":v["assignee_id"],"status":"open",
     "priority":if case["priority"]=="priority"{"urgent"}else{"normal"}}),
    )?;
    Ok(json!({"task_id":t["id"],"assignee":t["assignee"],"due_date":due}))
}
async fn track(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let action = text(&v, "action")?;
    let mut keys = vec![
        "patient_id",
        "case_id",
        "revision",
        "event_id",
        "last_id",
        "action",
        "request_id",
        "confirm",
    ];
    match action {
        "task" => keys.extend(["assignee_id", "due_date"]),
        "link" => keys.extend(["appointment_id", "start", "provider", "status"]),
        "unlink" => keys.extend(["reason"]),
        _ => {
            return Err(bad(
                "Choose an appointment link, unlink or scheduling task.",
            ));
        }
    }
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, TRACK, None, &v)?;
    let (fp, retry) = signed_attempt(&tx, TRACK, &v)?;
    if let Some(r) = retry {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "case_id")?;
    let case = on_patient(&tx, pid, CASE, id)?;
    check_revision(&case, &v)?;
    let history = list(&tx, TRACK)?
        .into_iter()
        .filter(|e| e["case_id"] == id)
        .collect::<Vec<_>>();
    let event_id =
        integer(&case, "current_event_id").map_err(|_| conflict("Choose an open case."))?;
    let latest = history.last().map_or(&Value::Null, |r| &r["id"]);
    if closed(&case)
        || v["event_id"] != event_id
        || v["last_id"] != *latest
        || record(&tx, "patients", pid)?["status"] != "active"
    {
        return Err(conflict(
            "This case or its review list changed. Reload before continuing.",
        ));
    }
    let last_link = history
        .iter()
        .rev()
        .find(|r| r["event_id"] == event_id && r["action"] != "task")
        .filter(|r| r["action"] == "link");
    let mut entry = match action {
        "link" => {
            let item = booking(&tx, &v, &case)?;
            if last_link.is_some_and(|r| {
                r["appointment_id"] == item["appointment_id"]
                    && r["start"] == item["start"]
                    && r["provider"] == item["provider"]
            }) {
                return Err(conflict("This appointment is already linked."));
            }
            item
        }
        "unlink" => {
            let old = last_link.ok_or_else(|| conflict("No appointment is currently linked."))?;
            json!({"appointment_id":old["appointment_id"],"reason":bounded(&v,"reason",1000,true)?})
        }
        _ => task(&tx, &v, &case, &history)?,
    };
    entry["case_revision"] = v["revision"].clone();
    for key in ["patient_id", "case_id", "event_id", "last_id", "request_id"] {
        entry[key] = v[key].clone();
    }
    entry["action"] = json!(action);
    entry["fingerprint"] = json!(fp);
    entry["review_date"] = case["next_date"].clone();
    entry["prior_link_id"] = last_link.map_or(Value::Null, |r| r["id"].clone());
    let answer = create(&tx, TRACK, entry)?;
    tx.commit()?;
    Ok(Json(answer))
}
