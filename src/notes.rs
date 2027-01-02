//! Draft, handoff and attestation are distinct operations. Only immutable
//! signed snapshots and subsequent endorsements enter clinical history.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, on_patient, optional, past_day, transition};
mod documentation;
mod templates;
pub(super) const RULES: &str = "documentation_policies";
pub(super) const ASSIGNMENTS: &str = "documentation_assignments";
pub(super) const RECORDS: &[&str] = &[
    "progress_templates",
    "note_drafts",
    "signed_notes",
    "note_endorsements",
    RULES,
    ASSIGNMENTS,
];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(documentation::routes())
        .route(
            "/note-sites-model.js",
            asset(
                "text/javascript",
                include_str!("../static/note-sites-model.js"),
            ),
        )
        .route(
            "/note-sites.js",
            asset("text/javascript", include_str!("../static/note-sites.js")),
        )
        .route(
            "/note-sites.css",
            asset("text/css", include_str!("../static/note-sites.css")),
        )
        .route(
            "/chart-history.js",
            asset(
                "text/javascript",
                include_str!("../static/chart-history.js"),
            ),
        )
        .route(
            "/chart-history.css",
            asset("text/css", include_str!("../static/chart-history.css")),
        )
        .route(
            "/progress.js",
            asset("text/javascript", include_str!("../static/progress.js")),
        )
        .route(
            "/progress.css",
            asset("text/css", include_str!("../static/progress.css")),
        )
        .route("/api/care/note-templates", post(templates::publish))
        .route("/api/care/drafts", post(start))
        .route("/api/care/drafts/{id}/edit", post(edit))
        .route("/api/care/drafts/{id}/assign", post(assign))
        .route("/api/care/drafts/{id}/discard", post(discard))
        .route("/api/care/drafts/{id}/sign", post(sign))
        .route("/api/care/signed-notes/{id}/endorse", post(endorse))
}
fn denied() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Use the assigned clinical staff account for this action".into(),
    )
}
fn actor() -> ApiResult<auth::Actor> {
    auth::current_actor()
        .filter(|a| matches!(a.role.as_str(), "admin" | "clinician"))
        .ok_or_else(denied)
}
fn member(c: &Connection, id: i64) -> ApiResult<Value> {
    team::directory(c)?
        .into_iter()
        .find(|p| p["id"] == id && matches!(p["role"].as_str(), Some("admin" | "clinician")))
        .ok_or_else(|| bad("Choose an active clinician or administrator"))
}
fn checked(c: &Connection, id: i64, v: &Value, admin_override: bool) -> ApiResult<Value> {
    let d = on_patient(c, integer(v, "patient_id")?, "note_drafts", id)?;
    check_revision(&d, v)?;
    if d["status"] != "draft" {
        return Err(conflict("This note is already signed or discarded"));
    }
    let author = actor()?;
    if d["assignee"]["id"] != author.id && !(admin_override && author.role == "admin") {
        return Err(denied());
    }
    Ok(d)
}
fn context(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    let p = record(c, "patients", pid)?;
    let day = past_day(v, "service_date")?;
    let mut appt = Value::Null;
    if !v["appointment_id"].is_null() {
        let a = on_patient(c, pid, "appointments", integer(v, "appointment_id")?)?;
        if !active(&a) || timestamp(&a, "start")?.date() != day {
            return Err(bad("Link an active or completed visit on the service date"));
        }
        appt = json!({"id":a["id"],"start":a["start"],"provider":a["provider"],"operatory":a["operatory"],"reason":a["reason"]});
        if let Some(other) = a["secondary_provider"].as_str().filter(|s| !s.is_empty()) {
            appt["secondary_provider"] = json!(other);
        }
    }
    let mut lines = vec![];
    let mut ids = BTreeSet::new();
    for raw in v["procedure_ids"]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("Link up to 100 procedures"))?
    {
        let id = raw
            .as_i64()
            .filter(|id| ids.insert(*id))
            .ok_or_else(|| bad("Select each procedure once"))?;
        let s = on_patient(c, pid, "procedures", id)?;
        lines.push(json!({"id":id,"code":s["code"],"description":s["description"],"tooth":s["tooth"],"surfaces":s["surfaces"],"provider":s["provider"],"status":s["status"]}));
    }
    Ok(json!({"patient_name":p["name"],"dob":p["dob"],"visit":appt,"services":lines}))
}
// Explicit note associations survive even without a linked procedure.
// Preserve the clinician's order. The UI expands any ranges before review.
fn tooth_numbers(v: &Value) -> ApiResult<Vec<&str>> {
    let Some(raw) = v.get("tooth_numbers") else {
        return Ok(Vec::new());
    };
    let items = raw
        .as_array()
        .filter(|a| a.len() <= 104)
        .ok_or_else(|| bad("Select up to 104 Universal tooth numbers"))?;
    let mut seen = BTreeSet::new();
    items
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|n| teeth::universal(n) && seen.insert(*n))
                .ok_or_else(|| bad("Select each valid Universal tooth identifier only once"))
        })
        .collect()
}
fn content(c: &Connection, pid: i64, v: &Value, new: bool) -> ApiResult<Value> {
    object(
        v,
        &[
            "title",
            "body",
            "provider",
            "secondary_provider",
            "tooth_numbers",
            "template_id",
            "service_date",
            "appointment_id",
            "procedure_ids",
            "answers",
        ],
    )?;
    let title = text(v, "title")?;
    let provider = optional(v, "provider")?;
    if title.len() > 160 || provider.len() > 140 {
        return Err(bad("Use a brief title and provider name"));
    }
    let secondary = optional(v, "secondary_provider")?;
    let key = |name: &str| {
        name.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    if secondary.len() > 140
        || secondary.chars().any(char::is_control)
        || (!secondary.is_empty() && (provider.is_empty() || key(secondary) == key(provider)))
    {
        return Err(bad(
            "Supply a primary provider and a distinct additional provider of up to 140 bytes",
        ));
    }
    let teeth = tooth_numbers(v)?;
    let snapshot = context(c, pid, v)?;
    let (rendered, missing) = templates::render(c, v, new)?;
    Ok(
        json!({"title":title,"body":optional(v,"body")?,"provider":provider,"secondary_provider":secondary,"tooth_numbers":teeth,"template_id":v["template_id"],
        "service_date":text(v,"service_date")?,"appointment_id":v["appointment_id"],"procedure_ids":v["procedure_ids"],
        "answers":v["answers"],"rendered":rendered,"missing":missing,"context":snapshot}),
    )
}
async fn start(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(&v, &["patient_id", "request_id", "content"])?;
    let staff = actor()?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(d) = cashier::previous(&tx, "note_drafts", &v)? {
        if d["recorded_by"]["id"] != staff.id {
            return Err(denied());
        }
        return Ok((StatusCode::OK, Json(d)));
    }
    let fields = content(&tx, pid, &v["content"], true)?;
    let out = create(
        &tx,
        "note_drafts",
        json!({"patient_id":pid,"assignee":member(&tx,staff.id)?,"content":fields,"request":v,"status":"draft","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
async fn edit(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "revision", "content"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut d = checked(&tx, id, &v, false)?;
    if d["content"]["template_id"] != v["content"]["template_id"] {
        return Err(conflict(
            "A draft retains its original template. Start a new note to use another template.",
        ));
    }
    if (d["content"]["tooth_numbers"]
        .as_array()
        .is_some_and(|ids| !ids.is_empty())
        && v["content"].get("tooth_numbers").is_none())
        || (d["content"]["secondary_provider"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
            && v["content"].get("secondary_provider").is_none())
    {
        return Err(conflict(
            "Refresh the draft to review the current tooth and provider links",
        ));
    }
    let latest = content(&tx, integer(&d, "patient_id")?, &v["content"], false)?;
    let event = json!({"status":"draft","action":"edit","prior":d["content"]});
    d["content"] = latest;
    transition(&tx, "note_drafts", &mut d, event)?;
    tx.commit()?;
    Ok(Json(d))
}
async fn assign(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "revision", "assignee_id", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut d = checked(&tx, id, &v, true)?;
    let assignee = member(&tx, integer(&v, "assignee_id")?)?;
    if d["assignee"]["id"] == assignee["id"] {
        return Err(bad("Select a different team member"));
    }
    let event = json!({"status":"draft","action":"assign","note":text(&v,"reason")?,"from":d["assignee"],"to":assignee});
    d["assignee"] = assignee;
    transition(&tx, "note_drafts", &mut d, event)?;
    tx.commit()?;
    Ok(Json(d))
}
async fn discard(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "revision", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut d = checked(&tx, id, &v, false)?;
    transition(
        &tx,
        "note_drafts",
        &mut d,
        json!({"status":"discarded","action":"discard","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(d))
}
fn reviewer(c: &Connection, v: &Value, signer: i64) -> ApiResult<Value> {
    let id = integer(v, "reviewer_id")?;
    if id == signer {
        return Err(bad("Another clinician must provide the second attestation"));
    }
    member(c, id)
}
async fn sign(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["patient_id", "revision", "reviewer_id", "attest"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut d = checked(&tx, id, &v, false)?;
    let pid = integer(&d, "patient_id")?;
    let line = &d["content"];
    if v["attest"] != true
        || line["rendered"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        || line["missing"] != json!([])
    {
        return Err(bad(
            "Complete the note, answer required prompts and attest before signing",
        ));
    }
    if context(&tx, pid, line)? != line["context"] {
        return Err(conflict(
            "Patient, visit or treatment changed. Edit and review the current details before signing.",
        ));
    }
    let review = if !v["reviewer_id"].is_null() {
        reviewer(&tx, &v, actor()?.id)?
    } else {
        Value::Null
    };
    let signed = create(
        &tx,
        "signed_notes",
        json!({"patient_id":pid,"service_date":line["service_date"],"title":line["title"],
        "body":line["rendered"],"provider":line["provider"],"secondary_provider":line["secondary_provider"].as_str().unwrap_or_default(),"tooth_numbers":tooth_numbers(line)?,"appointment_id":line["appointment_id"],"procedure_ids":line["procedure_ids"],
        "template_id":line["template_id"],"context":line["context"],"draft_id":id,"prepared_by":d["recorded_by"],"reviewer":review}),
    )?;
    d["signed_note_id"] = signed["id"].clone();
    transition(
        &tx,
        "note_drafts",
        &mut d,
        json!({"status":"signed","action":"sign","signed_note_id":signed["id"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(signed)))
}
async fn endorse(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "last_id",
            "action",
            "body",
            "reviewer_id",
            "attest",
        ],
    )?;
    let signer = actor()?;
    if v["attest"] != true {
        return Err(bad("Review and attest to the follow-up entry"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let note = on_patient(&tx, integer(&v, "patient_id")?, "signed_notes", id)?;
    let all = list(&tx, "note_endorsements")?
        .into_iter()
        .filter(|x| x["signed_note_id"] == id)
        .collect::<Vec<_>>();
    if all.last().map(|e| &e["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "This note has new entries. Read them before continuing.",
        ));
    }
    let mut assigned = &note["reviewer"];
    for event in &all {
        match event["action"].as_str() {
            Some("reassign") => assigned = &event["reviewer"],
            Some("cosign") => assigned = &Value::Null,
            _ => (),
        }
    }
    let action = text(&v, "action")?;
    let (review, body) = match action {
        "reassign" => {
            if signer.role != "admin" || assigned.is_null() {
                return Err(denied());
            }
            let next = reviewer(&tx, &v, integer(&note["recorded_by"], "id")?)?;
            if next["id"] == assigned["id"] {
                return Err(bad("Choose a new reviewer"));
            }
            (next, text(&v, "body")?)
        }
        "cosign" => {
            if assigned["id"] != signer.id || note["recorded_by"]["id"] == signer.id {
                return Err(denied());
            }
            (Value::Null, optional(&v, "body")?)
        }
        "addendum" => (Value::Null, text(&v, "body")?),
        _ => return Err(bad("Choose an addendum or review action")),
    };
    let follow = create(
        &tx,
        "note_endorsements",
        json!({"patient_id":note["patient_id"],"signed_note_id":id,
        "action":action,"reviewer":review,"body":body}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(follow)))
}
