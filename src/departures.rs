//! Visit checkout is a distinct desk workflow. It never marks a procedure
//! complete unless a clinical user explicitly reviews the linked services.
//! Staff resolve contact / return-visit gaps without editing a completed visit.
use super::*;
use axum::extract::Query;
use std::collections::BTreeSet;
use workflow::{create, object, optional, signed_attempt};
mod board;

pub(super) const EVENT: &str = "visit_checkouts";
pub(super) const BILLING: &str = "checkout_reviews";
pub(super) const RECORDS: &[&str] = &[EVENT, BILLING];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/flow-model.js",
            asset("text/javascript", include_str!("../static/flow-model.js")),
        )
        .route(
            "/flow.js",
            asset("text/javascript", include_str!("../static/flow.js")),
        )
        .route(
            "/flow.css",
            asset("text/css", include_str!("../static/flow.css")),
        )
        .route(
            "/departures.js",
            asset("text/javascript", include_str!("../static/departures.js")),
        )
        .route(
            "/departures.css",
            asset("text/css", include_str!("../static/departures.css")),
        )
        .route("/api/departures/day", get(day))
        .route("/api/departures/contact", post(contact))
        .route("/api/departures/update", post(change))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DateQuery {
    day: String,
}
async fn day(State(db): State<Db>, Query(q): Query<DateQuery>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let d = canonical_day(&q.day)?;
    let role = auth::current_actor().ok_or_else(denied)?.role;
    let result = board::for_day(&c, d, &role)?;
    audit(&c, "read_checkout", "appointments", 0)?;
    Ok(Json(result))
}
fn denied() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Your role cannot perform this checkout step.".into(),
    )
}

