//! Practice-wide task assignments, administrative contacts and callback history.
use super::*;
use workflow::{check_revision, linked, object, optional};

pub(super) const RECORDS: &[&str] = &["communications"];

pub(super) fn directory(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut stmt = c.prepare(
        "SELECT id,display_name,role FROM staff WHERE active=1 ORDER BY display_name,id",
    )?;
    Ok(stmt.query_map([],|r| Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"role":r.get::<_,String>(2)?})))?.collect::<Result<Vec<_>,_>>()?)
}

fn assignment(c: &Connection, input: &Value) -> ApiResult<Value> {
    if input["assignee_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(input, "assignee_id")?;
    directory(c)?
        .into_iter()
        .find(|person| person["id"] == id)
        .ok_or_else(|| bad("Choose an active staff member"))
}

pub(super) fn create_task(c: &Connection, input: Value) -> ApiResult<Value> {
    create_linked_task(c, input, None)
}
pub(super) fn create_linked_task(
    c: &Connection,
    mut input: Value,
    preparation: Option<(i64, &str)>,
) -> ApiResult<Value> {
    object(
        &input,
        &[
            "title",
            "patient_id",
            "due_date",
            "assignee_id",
            "status",
            "priority",
            "details",
            "task_list",
            "appointment",
        ],
    )?;
    normalize(&mut input);
    if !input["patient_id"].is_null() {
        reference(c, &input, "patient_id", "patients")?;
    }
    let assigned = assignment(c, &input)?;
    defaults("tasks", &mut input);
    if input.get("priority").is_none() {
        input["priority"] = json!("normal");
    }
    choice(&input, "priority", &["normal", "urgent"])?;
    let mut task = json!({"title":text(&input,"title")?,"status":input["status"],"details":optional(&input,"details")?,
        "priority":input["priority"],"due_date":input["due_date"],"patient_id":input["patient_id"],"assignee":assigned,"events":[]});
    if let Some((id, area)) = preparation {
        let visit = record(c, "appointments", id)?;
        if visit["patient_id"] != task["patient_id"] {
            return Err(bad("Review the visit and patient."));
        }
        task["preparation"] = json!({"appointment_id":id,"area":area});
    }
    tasklists::file(c, &mut task, &input, &mut json!({}))?;
    workflow::create(c, "tasks", task)
}

pub(super) fn edit_task(c: &Connection, id: i64, mut input: Value) -> ApiResult<Value> {
    object(
        &input,
        &[
            "revision",
            "status",
            "assignee_id",
            "priority",
            "due_date",
            "title",
            "details",
            "comment",
            "task_list",
            "appointment",
        ],
    )?;
    normalize(&mut input);
    let mut item = record(c, "tasks", id)?;
    defaults("tasks", &mut item);
    if input["status"] == "open" && item["status"] != "open" {
        if item["treatment_outreach"] == true {
            unbooked::check_reopen(c, &item)?;
        }
        prospects::tracking::check_reopen(c, id)?;
    }
    // Legacy clients can still toggle a simple task. Every assignment, edit
    // and comment from the team inbox must refer to the revision it displayed.
    if item.get("revision").is_none() {
        item["revision"] = json!(0);
    }
    if item.get("events").is_none() {
        item["events"] = json!([]);
    }
    if input.get("revision").is_some()
        || input.get("status").is_none()
        || input.as_object().unwrap().len() != 1
        || !item["assignee"].is_null()
        || !item["task_list_id"].is_null()
        || !item["routine_id"].is_null()
        || !item["patient_id"].is_null()
    {
        check_revision(&item, &input)?;
    }
    let mut before = json!({});
    for key in ["status", "title", "priority", "due_date", "details"] {
        if input.get(key).is_some() && input[key] != item[key] {
            before[key] = item[key].clone();
            item[key] = input[key].clone();
        }
    }
    if input.get("assignee_id").is_some() && input["assignee_id"] != item["assignee"]["id"] {
        before["assignee"] = item["assignee"].clone();
        item["assignee"] = assignment(c, &input)?;
        if let (Some(area), Some(role)) = (
            item["preparation"]["area"].as_str(),
            item["assignee"]["role"].as_str(),
        ) && !preparation::can_review(role, area)
        {
            return Err(bad(
                "Choose a staff member who can review this part of visit preparation.",
            ));
        }
    }
    if item.get("priority").is_some() {
        choice(&item, "priority", &["normal", "urgent"])?;
    }
    if item.get("details").is_some() {
        optional_text(&item, "details")?;
    }
    tasklists::file(c, &mut item, &input, &mut before)?;
    validate(c, "tasks", &item, id)?;
    let note = optional(&input, "comment")?;
    if before.as_object().unwrap().is_empty() && note.is_empty() {
        return Ok(item);
    }
    let event =
        json!({"status":item["status"],"note":note,"before":before,"assignee":item["assignee"]});
    let completed = event["before"]["status"] == "open" && item["status"] == "done";
    workflow::transition(c, "tasks", &mut item, event)?;
    if completed {
        tasklists::routines::advance(c, &item)?;
    }
    Ok(item)
}

fn confirm(c: &Connection, visit: &mut Value, input: &Value) -> ApiResult<()> {
    if !matches!(
        input["confirmation"].as_str(),
        Some("contacted" | "confirmed" | "declined")
    ) {
        return Err(bad("Select a valid confirmation outcome"));
    }
    if auth::current_actor().is_some_and(|a| a.role == "billing") {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Scheduling permission is required".into(),
        ));
    }
    defaults("appointments", visit);
    if !active(visit)
        || visit["status"] == "completed"
        || visit["start"] != input["expected_start"]
        || visit["confirmation_revision"].as_i64().unwrap_or(0)
            != integer(input, "confirmation_revision")?
    {
        return Err(conflict(
            "The appointment changed. Refresh before recording the outcome.",
        ));
    }
    let previous = visit["confirmation"].clone();
    visit["confirmation"] = input["confirmation"].clone();
    confirmations::record_change(
        c,
        visit,
        &previous,
        text(input, "channel")?,
        text(input, "subject")?,
    )?;
    save(c, "appointments", integer(visit, "id")?, visit)
}

