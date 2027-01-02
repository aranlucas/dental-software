//! Each routine releases one occurrence. The next is created in the same
//! transaction that finishes this task, on the original calendar cadence.
use super::*;
mod days;
use days::Rule;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/tasklists/dates", post(preview))
        .route("/api/tasklists/start", post(start))
        .route("/api/tasklists/stop", post(stop))
        .route(
            "/task-routines.js",
            asset(
                "text/javascript",
                include_str!("../../static/task-routines.js"),
            ),
        )
}
async fn preview(h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    Ok(Json(json!(Rule::parse(&v)?.preview())))
}
fn task(
    c: &Connection,
    id: i64,
    day: NaiveDate,
    time: &Value,
    n: i64,
    v: &Value,
) -> ApiResult<Value> {
    let mut t = team::create_task(
        c,
        json!({"title":v["title"],"patient_id":v["patient_id"],
   "assignee_id":v["assignee_id"],"priority":v["priority"],"task_list":v["task_list"],
   "details":optional(v,"details")?,"due_date":day}),
    )?;
    t["routine_id"] = json!(id);
    t["occurrence"] = json!(n);
    t["scheduled_date"] = json!(day);
    t["due_time"] = time.clone();
    save(c, "tasks", integer(&t, "id")?, &t)?;
    Ok(t)
}
fn recipient(c: &Connection, user: &Value) -> ApiResult<Value> {
    if user.is_null() {
        return Ok(Value::Null);
    }
    let owner = team::directory(c)?
        .into_iter()
        .find(|r| r["id"] == *user)
        .ok_or_else(|| bad("Choose a current task owner."))?;
    if !auth::permissions::task_owner(c, integer(&owner, "id")?, text(&owner, "role")?)? {
        return Err(bad("Choose a staff member with task editing access."));
    }
    Ok(owner["id"].clone())
}
async fn start(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "title",
            "details",
            "priority",
            "task_list",
            "assignee_id",
            "patient_id",
            "identity",
            "schedule",
            "dates",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, ROUTINE, None, &v)?;
    let (fingerprint, replay) = signed_attempt(&tx, ROUTINE, &v)?;
    if let Some(item) = replay {
        return Ok(Json(item));
    }
    if !v["patient_id"].is_null() {
        clinical_links::identity(&tx, &v)?;
    } else if !v["identity"].is_null() {
        return Err(bad("A practice task has no patient."));
    }
    let rule = Rule::parse(&v["schedule"])?;
    if json!(rule.preview()) != v["dates"] {
        return Err(conflict("Review the dates for the current schedule."));
    }
    short(&v, "title", 500, true)?;
    if !matches!(v["priority"].as_str(), Some("normal" | "urgent")) {
        return Err(bad("Choose normal or urgent."));
    }
    let owner = recipient(&tx, &v["assignee_id"])?;
    let mut r = create(
        &tx,
        ROUTINE,
        json!({"patient_id":v["patient_id"],"title":text(&v,"title")?,
   "schedule":v["schedule"],"events":[],"assignee_id":owner,"status":"active",
   "request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    let id = integer(&r, "id")?;
    let first = task(&tx, id, rule.first, &r["schedule"]["time"], 1, &v)?;
    r["task_id"] = first["id"].clone();
    r["occurrence"] = json!(1);
    save(&tx, ROUTINE, id, &r)?;
    tx.commit()?;
    Ok(Json(r))
}
pub(crate) fn advance(c: &Connection, t: &Value) -> ApiResult<()> {
    let Some(id) = t["routine_id"].as_i64() else {
        return Ok(());
    };
    let mut r = record(c, ROUTINE, id)?;
    // Reopening and recompleting an earlier task must never fork the series.
    if r["status"] != "active" || r["task_id"] != t["id"] {
        return Ok(());
    }
    let rule = Rule::parse(&r["schedule"])?;
    let next = rule.next(date(t, "scheduled_date")?);
    let mut trace = json!({"status":"finished","task_id":t["id"],"due_date":t["due_date"],"scheduled_date":t["scheduled_date"],"occurrence":t["occurrence"]});
    if let Some(day) = next {
        let mut template = t.clone();
        let next_n = integer(t, "occurrence")?
            .checked_add(1)
            .ok_or_else(|| bad("Check the occurrence number."))?;
        if let Some(key) = t["task_list_id"].as_i64() {
            template["task_list"] = json!({"id":key,"path":path(&directory(c)?,Some(key))?});
        }
        let owner = &t["assignee"]["id"];
        // Keep an occurrence available when the last owner has since left.
        template["assignee_id"] = match recipient(c, owner) {
            Ok(id) => id,
            Err(err) if err.0 == StatusCode::UNPROCESSABLE_ENTITY => {
                trace["inactive_owner"] = owner.clone();
                Value::Null
            }
            Err(e) => return Err(e),
        };
        let created = task(c, id, day, &r["schedule"]["time"], next_n, &template)?;
        trace["next_id"] = created["id"].clone();
        trace["status"] = json!("active");
        r["task_id"] = created["id"].clone();
        r["occurrence"] = created["occurrence"].clone();
    } else {
        r["task_id"] = Value::Null;
    }
    transition(c, ROUTINE, &mut r, trace)
}
async fn stop(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "id",
            "revision",
            "task_id",
            "task_revision",
            "reason",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm the stop. The current task will remain open."));
    }
    let reason = short(&v, "reason", 500, true)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut r = record(&tx, ROUTINE, integer(&v, "id")?)?;
    check_revision(&r, &v)?;
    if r["status"] != "active" || r["task_id"] != v["task_id"] {
        return Err(conflict("Refresh the schedule before stopping."));
    }
    let t = record(&tx, "tasks", integer(&r, "task_id")?)?;
    if t["revision"] != v["task_revision"] || t["status"] != "open" {
        return Err(conflict("Refresh the current task before stopping."));
    }
    if !auth::current_actor().is_some_and(|a| {
        a.role == "admin" || r["recorded_by"]["id"] == a.id || t["assignee"]["id"] == a.id
    }) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the current owner, creator or administrator can stop a schedule.".into(),
        ));
    }
    transition(
        &tx,
        ROUTINE,
        &mut r,
        json!({"status":"stopped","reason":reason,"task_id":t["id"]}),
    )?;
    tx.commit()?;
    Ok(Json(r))
}
