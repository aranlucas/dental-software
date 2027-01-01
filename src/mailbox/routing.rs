//! Internal handling of patient messages, never included in patient copies.
use super::*;
pub(crate) const ROUTE: &str = "mail_routes";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/mailbox/route", post(update))
        .route(
            "/conversations.js",
            asset(
                "text/javascript",
                include_str!("../../static/conversations.js"),
            ),
        )
        .route(
            "/conversations.css",
            asset("text/css", include_str!("../../static/conversations.css")),
        )
}
pub(super) fn linked(c: &Connection, pid: i64, root: i64) -> ApiResult<Option<i64>> {
    Ok(history(c, pid, root)?
        .iter()
        .rev()
        .find_map(|e| e["task_id"].as_i64()))
}
fn history(c: &Connection, pid: i64, root: i64) -> ApiResult<Vec<Value>> {
    Ok(list(c, ROUTE)?
        .into_iter()
        .filter(|e| e["patient_id"] == pid && e["thread_id"] == root)
        .collect())
}
fn apply(c: &Connection, pid: i64, t: &Thread, v: &Value, note: &str) -> ApiResult<Option<Value>> {
    let action = text(v, "action")?;
    let prior = t.task.as_ref();
    let events = history(c, pid, t.root)?;
    let last = events.last().map_or(Value::Null, |e| e["id"].clone());
    let task = prior.unwrap_or(&Value::Null);
    if v["previous_id"] != last || v["task_revision"] != task["revision"] {
        return Err(conflict(
            "The assignment or follow-up changed. Refresh before continuing.",
        ));
    }
    let archived = events
        .iter()
        .rev()
        .find(|e| e["action"] != "note")
        .is_some_and(|e| {
            e["action"] == "archive"
                && e["message_id"] == t.latest["id"]
                && task["status"] != "open"
        });
    if (action == "archive" && archived) || (action == "reopen" && !archived) {
        return Err(conflict("Review the current archive status."));
    }
    if action != "route"
        && ["assignee_id", "due_date", "priority"]
            .iter()
            .any(|k| v.get(*k).is_some())
    {
        return Err(bad("Set assignment details through routing only."));
    }
    if action == "note" {
        if note.is_empty() {
            return Err(bad("Enter a handoff note."));
        }
        return Ok(prior.cloned());
    }
    if action == "archive" && task["status"] != "open" {
        return Ok(prior.cloned());
    }
    let mut patch = match action {
        "archive" => json!({"status":"done"}),
        "reopen" => json!({"status":"open","due_date":Local::now().date_naive()}),
        "route" => {
            if !v["assignee_id"].is_null() {
                let id = integer(v, "assignee_id")?;
                if !team::directory(c)?
                    .iter()
                    .any(|r| r["id"] == id && r["role"] != "read_only")
                {
                    return Err(bad("Choose an active staff member who can reply."));
                }
            }
            choice(v, "priority", &["normal", "urgent"])?;
            let day = canonical_day(text(v, "due_date")?)?;
            json!({"priority":text(v,"priority")?,"assignee_id":v["assignee_id"],"status":"open","due_date":day})
        }
        _ => return Err(bad("Choose an available message action.")),
    };
    if let Some(task) = prior {
        patch["revision"] = task["revision"].clone();
        let label = match action {
            "archive" => "Portal conversation archived.",
            "reopen" => "Portal conversation reopened.",
            _ => "Portal conversation routed.",
        };
        patch["comment"] = json!(format!("{label} {note}").trim());
        return Ok(Some(team::edit_task(c, integer(task, "id")?, patch)?));
    }
    patch["patient_id"] = json!(pid);
    patch["title"] = json!(format!("Portal · {}", text(&t.latest, "subject")?));
    patch["details"] = json!(if note.is_empty() {
        "Review this patient’s portal conversation."
    } else {
        note
    });
    Ok(Some(team::create_task(c, patch)?))
}
async fn update(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "latest_id",
            "action",
            "previous_id",
            "task_revision",
            "note",
            "assignee_id",
            "due_date",
            "priority",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, ROUTE, &v)?;
    if let Some(earlier) = replay {
        return Ok(Json(earlier));
    }
    let pid = integer(&v, "patient_id")?;
    let thread = thread(&tx, pid, &v["latest_id"], false)?;
    let note = workflow::optional(&v, "note")?;
    if note.chars().count() > 1500 {
        return Err(bad("Keep internal notes to 1,500 characters."));
    }
    let task = apply(&tx, pid, &thread, &v, note)?.unwrap_or(Value::Null);
    let event = create(
        &tx,
        ROUTE,
        json!({"patient_id":pid,"thread_id":thread.root,"message_id":thread.latest["id"],
 "task_id":task["id"],"task_revision":task["revision"],"action":text(&v,"action")?,"note":note,
 "assignee":task["assignee"],"priority":task["priority"],"due_date":task["due_date"],
 "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(event))
}
