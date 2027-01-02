//! Preview the complete recipient view, sign that snapshot, then recheck the
//! patient, referral, professional, approval and files at each use.
use super::*;
use axum::response::{IntoResponse, Response};
use std::collections::BTreeSet;
mod bundle;
pub(crate) const PACKET: &str = "consult_packets";
pub(crate) const LOG: &str = "consult_packet_history";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/consult-packet.js",
            asset(
                "text/javascript",
                include_str!("../../static/consult-packet.js"),
            ),
        )
        .route("/api/consults/preview", post(preview))
        .route("/api/consults/prepare", post(prepare))
        .route("/api/consults/check", post(check))
        .route("/api/consults/archive", post(export))
        .route("/api/consults/delivery", post(delivery))
}
fn stale() -> ApiError {
    conflict("Review this referral packet again. It changed, expired or was withdrawn.")
}
fn label<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    let s = text(v, k)?;
    if s.chars().count() > 140 || s.chars().any(char::is_control) {
        return Err(bad(
            "Use single-line names and headings of up to 140 characters.",
        ));
    }
    Ok(s)
}

fn services(c: &Connection, r: &Value, sel: &Value) -> ApiResult<Vec<Value>> {
    let mut used = BTreeSet::new();
    let mut result = Vec::new();
    let selected = sel
        .as_array()
        .filter(|v| v.len() <= 24)
        .ok_or_else(|| bad("Choose up to 24 services."))?;
    for key in selected {
        let id = key
            .as_i64()
            .filter(|i| used.insert(*i))
            .ok_or_else(|| bad("Choose each requested service once."))?;
        let s = services::orders(r)
            .find(|s| s["service_id"] == id)
            .ok_or_else(|| bad("Choose a service from this referral."))?;
        let request = on_patient(c, integer(r, "patient_id")?, REVIEW, id)?;
        let d = &request["detail"];
        let mut service = json!({"code":d["code"],"description":d["description"],"tooth":d["tooth"],"surfaces":d["surfaces"],"requested_on":d["requested_on"],"target_date":d["target_date"]});
        if let Some(outcome) = s["result_id"].as_i64() {
            let outcome = record(c, REVIEW, outcome)?;
            let d = &outcome["detail"];
            if d["result"] != "completed" || r["direction"] != "incoming" {
                return Err(stale());
            }
            service["performed_on"] = d["performed_on"].clone();
            service["provider"] = d["provider"].clone();
        }
        result.push(service);
    }
    Ok(result)
}
fn material(c: &Connection, pid: i64, sel: &Value) -> ApiResult<Vec<Value>> {
    let mut seen = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut files = Vec::new();
    let mut total = 0;
    for entry in sel
        .as_array()
        .filter(|v| v.len() <= 10)
        .ok_or_else(|| bad("Select up to ten files."))?
    {
        let f = sharing::checked(c, pid, entry)?;
        total += integer(&f, "byte_count")?;
        if !seen.insert(integer(&f, "document_id")?)
            || !names.insert(text(&f, "title")?.to_lowercase())
        {
            return Err(bad("Choose different attachments and titles."));
        }
        if total > 20 * 1024 * 1024 {
            return Err(bad("Limit the combined files to 20 MiB."));
        }
        files.push(f);
    }
    Ok(files)
}
fn recipient(c: &Connection, r: &Value) -> ApiResult<Value> {
    if let Some(id) = r["directory"]["source_id"].as_i64() {
        let entry = sources::latest(c)?.remove(&id).ok_or_else(stale)?;
        let d = sources::active(c, integer(&entry, "id")?)?;
        if d["kind"] != "doctor" {
            return Err(stale());
        }
        Ok(json!({"name":d["name"],"organization":d["organization"],"version":d["id"]}))
    } else {
        Ok(json!({"name":r["contact"]}))
    }
}
fn build(c: &Connection, q: &Value, signer: &str, day: NaiveDate) -> ApiResult<Value> {
    object(
        q,
        &[
            "referral_id",
            "patient_id",
            "revision",
            "subject",
            "message",
            "sender",
            "callback",
            "service_ids",
            "files",
            "through",
            "include_phone",
            "endodontics",
            "pathology",
        ],
    )?;
    let pid = integer(q, "patient_id")?;
    let r = on_patient(c, pid, "referrals", integer(q, "referral_id")?)?;
    check_revision(&r, q)?;
    let p = record(c, "patients", pid)?;
    let through = canonical_day(text(q, "through")?)?;
    let today = Local::now().date_naive();
    if p["status"] != "active"
        || terminal(&r["status"])
        || through < today
        || through < day
        || through > day + chrono::Duration::days(30)
    {
        return Err(stale());
    }
    let target = recipient(c, &r)?;
    let mut patient = json!({"name":p["name"],"dob":p["dob"]});
    if q["include_phone"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to include the patient phone."))?
    {
        patient["phone"] = json!(text(&p, "phone")?);
    }
    let files = material(c, pid, &q["files"])?;
    let public=files.iter().map(|f|json!({"title":f["title"],"media_type":f["media_type"],"byte_count":f["byte_count"]})).collect::<Vec<_>>();
    let sheet = json!({"patient":patient,"recipient":target["name"],"organization":target["organization"],"specialty":r["specialty"],"direction":r["direction"],
   "sender":label(q,"sender")?,"callback":label(q,"callback")?,"subject":label(q,"subject")?,"message":pathology::handoff::message(c,&r,q)?,
   "services":services(c,&r,&q["service_ids"])?,"files":public,"reviewer":signer,"dated":day});
    let digest = sha256_hex(&json!([q, sheet, files, target]).to_string());
    Ok(json!({"letter":sheet,"files":files,"digest":digest}))
}

async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(q): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let sender = auth::current_actor().ok_or_else(stale)?;
    auth::permissions::guard(&c, PACKET, None, &q)?;
    let data = build(&c, &q, &sender.name, Local::now().date_naive())?;
    audit(
        &c,
        "review_packet",
        "referrals",
        integer(&q, "referral_id")?,
    )?;
    Ok(Json(data))
}