pub(super) async fn contact(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "channel",
            "direction",
            "contact_id",
            "purpose",
            "subject",
            "body",
            "outcome",
            "appointment_id",
            "confirmation",
            "confirmation_revision",
            "expected_start",
            "follow_up",
            "assignee_id",
        ],
    )?;
    normalize(&mut v);
    choice(
        &v,
        "channel",
        &["phone", "text", "email", "in_person", "letter", "other"],
    )?;
    choice(&v, "direction", &["inbound", "outbound"])?;
    choice(
        &v,
        "outcome",
        &[
            "connected",
            "message left",
            "no answer",
            "received",
            "follow up",
            "declined",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let patient = record(&tx, "patients", integer(&v, "patient_id")?)?;
    let recipient = relatives::recipient(&tx, &v)?;
    if v["direction"] == "outbound" && v["channel"] == "text" && patient["consent_text"] != "yes" {
        return Err(conflict(
            "Text consent is not on file. Choose another channel.",
        ));
    }
    let mut visit = linked(&tx, &v, "appointment_id", "appointments")?;
    if !v["confirmation"].is_null() {
        confirm(
            &tx,
            visit
                .as_mut()
                .ok_or_else(|| bad("Choose an appointment to update confirmation"))?,
            &v,
        )?;
    }
    let follow_up = optional(&v, "follow_up")?;
    let task_id = if !follow_up.is_empty() {
        canonical_day(follow_up)?;
        let task = create_task(
            &tx,
            json!({"title":format!("Follow up · {}",text(&v,"subject")?),
          "patient_id":v["patient_id"],"due_date":follow_up,"assignee_id":v["assignee_id"]}),
        )?;
        task["id"].clone()
    } else {
        if !v["assignee_id"].is_null() {
            return Err(bad("Enter a follow-up date before assigning a task"));
        }
        Value::Null
    };
    let item = workflow::create(
        &tx,
        "communications",
        json!({
            "patient_id":patient["id"],"channel":v["channel"],"direction":v["direction"],
            "subject":text(&v,"subject")?,"body":text(&v,"body")?,"outcome":v["outcome"],
            "appointment_id":v["appointment_id"],"confirmation":v["confirmation"],"task_id":task_id,"delivery":"staff_recorded","recipient":recipient
        }),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