fn task_title(k: &str) -> ApiResult<&'static str> {
    match k {
        "phone" => Ok("Confirm phone number"),
        "email" => Ok("Confirm email address"),
        "recare" => Ok("Review unscheduled recall"),
        "visit" => Ok("Arrange a return visit"),
        _ => Err(bad("Check the outstanding items.")),
    }
}
fn resolve(c: &Connection, card: &Value, v: &Value, event: &mut Value) -> ApiResult<()> {
    let unresolved = card["missing"]
        .as_array()
        .ok_or_else(|| bad("Review the current visit."))?;
    let answers = v["decisions"]
        .as_object()
        .ok_or_else(|| bad("Review the outstanding items."))?;
    if answers.len() != unresolved.len() {
        return Err(bad("Choose a disposition for each outstanding item."));
    }
    let mut callbacks = vec![];
    for key in unresolved {
        let k = key.as_str().unwrap_or_default();
        match answers.get(k).and_then(Value::as_str) {
            Some("follow_up") => callbacks.push(task_title(k)?),
            Some("declined" | "unneeded" | "elsewhere") => {}
            _ => return Err(bad("Choose a disposition for each outstanding item.")),
        }
    }
    let mut tasks = vec![];
    if callbacks.is_empty() {
        if !v["due_date"].is_null() || !v["assignee_id"].is_null() {
            return Err(bad("Select follow-up before scheduling tasks."));
        }
    } else {
        let due = canonical_day(text(v, "due_date")?)?;
        if due < Local::now().date_naive() {
            return Err(bad("Choose today or later for follow-up."));
        }
        let open = team_tasks(c, card)?;
        for label in callbacks {
            let title = format!("Visit #{} · {label}", card["id"]);
            if let Some(previous) = open.iter().find(|x| x["title"] == title) {
                tasks.push(previous["id"].clone());
                continue;
            }
            let task = team::create_task(
                c,
                json!({"patient_id":card["patient_id"],"title":title,"due_date":due,"assignee_id":v["assignee_id"]}),
            )?;
            tasks.push(task["id"].clone());
        }
    }
    let dismiss = v["dismiss"]
        .as_bool()
        .ok_or_else(|| bad("Check the dismissal choice."))?;
    if dismiss {
        let mut a = record(c, "appointments", integer(card, "id")?)?;
        attendance::checkout(c, &mut a)?;
    }
    event["dismissed"] = json!(dismiss);
    event["decisions"] = v["decisions"].clone();
    event["task_ids"] = json!(tasks);
    event["checks"] = card["checks"].clone();
    Ok(())
}
fn team_tasks(c: &Connection, card: &Value) -> ApiResult<Vec<Value>> {
    let task_ids: BTreeSet<i64> = card["history"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| e["task_ids"].as_array().into_iter().flatten())
        .filter_map(Value::as_i64)
        .collect();
    Ok(list(c, "tasks")?
        .into_iter()
        .filter(|x| {
            x["patient_id"] == card["patient_id"]
                && x["status"] == "open"
                && x["id"].as_i64().is_some_and(|id| task_ids.contains(&id))
        })
        .collect())
}
async fn change(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let action = text(&v, "action")?;
    let actor = auth::current_actor().ok_or_else(denied)?;
    let mut keys = vec![
        "patient_id",
        "appointment_id",
        "day",
        "action",
        "digest",
        "request_id",
        "confirm",
    ];
    let role = actor.role.as_str();
    let kind = match action {
        "complete" if matches!(role, "admin" | "clinician") => EVENT,
        "take" | "release" | "finish" if matches!(role, "admin" | "receptionist") => {
            if action == "finish" {
                keys.extend(["decisions", "due_date", "assignee_id", "dismiss"])
            }
            EVENT
        }
        "reopen" if role == "admin" => {
            keys.push("reason");
            EVENT
        }
        "review" if matches!(role, "admin" | "billing") => {
            keys.push("payment_outcome");
            BILLING
        }
        _ => return Err(denied()),
    };
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = signed_attempt(&tx, kind, &v)?;
    if let Some(old) = replay {
        return Ok(Json(old));
    }
    let date = canonical_day(text(&v, "day")?)?;
    if date > Local::now().date_naive() {
        return Err(bad("Check out visits dated today or earlier."));
    }
    let id = integer(&v, "appointment_id")?;
    let pid = integer(&v, "patient_id")?;
    let report = board::for_day(&tx, date, role)?;
    let card = report["visits"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["id"] == id && x["patient_id"] == pid))
        .filter(|x| x["digest"] == v["digest"])
        .ok_or_else(|| conflict("The checkout changed. Refresh the list and review this visit."))?;
    let mut event = json!({"appointment_id":id,"patient_id":pid,"day":date,"request_id":v["request_id"],"fingerprint":fingerprint,"action":action});
    let owned = card["owner"]["id"] == actor.id || role == "admin";
    let stage = text(card, "stage")?;
    let target = match action {
        "complete" if stage == "in_chair" && date == Local::now().date_naive() => {
            let mut a = record(&tx, "appointments", id)?;
            defaults("appointments", &mut a);
            apply_change(
                &tx,
                "appointments",
                id,
                json!({"expected_appointment":auth::visible_snapshot(&a),"status":"completed"}),
            )?;
            "ready"
        }
        "take" if stage == "ready" => {
            event["checks"] = card["checks"].clone();
            "checkout"
        }
        "release" if stage == "checkout" && owned => "ready",
        "finish" if stage == "checkout" && owned => {
            resolve(&tx, card, &v, &mut event)?;
            "closed"
        }
        "reopen" if stage == "closed" => {
            let reason = optional(&v, "reason")?;
            if !matches!(reason, "patient_returned" | "missed_task" | "correction") {
                return Err(bad("Select a reason to reopen this visit."));
            }
            event["reason"] = json!(reason);
            "ready"
        }
        "review" if matches!(stage, "ready" | "checkout" | "closed") => {
            if card["billing"]["reviewed"] == true {
                return Err(conflict("This account review is already recorded."));
            }
            let s = &card["billing"]["snapshot"];
            let disposition = text(&v, "payment_outcome")?;
            match disposition {
                "received" if integer(s, "payments")? > 0 => {}
                "no_balance" if integer(s, "balance")? <= 0 => {}
                "benefits" if s["covered"] == true => {}
                "installments" | "later" | "declined" | "not_due" => {}
                _ => return Err(bad("Choose a payment outcome supported by the account.")),
            }
            event["payment_outcome"] = json!(disposition);
            event["account"] = s.clone();
            "reviewed"
        }
        _ => {
            return Err(conflict(
                "Refresh and check who owns this visit and its current stage.",
            ));
        }
    };
    event["status"] = json!(target);
    let saved = create(&tx, kind, event)?;
    if action == "finish" {
        feedback::invitations::checkout(&tx, &saved)?;
    }
    tx.commit()?;
    Ok(Json(saved))
}
// Take the two contact fields from the version seen by this desk. Preserve
// every field outside this operation, including communication preferences.
async fn contact(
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
            "expected",
            "phone",
            "email",
            "confirm",
        ],
    )?;
    let actor = auth::current_actor().ok_or_else(denied)?;
    if !matches!(actor.role.as_str(), "receptionist" | "admin" | "clinician") {
        return Err(denied());
    }
    if v["confirm"] != true {
        return Err(bad("Confirm the contact details."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let a = workflow::on_patient(&tx, pid, "appointments", integer(&v, "appointment_id")?)?;
    let p = record(&tx, "patients", pid)?;
    if !active(&a)
        || v["expected"] != json!({"name":p["name"],"phone":p["phone"],"email":p["email"]})
    {
        return Err(conflict(
            "The visit or contact information changed. Review the current chart.",
        ));
    }
    let mut patch = json!({});
    for (field, limit) in [("phone", 100), ("email", 254)] {
        let value = optional(&v, field)?;
        if value.chars().count() > limit
            || value.chars().any(char::is_control)
            || v.get(field).is_none()
            || (field == "email"
                && !value.is_empty()
                && (!value.contains('@') || value.contains(char::is_whitespace)))
        {
            return Err(bad("Check the phone number and email address."));
        }
        patch[field] = json!(value);
    }
    apply_change(&tx, "patients", pid, patch)?;
    audit(&tx, "checkout_contact", "patients", pid)?;
    tx.commit()?;
    Ok(Json(json!({"patient_id":pid})))
}
