//! A clinical register for outside oral pathology, separate from fabrication
//! orders and accounts payable. No order or patient information is sent.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, on_patient, optional, signed_attempt};
mod accession;
mod followup;
pub(crate) mod handoff;
mod results;
pub(super) const CASE: &str = "pathology_cases";
pub(super) const EVENT: &str = "pathology_events";
pub(super) const RECORDS: &[&str] = &[CASE, EVENT];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/pathology/requisition/{id}", get(requisition))
        .route(
            "/pathology-results.js",
            asset(
                "text/javascript",
                include_str!("../static/pathology-results.js"),
            ),
        )
        .route(
            "/pathology-contact.js",
            asset(
                "text/javascript",
                include_str!("../static/pathology-contact.js"),
            ),
        )
        .route(
            "/pathology-handoff.js",
            asset(
                "text/javascript",
                include_str!("../static/pathology-handoff.js"),
            ),
        )
        .route("/api/pathology/order", post(order))
        .route("/api/pathology/update", post(update))
        .route(
            "/pathology.js",
            asset("text/javascript", include_str!("../static/pathology.js")),
        )
        .route(
            "/pathology.css",
            asset("text/css", include_str!("../static/pathology.css")),
        )
}
fn value<'a>(v: &'a Value, k: &str, max: usize, required: bool) -> ApiResult<&'a str> {
    let x = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if x.chars().count() > max
        || x.chars()
            .any(|c| c.is_control() && (max <= 300 || !matches!(c, '\r' | '\n' | '\t')))
    {
        return Err(bad(&format!("Check {k}. Use up to {max} characters.")));
    }
    Ok(x)
}
fn reference_no<'a>(v: &'a Value, key: &str) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.len() > 60
        || !s.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'/' | b'-' | b'_'))
    {
        return Err(bad(
            "Use a reference of up to 60 letters, digits, dashes, underscores, periods or slashes.",
        ));
    }
    Ok(s)
}
fn checked_time(v: &Value, k: &str) -> ApiResult<NaiveDateTime> {
    let at = timestamp(v, k)?;
    if v[k] != at.format("%Y-%m-%dT%H:%M").to_string() || at > Local::now().naive_local() {
        return Err(bad(
            "Record the actual date and local time through the current minute.",
        ));
    }
    Ok(at)
}
fn date_after(v: &Value, key: &str, start: NaiveDate) -> ApiResult<NaiveDate> {
    let day = canonical_day(text(v, key)?)?;
    if day < start {
        return Err(bad("Set the due date on or after the recorded activity."));
    }
    Ok(day)
}
fn save_state(c: &Connection, case: &mut Value, entry: &Value) -> ApiResult<()> {
    case["last_id"] = entry["id"].clone();
    case["revision"] = json!(integer(case, "revision")? + 1);
    let id = integer(case, "id")?;
    save(c, CASE, id, case)?;
    audit(c, "pathology_register", CASE, id)
}
fn responsible(c: &Connection, case: &mut Value, v: &Value) -> ApiResult<()> {
    if !matches!(v["priority"].as_str(), Some("routine" | "priority")) {
        return Err(bad("Select routine or priority review."));
    }
    case["owner"] = clinical_links::owner(c, integer(v, "owner_id")?)?;
    case["priority"] = v["priority"].clone();
    Ok(())
}
fn collection(c: &Connection, v: &Value, pid: i64) -> ApiResult<Value> {
    object(
        v,
        &[
            "patient_id",
            "identity",
            "appointment_id",
            "visit",
            "surgery_id",
            "surgery_revision",
            "reference",
            "collected",
            "items",
            "lab_id",
            "lab_name",
            "provider",
            "request",
            "context",
            "owner_id",
            "priority",
            "due_date",
            "request_id",
            "confirm",
            "case_id",
            "revision",
            "reason",
        ],
    )?;
    let aid = integer(v, "appointment_id")?;
    let a = on_patient(c, pid, "appointments", aid)?;
    let snap = json!({"id":aid,"provider":a["provider"],"start":a["start"],"status":a["status"],"operatory":a["operatory"]});
    if v["visit"] != snap || !surgery::timeline::attended(&a) {
        return Err(conflict(
            "Review the attended appointment and current details.",
        ));
    }
    let when = checked_time(v, "collected")?;
    let day = timestamp(&a, "start")?.date();
    let surgery = if !v["surgery_id"].is_null() {
        let s = on_patient(c, pid, surgery::CASE, integer(v, "surgery_id")?)?;
        if s["appointment_id"] != aid
            || s["revision"] != v["surgery_revision"]
            || !matches!(
                s["stage"].as_str(),
                Some("procedure" | "recovery" | "signed")
            )
            || when < timestamp(&s["timing"], "timeout")?
            || when > timestamp(&s["timing"], "timeout")? + chrono::Duration::hours(24)
            || (s["timing"]["departure"]["at"].is_string()
                && when > timestamp(&s["timing"]["departure"], "at")?)
        {
            return Err(conflict(
                "Review the surgical case and time against the visit timeline.",
            ));
        }
        json!({"id":s["id"],"revision":s["revision"],"procedure":s["procedure"],"report_id":s["report_id"]})
    } else {
        if when.date() != day || !v["surgery_revision"].is_null() {
            return Err(bad("Choose an encounter on the collection date."));
        }
        Value::Null
    };
    let lab = record(c, "laboratories", integer(v, "lab_id")?)?;
    if lab["name"] != v["lab_name"] || lab["active"] != true {
        return Err(conflict("Select an active laboratory and check its name."));
    }
    let reference = reference_no(v, "reference")?.to_uppercase();
    if list(c, EVENT)?
        .iter()
        .any(|e| e["reference"] == reference && e["case_id"] != v["case_id"])
    {
        return Err(conflict(
            "That reference has already been used. Keep it unique across the practice.",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut items = vec![];
    for r in v["items"]
        .as_array()
        .filter(|a| (1..=20).contains(&a.len()))
        .ok_or_else(|| bad("List one through twenty individually identified specimens."))?
    {
        object(r, &["label", "site", "tooth", "description"])?;
        let label = reference_no(r, "label")?.to_uppercase();
        if !seen.insert(label.clone()) {
            return Err(bad("Use a distinct label for each specimen."));
        }
        let tooth = optional(r, "tooth")?.to_uppercase();
        if !tooth.is_empty() && !teeth::universal(&tooth) {
            return Err(bad("Use a Universal tooth number or leave it blank."));
        }
        items.push(json!({"label":label,"site":value(r,"site",180,true)?,"tooth":tooth,"description":value(r,"description",500,false)?}));
    }
    Ok(
        json!({"action":"register","appointment_id":aid,"visit":snap,"surgery":surgery,"reference":reference,"collected":v["collected"],"at":v["collected"],"service_date":when.date(),"lab_id":lab["id"],"lab_name":lab["name"],"provider":value(v,"provider",150,true)?,"items":items,"request":value(v,"request",1500,true)?,"context":value(v,"context",2500,false)?,"due_date":date_after(v,"due_date",when.date())?}),
    )
}
fn order_summary(entry: &Value) -> ApiResult<String> {
    let mut lines = vec![
        format!(
            "Collected · {} · {}",
            text(entry, "collected")?.replace('T', " "),
            text(entry, "provider")?
        ),
        format!(
            "Laboratory · {} · Due {}",
            text(entry, "lab_name")?,
            text(entry, "due_date")?
        ),
        format!("Request · {}", text(entry, "request")?),
    ];
    if !optional(entry, "context")?.is_empty() {
        lines.push(text(entry, "context")?.to_owned());
    }
    for r in entry["items"].as_array().unwrap() {
        lines.push(
            ["label", "site", "tooth", "description"]
                .iter()
                .filter_map(|k| r[*k].as_str().filter(|s| !s.is_empty()))
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
    Ok(lines.join("\n"))
}
async fn order(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    clinical_links::identity(&tx, &v)?;
    let pid = integer(&v, "patient_id")?;
    let mut entry = collection(&tx, &v, pid)?;
    let mut case = if v["case_id"].is_null() {
        if v["revision"] != 0 || !optional(&v, "reason")?.is_empty() {
            return Err(bad("Start a new request without a correction."));
        }
        let mut item = create(&tx, CASE, json!({"patient_id":pid,"stage":"registered"}))?;
        item["revision"] = json!(0);
        item
    } else {
        let item = on_patient(&tx, pid, CASE, integer(&v, "case_id")?)?;
        check_revision(&item, &v)?;
        if item["stage"] != "registered"
            || item["issue_id"].is_i64()
            || item["appointment_id"] != entry["appointment_id"]
        {
            return Err(conflict(
                "Correct the original visit before dispatch. Resolve any open issue first.",
            ));
        }
        entry["supersedes_id"] = item["order_id"].clone();
        entry["reason"] = json!(value(&v, "reason", 1000, true)?);
        item
    };
    responsible(&tx, &mut case, &v)?;
    for k in [
        "appointment_id",
        "surgery",
        "reference",
        "collected",
        "provider",
        "lab_id",
        "lab_name",
        "due_date",
    ] {
        case[k] = entry[k].clone();
    }
    case["stage_at"] = entry["collected"].clone();
    entry["patient_id"] = json!(pid);
    entry["identity"] = v["identity"].clone();
    entry["title"] = json!(format!(
        "Pathology request · {}",
        text(&entry, "reference")?
    ));
    entry["description"] = json!(order_summary(&entry)?);
    entry["case_id"] = case["id"].clone();
    entry["owner"] = case["owner"].clone();
    entry["priority"] = case["priority"].clone();
    entry["stage"] = case["stage"].clone();
    entry["request_id"] = v["request_id"].clone();
    entry["fingerprint"] = json!(fp);
    let saved = create(&tx, EVENT, entry)?;
    case["order_id"] = saved["id"].clone();
    save_state(&tx, &mut case, &saved)?;
    tx.commit()?;
    Ok(Json(saved))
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
            "case_id",
            "revision",
            "identity",
            "order_id",
            "action",
            "at",
            "data",
            "notes",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    clinical_links::identity(&tx, &v)?;
    let pid = integer(&v, "patient_id")?;
    let mut case = on_patient(&tx, pid, CASE, integer(&v, "case_id")?)?;
    check_revision(&case, &v)?;
    if case["order_id"] != v["order_id"] || case["stage"] == "cancelled" {
        return Err(conflict("Review the current request before updating."));
    }
    if v["action"] == "send" {
        checked_order(&tx, &case)?;
    }
    let t = checked_time(&v, "at")?;
    if t < timestamp(&case, "stage_at")? {
        return Err(conflict("The update precedes the current stage."));
    }
    let action = text(&v, "action")?;
    if v["action"] != action {
        return Err(bad("Select a listed action."));
    }
    let mut entry = json!({"action":action,"service_date":t.date(),"at":v["at"],"case_id":case["id"],"order_id":case["order_id"],"reference":case["reference"],"provider":case["provider"],"appointment_id":case["appointment_id"],"patient_id":pid,"previous_id":case["last_id"],"notes":value(&v,"notes",2000,true)?,"request_id":v["request_id"],"fingerprint":fp});
    let mut lines = vec![format!(
        "{} · {}",
        t.format("%Y-%m-%d %H:%M"),
        text(&case, "lab_name")?
    )];
    let label = accession::apply(&tx, &mut case, &v, &mut entry, &mut lines)?;
    lines.push(text(&entry, "notes")?.to_owned());
    entry["title"] = json!(format!("{label} · {}", text(&case, "reference")?));
    entry["description"] = json!(lines.join("\n"));
    for k in ["stage", "due_date", "priority", "owner"] {
        entry[k] = case[k].clone();
    }
    let saved = create(&tx, EVENT, entry)?;
    for k in [
        "dispatch_id",
        "receipt_id",
        "issue_id",
        "result_id",
        "review_id",
        "contact_id",
        "attempt_id",
        "closure_id",
    ] {
        if case[k] == -1 {
            case[k] = saved["id"].clone();
        }
    }
    save_state(&tx, &mut case, &saved)?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(super) fn guard_visit(c: &Connection, id: i64, prior: &Value, next: &Value) -> ApiResult<()> {
    if surgery::timeline::attended(next)
        && [
            "patient_id",
            "start",
            "end",
            "provider",
            "operatory",
            "office_id",
        ]
        .iter()
        .all(|k| prior[*k] == next[*k])
    {
        return Ok(());
    }
    let linked:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE kind=? AND json_extract(data,'$.appointment_id')=? AND json_extract(data,'$.stage')<>'cancelled')",params![CASE,id],|r|r.get(0))?;
    if linked {
        return Err(conflict(
            "Keep the original attended visit linked to the pathology request.",
        ));
    }
    Ok(())
}
pub(super) fn guard_timing(c: &Connection, id: i64, timing: &Value) -> ApiResult<()> {
    let mut q=c.prepare("SELECT data FROM records WHERE kind=? AND json_extract(data,'$.surgery.id')=? AND json_extract(data,'$.stage')<>'cancelled'")?;
    for r in q.query_map(params![CASE, id], |r| r.get::<_, String>(0))? {
        let case: Value =
            serde_json::from_str(&r?).map_err(|_| bad("Review the pathology request."))?;
        let at = timestamp(&case, "collected")?;
        if timing["timeout"].is_null()
            || at < timestamp(timing, "timeout")?
            || at > timestamp(timing, "timeout")? + chrono::Duration::hours(24)
            || (timing["departure"]["at"].is_string()
                && at > timestamp(&timing["departure"], "at")?)
        {
            return Err(conflict(
                "The change excludes a documented pathology collection. Review the linked request.",
            ));
        }
    }
    Ok(())
}
fn checked_order(c: &Connection, case: &Value) -> ApiResult<Value> {
    if case["stage"] != "registered" || case["issue_id"].is_i64() {
        return Err(conflict(
            "Review this request. Only pending, unblocked requests can be printed or dispatched.",
        ));
    }
    let order = on_patient(
        c,
        integer(case, "patient_id")?,
        EVENT,
        integer(case, "order_id")?,
    )?;
    clinical_links::identity(c, &order)?;
    let lab = record(c, "laboratories", integer(case, "lab_id")?)?;
    if lab["name"] != case["lab_name"] || lab["active"] != true {
        return Err(conflict(
            "Review the destination and correct the request before dispatch.",
        ));
    }
    Ok(order)
}
async fn requisition(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let case = record(&c, CASE, id)?;
    let order = checked_order(&c, &case)?;
    audit(
        &c,
        "read_pathology_requisition",
        EVENT,
        integer(&case, "order_id")?,
    )?;
    Ok(Json(
        json!({"case_id":id,"revision":case["revision"],"order_id":order["id"],"patient_id":case["patient_id"],"identity":order["identity"],"reference":order["reference"],"lab_name":order["lab_name"],"collected":order["collected"],"provider":order["provider"],"items":order["items"],"request":order["request"],"context":order["context"],"author":order["recorded_by"]["name"],"signed_at":order["created_at"]}),
    ))
}