async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "plan",
            "digest",
            "recipient",
            "authority",
            "originals_checked",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, PACKET, &v)?;
    if let Some(row) = prior {
        return Ok(Json(row));
    }
    let sender = auth::current_actor().ok_or_else(stale)?;
    let q = &v["plan"];
    let data = build(&tx, q, &sender.name, Local::now().date_naive())?;
    if data["digest"] != v["digest"] || text(&v, "recipient")? != data["letter"]["recipient"] {
        return Err(stale());
    }
    if !data["files"].as_array().is_some_and(Vec::is_empty) && v["originals_checked"] != true {
        return Err(bad("Review the full attachments before approving."));
    }
    let row = workflow::create(
        &tx,
        PACKET,
        json!({"patient_id":q["patient_id"],"referral_id":q["referral_id"],"plan":q,"digest":data["digest"],
 "letter":data["letter"],"through":q["through"],"authority":text(&v,"authority")?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
pub(super) fn latest(c: &Connection, id: i64) -> ApiResult<Value> {
    Ok(list(c, LOG)?
        .into_iter()
        .rev()
        .find(|e| e["packet_id"] == id)
        .unwrap_or_default())
}
pub(super) fn current(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let row = on_patient(c, pid, PACKET, id)?;
    if latest(c, id)?["status"] == "withdrawn" {
        return Err(stale());
    }
    let mut data = build(
        c,
        &row["plan"],
        text(&row["letter"], "reviewer")?,
        date(&row["letter"], "dated")?,
    )?;
    if data["digest"] != row["digest"] || data["letter"] != row["letter"] {
        return Err(stale());
    }
    data["packet_id"] = json!(id);
    data["referral_id"] = row["referral_id"].clone();
    Ok(data)
}
fn approved(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["packet_id", "patient_id", "digest"])?;
    auth::permissions::guard(c, PACKET, None, v)?;
    let data = current(c, integer(v, "patient_id")?, integer(v, "packet_id")?)?;
    if data["digest"] != v["digest"] {
        return Err(stale());
    }
    Ok(data)
}
async fn check(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let data = approved(&c, &v)?;
    audit(&c, "check_packet", PACKET, integer(&v, "packet_id")?)?;
    Ok(Json(data))
}
async fn export(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Response> {
    origin(&h)?;
    let id = integer(&v, "packet_id")?;
    let (letter, files) = {
        let c = lock(&db)?;
        let data = approved(&c, &v)?;
        let mut files = Vec::new();
        for f in data["files"].as_array().ok_or_else(stale)? {
            let key = integer(f, "document_id")?;
            let d = on_patient(&c, integer(&v, "patient_id")?, "documents", key)?;
            files.push(sharing::file(&c, key, &d)?);
        }
        (data["letter"].clone(), files)
    };
    let bytes = tokio::task::spawn_blocking(move || bundle::encode(letter, files))
        .await
        .map_err(|_| bad("The referral archive could not be generated."))??;
    {
        let c = lock(&db)?;
        approved(&c, &v)?;
        audit(&c, "export_packet", PACKET, id)?;
    }
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=enamel-referral-{id}.zip"),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        bytes,
    )
        .into_response())
}
async fn delivery(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "packet_id",
            "last_id",
            "status",
            "method",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, LOG, &v)?;
    if let Some(row) = prior {
        return Ok(Json(row));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "packet_id")?;
    let packet = on_patient(&tx, pid, PACKET, id)?;
    let prev = latest(&tx, id)?;
    if prev["id"] != v["last_id"] || prev["status"] == "withdrawn" {
        return Err(stale());
    }
    choice(
        &v,
        "status",
        &["delivered", "received", "returned", "withdrawn"],
    )?;
    let method = match text(&v, "status")? {
        "withdrawn" => Value::Null,
        "received" | "returned" if prev["status"] == "delivered" => prev["method"].clone(),
        "delivered" if prev.is_null() || prev["status"] == "returned" => {
            current(&tx, pid, id)?;
            choice(&v, "method", &["hand", "post", "outside_exchange"])?;
            v["method"].clone()
        }
        _ => {
            return Err(conflict(
                "Review the latest handoff status before continuing.",
            ));
        }
    };
    let row = workflow::create(
        &tx,
        LOG,
        json!({"patient_id":pid,"packet_id":id,"referral_id":packet["referral_id"],"previous_id":prev["id"],
  "status":v["status"],"method":method,"note":text(&v,"note")?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    if v["status"] == "withdrawn" {
        specialist::terminate(&tx, id)?;
    }
    tx.commit()?;
    Ok(Json(row))
}
