//! Local portal intake. Uploads wait in separate staging storage. Only a
//! clinician or administrator can accept a file into the original chart.
use super::*;
use workflow::{create, object, on_patient, optional, signed_attempt};

pub(crate) const UPLOAD: &str = "patient_uploads";
pub(crate) const REVIEW: &str = "upload_reviews";
pub(super) const RECORDS: &[&str] = &[UPLOAD, REVIEW];
const MAX: usize = 5 * 1024 * 1024;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/uploads.js",
            asset("text/javascript", include_str!("../static/uploads.js")),
        )
        .route(
            "/uploads.css",
            asset("text/css", include_str!("../static/uploads.css")),
        )
        .route("/api/uploads/open", post(preview))
        .route("/api/uploads/review", post(review))
}
pub(crate) fn migrate(c: &Connection) -> ApiResult<()> {
    c.execute_batch(
        "CREATE TABLE staged_uploads(
     id INTEGER PRIMARY KEY REFERENCES records(id),
     content BLOB NOT NULL CHECK(length(content) BETWEEN 1 AND 5242880)
 )",
    )?;
    Ok(())
}
fn identity(p: &Value) -> String {
    sha256_hex(&json!([p["id"], p["name"], p["dob"], p["status"]]).to_string())
}
pub(crate) fn grant(p: &Value, enabled: bool) -> Value {
    if enabled {
        json!({"identity":identity(p),"items":[]})
    } else {
        Value::Null
    }
}
fn stale() -> ApiError {
    conflict("File intake is no longer available. Check the current patient and pass.")
}
fn check_key(p: &Value, grant: &Value) -> ApiResult<()> {
    if grant["identity"] != identity(p) {
        return Err(stale());
    }
    Ok(())
}
fn entries<'a>(p: &Value, grant: &'a Value) -> ApiResult<&'a [Value]> {
    check_key(p, grant)?;
    grant["items"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(stale)
}
fn outcome(c: &Connection, id: i64) -> ApiResult<Option<Value>> {
    Ok(list(c, REVIEW)?.into_iter().find(|r| r["upload_id"] == id))
}
pub(crate) fn view(c: &Connection, p: &Value, grant: &Value) -> ApiResult<Value> {
    let Ok(items) = entries(p, grant) else {
        return Ok(Value::Null);
    };
    let mut rows = Vec::new();
    for id in items.iter().filter_map(Value::as_i64) {
        let u = on_patient(c, integer(p, "id")?, UPLOAD, id)?;
        let review = outcome(c, id)?;
        let status = review
            .as_ref()
            .and_then(|r| r["decision"].as_str())
            .unwrap_or("pending");
        rows.push(json!({"title":u["title"],"kind":u["kind"],"byte_count":u["byte_count"],"media_type":u["media_type"],"status":status}));
    }
    Ok(json!({"available":5_usize.saturating_sub(items.len()),"items":rows}))
}
fn safe<'a>(v: &'a Value, k: &str, max: usize) -> ApiResult<&'a str> {
    let s = text(v, k)?;
    if s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use up to {max} printable characters in {k}."
        )));
    }
    Ok(s)
}
fn valid(mime: &str, bytes: &[u8]) -> bool {
    if bytes.len() > MAX {
        return false;
    }
    match mime {
        "image/png" => {
            bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                && bytes.ends_with(b"IEND\xaeB\x60\x82")
        }
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9"),
        "application/pdf" => {
            bytes.starts_with(b"%PDF-") && bytes.trim_ascii_end().ends_with(b"%%EOF")
        }
        _ => false,
    }
}
fn pending_duplicate(c: &Connection, pid: i64, digest: &str) -> ApiResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM staged_uploads s JOIN records r ON r.id=s.id WHERE json_extract(r.data,'$.patient_id')=? AND json_extract(r.data,'$.digest')=?)",params![pid,digest],|r|r.get(0))?)
}
pub(crate) fn decode(v: &Value) -> ApiResult<Vec<u8>> {
    let mime = text(v, "media_type")?;
    let encoded = v["content_base64"]
        .as_str()
        .filter(|s| s.len() <= MAX.div_ceil(3) * 4)
        .ok_or_else(|| bad("Choose a file up to 5 MiB."))?;
    let data = STANDARD
        .decode(encoded)
        .map_err(|_| bad("Could not read this file."))?;
    if !valid(mime, &data) {
        return Err(bad(
            "Use a complete PNG, JPEG or PDF up to 5 MiB. Check the file and its type.",
        ));
    }
    Ok(data)
}
pub(crate) fn from_office(
    c: &Connection,
    p: &Value,
    file: &Value,
    bytes: &[u8],
    link: Value,
) -> ApiResult<Value> {
    let mut g = grant(p, true);
    let input = json!({"title":file["title"],"media_type":file["media_type"],"content_base64":STANDARD.encode(bytes),"kind":"referral",
 "comment":"Received with a professional referral. Verify the file separately before filing.","confirm":true,"request_id":portal::secret()?});
    receive(c, p, &mut g, &input, link)?;
    Ok(g["items"][0].clone())
}
pub(crate) fn submit(c: &Connection, p: &Value, grant: &mut Value, v: &Value) -> ApiResult<()> {
    receive(c, p, grant, v, Value::Null)
}
fn receive(
    c: &Connection,
    p: &Value,
    grant: &mut Value,
    v: &Value,
    intake: Value,
) -> ApiResult<()> {
    object(
        v,
        &[
            "action",
            "title",
            "kind",
            "comment",
            "media_type",
            "content_base64",
            "confirm",
            "request_id",
        ],
    )?;
    let items = entries(p, grant)?;
    let pid = integer(p, "id")?;
    let title = safe(v, "title", 100)?;
    let kind = text(v, "kind")?;
    choice(v, "kind", &["insurance", "referral", "clinical", "other"])?;
    let note = optional(v, "comment")?;
    if note.chars().count() > 500
        || note
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err(bad("Limit the comment to 500 characters."));
    }
    let mime = text(v, "media_type")?;
    let data = decode(v)?;
    let digest = sha256_bytes(&data);
    let (fingerprint, replay) = signed_attempt(
        c,
        UPLOAD,
        &json!({"patient_id":pid,"title":title,"kind":kind,
  "comment":note,"media_type":mime,"digest":digest,"request_id":v["request_id"],"confirm":v["confirm"]}),
    )?;
    if let Some(item) = replay {
        if items.contains(&item["id"]) {
            return Ok(());
        }
        return Err(stale());
    }
    if items.len() >= 5 {
        return Err(conflict("This pass has reached its file limit."));
    }
    let total:i64=c.query_row("SELECT COUNT(*) FROM staged_uploads s JOIN records r ON r.id=s.id WHERE json_extract(r.data,'$.patient_id')=?",[pid],|r|r.get(0))?;
    if total >= 20 {
        return Err(conflict(
            "Ask the office to review earlier uploads before adding more.",
        ));
    }
    if pending_duplicate(c, pid, &digest)? {
        return Err(conflict("A copy is already awaiting review."));
    }
    let row = create(
        c,
        UPLOAD,
        json!({"patient_id":pid,"title":title,"kind":kind,"comment":note,
     "media_type":mime,"byte_count":data.len(),"digest":digest,"identity":identity(p),"intake":intake,
     "request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    c.execute(
        "INSERT INTO staged_uploads(id,content) VALUES(?,?)",
        params![integer(&row, "id")?, data],
    )?;
    grant["items"]
        .as_array_mut()
        .ok_or_else(stale)?
        .push(row["id"].clone());
    Ok(())
}
fn mismatch() -> ApiError {
    conflict(
        "The staged file does not match the submitted record. Review practice storage before continuing.",
    )
}
pub(crate) fn content(c: &Connection, u: &Value) -> ApiResult<Vec<u8>> {
    let data: Option<Vec<u8>> = c
        .query_row(
            "SELECT content FROM staged_uploads WHERE id=?",
            [integer(u, "id")?],
            |r| r.get(0),
        )
        .optional()?;
    let bytes = data.ok_or_else(mismatch)?;
    if !valid(text(u, "media_type")?, &bytes)
        || bytes.len() != integer(u, "byte_count")? as usize
        || sha256_bytes(&bytes) != u["digest"]
    {
        return Err(mismatch());
    }
    Ok(bytes)
}
pub(crate) fn verify(c: &Connection) -> ApiResult<i64> {
    let n = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0));
    let missing = n(
        "SELECT count(*) FROM staged_uploads s LEFT JOIN records r ON r.id=s.id AND r.kind IN ('patient_uploads','professional_attachments') WHERE r.id IS NULL",
    )?;
    if missing != 0 {
        return Err(mismatch());
    }
    let mut done = std::collections::BTreeSet::new();
    for r in list(c, REVIEW)? {
        let id = integer(&r, "upload_id")?;
        let pid = integer(&r, "patient_id")?;
        if !done.insert(id) {
            return Err(mismatch());
        }
        on_patient(c, pid, UPLOAD, id)?;
        if r["decision"] == "filed" {
            on_patient(c, pid, "documents", integer(&r, "document_id")?)?;
        } else if r["decision"] != "declined" || !r["document_id"].is_null() {
            return Err(mismatch());
        }
    }
    let mut count = consults::incoming::files::verify(c)?;
    for r in list(c, UPLOAD)? {
        if done.contains(&integer(&r, "id")?) {
            continue;
        }
        content(c, &r)?;
        count += 1;
    }
    if n("SELECT count(*) FROM staged_uploads")? != count {
        return Err(mismatch());
    }
    Ok(count)
}
fn pending(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "upload_id")?;
    let row = on_patient(c, integer(v, "patient_id")?, UPLOAD, id)?;
    if outcome(c, id)?.is_some() {
        return Err(conflict("This upload has already been reviewed."));
    }
    if v["digest"] != row["digest"] {
        return Err(conflict("Refresh the list before reviewing this file."));
    }
    Ok(row)
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Response> {
    origin(&headers)?;
    object(&v, &["patient_id", "upload_id", "digest"])?;
    let c = lock(&db)?;
    let u = pending(&c, &v)?;
    let bytes = content(&c, &u)?;
    let mime = text(&u, "media_type")?;
    let disposition = match mime {
        "image/png" => "attachment; filename=enamel-incoming.png",
        "image/jpeg" => "attachment; filename=enamel-incoming.jpg",
        "application/pdf" => "attachment; filename=enamel-incoming.pdf",
        _ => return Err(mismatch()),
    };
    audit(&c, "open_pending_upload", UPLOAD, integer(&u, "id")?)?;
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
fn file(c: &Connection, u: &Value, v: &Value) -> ApiResult<Value> {
    object(v, &["name", "category", "tooth", "note", "reviewed"])?;
    if v["reviewed"] != true {
        return Err(bad(
            "Review the patient identity and file before adding it to the chart.",
        ));
    }
    let pid = integer(u, "patient_id")?;
    let p = record(c, "patients", pid)?;
    if identity(&p) != u["identity"]
        || !matches!(p["status"].as_str(), Some("active" | "prospective"))
    {
        return Err(conflict(
            "Patient details have changed. Decline this submission and request a current copy.",
        ));
    }
    let bytes = content(c, u)?;
    let duplicate=c.query_row("SELECT EXISTS(SELECT 1 FROM files f JOIN records r ON r.id=f.id WHERE r.kind='documents' AND json_extract(r.data,'$.patient_id')=?1 AND length(f.content)=?2 AND f.content=?3)",params![pid,bytes.len() as i64,&bytes],|r|r.get::<_,bool>(0))?;
    if duplicate {
        return Err(conflict(
            "A matching file already exists on this chart. Review the existing document before declining the duplicate.",
        ));
    }
    let mime = text(u, "media_type")?;
    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "application/pdf" => "pdf",
        _ => return Err(mismatch()),
    };
    let name = safe(v, "name", 100)?;
    if name.contains(['/', '\\']) || name.starts_with('.') || name.contains('\u{202e}') {
        return Err(bad("Enter a short chart title without a path."));
    }
    let title = format!("{name}.{ext}");
    series::store_bytes(
        c,
        json!({"name":title,"category":safe(v,"category",70)?,"media_type":mime,"tooth":optional(v,"tooth")?,"note":optional(v,"note")?,"patient_id":pid}),
        &bytes,
    )
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "upload_id",
            "digest",
            "decision",
            "document",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let u = pending(&tx, &v)?;
    let decision = text(&v, "decision")?;
    let (doc, reason) = match decision {
        "filed" if v["reason"].is_null() => (file(&tx, &u, &v["document"])?, ""),
        "declined" if v["document"].is_null() => (Value::Null, safe(&v, "reason", 500)?),
        _ => {
            return Err(bad(
                "Choose either a chart document or a reason for declining this upload.",
            ));
        }
    };
    let r = create(
        &tx,
        REVIEW,
        json!({"patient_id":u["patient_id"],"upload_id":u["id"],"decision":decision,"document_id":doc["id"],"reason":reason,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    if tx.execute(
        "DELETE FROM staged_uploads WHERE id=?",
        [integer(&u, "id")?],
    )? != 1
    {
        return Err(mismatch());
    }
    tx.commit()?;
    Ok(Json(r))
}
