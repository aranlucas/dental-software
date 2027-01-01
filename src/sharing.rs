//! Personal, expiring file releases. The kiosk never lists a chart or opens a
//! staff URL. Each individual pass must opt in to one reviewed release.
use super::*;
use std::collections::BTreeSet;
use workflow::{create, object, on_patient, signed_attempt};
pub(crate) const SHARE: &str = "patient_shares";
pub(crate) const REVOKE: &str = "share_withdrawals";
pub(crate) const RECEIPT: &str = "share_receipts";
pub(crate) const RECORDS: &[&str] = &[SHARE, REVOKE, RECEIPT];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/sharing.js",
            asset("text/javascript", include_str!("../static/sharing.js")),
        )
        .route(
            "/sharing.css",
            asset("text/css", include_str!("../static/sharing.css")),
        )
        .route("/api/sharing/prepare", post(prepare))
        .route("/api/sharing/withdraw", post(withdraw))
}
fn label<'a>(v: &'a Value, key: &str, n: usize) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.chars().count() > n || s.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use up to {n} printable characters in {key}."
        )));
    }
    Ok(s)
}
fn identity(p: &Value) -> String {
    sha256_hex(&json!([p["id"], p["name"], p["dob"], p["status"]]).to_string())
}
fn unavailable() -> ApiError {
    conflict(
        "This release has changed, expired or been withdrawn. Please ask the practice to review it.",
    )
}
pub(super) fn file(c: &Connection, id: i64, doc: &Value) -> ApiResult<Vec<u8>> {
    let data:Option<(String,Vec<u8>)>=c.query_row("SELECT media_type, content FROM files WHERE id=? AND length(content) BETWEEN 1 AND 5242880",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let Some((mime, bytes)) = data else {
        return Err(unavailable());
    };
    let valid = match mime.as_str() {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "application/pdf" => bytes.starts_with(b"%PDF-"),
        _ => false,
    };
    if !valid || doc["media_type"] != mime || doc["byte_count"] != bytes.len() {
        return Err(unavailable());
    }
    Ok(bytes)
}
pub(super) fn checked(c: &Connection, pid: i64, entry: &Value) -> ApiResult<Value> {
    object(entry, &["document_id", "revision", "title"])?;
    let title = label(entry, "title", 100)?;
    let id = integer(entry, "document_id")?;
    let doc = on_patient(c, pid, "documents", id)?;
    workflow::check_revision(&doc, entry)?;
    if !matches!(
        doc["media_type"].as_str(),
        Some("image/png" | "image/jpeg" | "application/pdf")
    ) {
        return Err(bad(
            "Choose a PNG or JPEG display image, or a PDF. DICOM source files cannot be released.",
        ));
    }
    let bytes = file(c, id, &doc)?;
    Ok(
        json!({"document_id":id,"revision":doc["revision"],"title":title,
 "media_type":doc["media_type"],"byte_count":bytes.len(),"digest":sha256_bytes(&bytes)}),
    )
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
            "patient_id",
            "patient",
            "title",
            "through",
            "files",
            "reviewed_originals",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, earlier) = signed_attempt(&tx, SHARE, &v)?;
    if let Some(prior) = earlier {
        return Ok(Json(prior));
    }
    let pid = integer(&v, "patient_id")?;
    let p = record(&tx, "patients", pid)?;
    if p["status"] != "active" || v["patient"] != cases::decisions::identity(&p) {
        return Err(conflict(
            "Review the current patient name and date of birth before sharing files.",
        ));
    }
    let title = label(&v, "title", 100)?;
    let through = date(&v, "through")?;
    let today = Local::now().date_naive();
    if !(0..=29).contains(&(through - today).num_days()) {
        return Err(bad("Choose an end date within 30 days, including today."));
    }
    if v["reviewed_originals"] != true {
        return Err(bad("Review each full file, including embedded details."));
    }
    let selection = v["files"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 10)
        .ok_or_else(|| bad("Choose 1–10 files."))?;
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut files = Vec::new();
    for entry in selection {
        let r = checked(&tx, pid, entry)?;
        if !ids.insert(integer(&r, "document_id")?)
            || !names.insert(text(&r, "title")?.to_lowercase())
        {
            return Err(bad("Choose each file once and give it a distinct title."));
        }
        files.push(r);
    }
    let share = create(
        &tx,
        SHARE,
        json!({"patient_id":pid,"title":title,"through":through,"files":files,"identity":identity(&p),
 "reviewed_originals":true,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(share))
}
fn withdrawn(c: &Connection, id: i64) -> ApiResult<bool> {
    Ok(list(c, REVOKE)?.iter().any(|r| r["share_id"] == id))
}
async fn withdraw(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["patient_id", "share_id", "reason", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, REVOKE, &v)?;
    if let Some(row) = prior {
        return Ok(Json(row));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "share_id")?;
    on_patient(&tx, pid, SHARE, id)?;
    if withdrawn(&tx, id)? {
        return Err(conflict("This release has already been withdrawn."));
    }
    let reason = label(&v, "reason", 400)?;
    let row = create(
        &tx,
        REVOKE,
        json!({"patient_id":pid,"share_id":id,"reason":reason,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
fn current(c: &Connection, p: &Value, id: i64) -> ApiResult<Value> {
    let pid = integer(p, "id")?;
    let r = on_patient(c, pid, SHARE, id)?;
    if r["identity"] != identity(p)
        || date(&r, "through")? < Local::now().date_naive()
        || withdrawn(c, id)?
    {
        return Err(unavailable());
    }
    for entry in r["files"].as_array().ok_or_else(unavailable)? {
        let doc = on_patient(c, pid, "documents", integer(entry, "document_id")?)?;
        if doc["revision"] != entry["revision"]
            || doc["media_type"] != entry["media_type"]
            || doc["byte_count"] != entry["byte_count"]
        {
            return Err(unavailable());
        }
    }
    Ok(r)
}
pub(crate) fn release(c: &Connection, p: &Value, v: &Value) -> ApiResult<Value> {
    if v["share_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "share_id")?;
    current(c, p, id)?;
    audit(c, "issued_file_release", SHARE, id)?;
    Ok(json!(id))
}
fn received(c: &Connection, id: i64) -> ApiResult<bool> {
    Ok(list(c, RECEIPT)?.iter().any(|row| row["share_id"] == id))
}
pub(crate) fn view(c: &Connection, p: &Value, scope: &Value) -> ApiResult<Value> {
    let Some(id) = scope["share_id"].as_i64() else {
        return Ok(Value::Null);
    };
    let Ok(r) = current(c, p, id) else {
        return Ok(Value::Null);
    };
    let entries = r["files"].as_array().ok_or_else(unavailable)?;
    let files=entries.iter().enumerate().map(|(index,e)|{
    let opened=scope["opened"].as_array().is_some_and(|a|a.iter().any(|i|i==index));
    json!({"index":index,"title":e["title"],"media_type":e["media_type"],"byte_count":e["byte_count"],"opened":opened})
 }).collect::<Vec<_>>();
    Ok(json!({"title":r["title"],"through":r["through"],"received":received(c,id)?,"files":files}))
}
pub(crate) fn open(c: &Connection, p: &Value, scope: &mut Value, v: &Value) -> ApiResult<Response> {
    object(v, &["action", "index"])?;
    let id = scope["share_id"].as_i64().ok_or_else(unavailable)?;
    let r = current(c, p, id)?;
    let index = usize::try_from(integer(v, "index")?).map_err(|_| unavailable())?;
    let entry = r["files"].get(index).ok_or_else(unavailable)?;
    let doc_id = integer(entry, "document_id")?;
    let bytes = file(c, doc_id, entry)?;
    if sha256_bytes(&bytes) != entry["digest"] {
        return Err(unavailable());
    }
    let opened = scope["opened"].as_array_mut().ok_or_else(unavailable)?;
    if !opened.iter().any(|v| v == index) {
        opened.push(json!(index));
    }
    audit(c, "portal_file_opened", "documents", doc_id)?;
    file_response(text(entry, "media_type")?, bytes)
}
pub(super) fn file_response(mime: &str, bytes: Vec<u8>) -> ApiResult<Response> {
    let disposition = match mime {
        "application/pdf" => "attachment; filename=enamel-file.pdf",
        "image/jpeg" => "attachment; filename=enamel-file.jpg",
        "image/png" => "attachment; filename=enamel-file.png",
        _ => return Err(unavailable()),
    };
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_owned()),
            (header::CONTENT_DISPOSITION, disposition.to_owned()),
            (header::CONTENT_SECURITY_POLICY, "sandbox".to_owned()),
            (header::CACHE_CONTROL, "no-store".to_owned()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        bytes,
    )
        .into_response())
}
pub(crate) fn acknowledge(c: &Connection, p: &Value, scope: &Value, v: &Value) -> ApiResult<()> {
    object(v, &["action", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm that you received the files."));
    }
    let id = scope["share_id"].as_i64().ok_or_else(unavailable)?;
    let r = current(c, p, id)?;
    if received(c, id)? {
        return Ok(());
    }
    let n = r["files"].as_array().ok_or_else(unavailable)?.len();
    if !scope["opened"]
        .as_array()
        .is_some_and(|a| (0..n).all(|i| a.iter().any(|u| u == i)))
    {
        return Err(conflict("Open all shared files before confirming receipt."));
    }
    create(
        c,
        RECEIPT,
        json!({"patient_id":p["id"],"share_id":id,"count":n}),
    )?;
    Ok(())
}
