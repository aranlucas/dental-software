//! Team checks for upcoming visits. Preparation never starts attendance,
//! completes care, declares coverage valid or clears an unresolved warning.
use super::*;
use axum::extract::Query;
use workflow::{create, object, optional, signed_attempt};
mod board;
mod slips;
mod templates;

pub(crate) const EVENT: &str = "preparation_steps";
pub(crate) const RULE: &str = "preparation_rules";
pub(super) const RECORDS: &[&str] = &[EVENT, RULE];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(templates::routes())
        .merge(slips::routes())
        .route("/api/preparation/day", get(day))
        .route("/api/preparation/update", post(update))
        .route(
            "/preparation.js",
            asset("text/javascript", include_str!("../static/preparation.js")),
        )
        .route(
            "/preparation.css",
            asset("text/css", include_str!("../static/preparation.css")),
        )
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Day {
    day: String,
}
fn denied() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Your role cannot sign this part of visit preparation.".into(),
    )
}
pub(super) fn can_review(role: &str, area: &str) -> bool {
    role == "admin"
        || match area {
            "care" => role == "clinician",
            "desk" => role == "receptionist",
            "account" => role == "billing",
            "coverage" => matches!(role, "billing" | "receptionist"),
            _ => false,
        }
}
fn can_view(role: &str, area: &str) -> bool {
    role == "read_only" || can_review(role, area) || area == "desk"
}
async fn day(State(db): State<Db>, Query(q): Query<Day>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let role = auth::current_actor().ok_or_else(denied)?.role;
    let rows = board::for_day(&c, canonical_day(&q.day)?, &role)?;
    audit(&c, "read_preparation", "appointments", 0)?;
    Ok(Json(json!({"day":q.day,"rows":rows})))
}

fn route(c: &Connection, visit: &Value, step: &Value, v: &Value) -> ApiResult<Option<Value>> {
    let kind = text(v, "action")?;
    let task = &step["task"];
    if kind != "assign" {
        if ["assignee_id", "due_date", "priority"]
            .iter()
            .any(|k| v.get(*k).is_some())
        {
            return Err(bad("Only set assignment details when assigning follow-up."));
        }
        if kind == "reopen" || task["status"] != "open" {
            return Ok(task.is_object().then(|| task.clone()));
        }
        return Ok(Some(team::edit_task(
            c,
            integer(task, "id")?,
            json!({"revision":task["revision"],"status":"done","comment":"Visit preparation reviewed."}),
        )?));
    }
    let due = canonical_day(text(v, "due_date")?)?;
    let day = timestamp(visit, "start")?.date();
    if due > day {
        return Err(bad("Follow up by the day of the visit."));
    }
    let area = text(step, "area")?;
    if !v["assignee_id"].is_null() {
        let who = integer(v, "assignee_id")?;
        if !team::directory(c)?
            .iter()
            .any(|r| r["id"] == who && can_review(r["role"].as_str().unwrap_or(""), area))
        {
            return Err(bad(
                "Choose an active staff member who can review this area.",
            ));
        }
    }
    choice(v, "priority", &["normal", "urgent"])?;
    // Shared team tasks carry only the visit and department. Specific notes
    // and the checklist wording stay in the role-restricted history.
    let mut patch = json!({"status":"open","assignee_id":v["assignee_id"],"priority":v["priority"],"due_date":due});
    let result = if task.is_object() {
        patch["revision"] = task["revision"].clone();
        patch["comment"] = json!("Visit preparation assigned.");
        team::edit_task(c, integer(task, "id")?, patch)?
    } else {
        patch["patient_id"] = v["patient_id"].clone();
        patch["title"] = json!(format!(
            "Prepare visit #{} · {}",
            integer(visit, "id")?,
            match area {
                "account" => "Account",
                "coverage" => "Coverage",
                "care" => "Clinical review",
                _ => "Front desk",
            }
        ));
        patch["details"] = json!("Use Visit preparation to review the open item.");
        team::create_linked_task(c, patch, Some((integer(visit, "id")?, area)))?
    };
    Ok(Some(result))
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
            "appointment_id",
            "day",
            "key",
            "action",
            "note",
            "digest",
            "assignee_id",
            "priority",
            "due_date",
            "request_id",
            "confirm",
        ],
    )?;
    let actor = auth::current_actor().ok_or_else(denied)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "appointment_id")?;
    let day = canonical_day(text(&v, "day")?)?;
    let key = text(&v, "key")?;
    let row = board::for_day(&tx, day, &actor.role)?
        .into_iter()
        .find(|a| a["id"] == id && a["patient_id"] == pid)
        .ok_or_else(|| conflict("The visit changed. Review the schedule again."))?;
    let step = row["steps"]
        .as_array()
        .and_then(|list| list.iter().find(|s| s["key"] == key))
        .ok_or_else(denied)?;
    let area = text(step, "area")?;
    if !can_review(&actor.role, area) {
        return Err(denied());
    }
    if text(&v, "digest")? != step["digest"] {
        return Err(conflict(
            "The visit, follow-up task or checklist evidence changed. Refresh and review it again.",
        ));
    }
    let action = text(&v, "action")?;
    choice(&v, "action", &["review", "exception", "assign", "reopen"])?;
    let note = optional(&v, "note")?;
    if note.chars().count() > 1000 {
        return Err(bad("Keep your note to 1,000 characters."));
    }
    let closed = matches!(step["status"].as_str(), Some("review" | "exception"));
    if action == "reopen" && !closed || action != "reopen" && closed {
        return Err(conflict("Review the current preparation status first."));
    }
    if action == "review" && step["warning"] == true {
        return Err(bad("Resolve the flagged item or document the exception."));
    }
    if action == "exception" && step["warning"] != true {
        return Err(bad("Review the current checklist item."));
    }
    if (action == "reopen" || action == "exception") && note.is_empty() {
        return Err(bad("Document the reason for this decision."));
    }
    let task = route(&tx, &row, step, &v)?.unwrap_or(Value::Null);
    let event = create(
        &tx,
        EVENT,
        json!({"patient_id":pid,"appointment_id":id,"start":row["start"],"key":key,"area":area,"label":step["label"],"evidence":step["evidence"],"status":action,"note":note,"warning":step["warning"],"observation":step["observation"],
    "task_id":task["id"],"task_revision":task["revision"],"assignee":task["assignee"],"due_date":task["due_date"],
    "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(event))
}
