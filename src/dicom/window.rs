//! Interactive display windows. A saved view is rerendered from the source on
//! the server and committed with its parameters. Never accept a client bitmap.
use super::*;
use pixels::{Image, Window};
use workflow::on_patient;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/dicom-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/dicom-model.js"),
            ),
        )
        .route(
            "/dicom-window.js",
            asset(
                "text/javascript",
                include_str!("../../static/dicom-window.js"),
            ),
        )
        .route("/api/dicom/{patient}/{instance}/samples", get(samples))
        .route("/api/dicom/view", post(save_view))
}

fn source(c: &Connection, pid: i64, id: i64) -> ApiResult<(Value, Vec<u8>)> {
    let r = on_patient(c, pid, INSTANCE, id)?;
    let doc_id = integer(&r, "original_id")?;
    let doc = on_patient(c, pid, "documents", doc_id)?;
    if doc["media_type"] != "application/dicom" || doc["dicom_uid"] != r["image"]["instance_uid"] {
        return Err(conflict("DICOM source and study disagree."));
    }
    let bytes:Vec<u8>=c.query_row("SELECT content FROM files WHERE id=? AND media_type='application/dicom' AND length(content) BETWEEN 1 AND ?",params![doc_id,MAX as i64],|row|row.get(0)).optional()?.ok_or_else(||conflict("DICOM source is unavailable."))?;
    if r["image"]["file_sha256"] != sha256_bytes(&bytes) {
        return Err(conflict("DICOM source integrity check failed."));
    }
    Ok((r, bytes))
}
fn image<'a>(r: &Value, bytes: &'a [u8]) -> ApiResult<Image<'a>> {
    let file = reader::File::read(bytes)?;
    let img = Image::read(&file)?;
    let expected = &r["image"];
    if expected["columns"] != img.cols
        || expected["rows"] != img.rows
        || expected["bits_stored"] != img.stored
        || expected["bits_allocated"] != img.allocated
        || expected["instance_uid"] != file.uid(0x00080018)?
        || expected["photometric"] != file.string(0x00280004, b"CS")?
    {
        return Err(conflict("Study display settings do not match the source."));
    }
    Ok(img)
}
async fn samples(State(db): State<Db>, Path((pid, id)): Path<(i64, i64)>) -> ApiResult<Response> {
    let (r, bytes) = {
        let c = lock(&db)?;
        let result = source(&c, pid, id)?;
        audit(&c, "open_dicom_samples", INSTANCE, id)?;
        result
    };
    let slot = SLOTS
        .acquire()
        .await
        .map_err(|_| conflict("DICOM reader is unavailable."))?;
    let out = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        image(&r, &bytes).map(|img| img.packed())
    })
    .await
    .map_err(|_| bad("Unable to read image samples."))??;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, "sandbox"),
        ],
        out,
    )
        .into_response())
}
fn number(v: &Value, key: &str, min: f64) -> ApiResult<f64> {
    v[key]
        .as_f64()
        .filter(|n| n.is_finite() && (*n >= min && *n <= 1_000_000.))
        .ok_or_else(|| bad("Check window center and width. Width must be at least one."))
}

async fn save_view(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "instance_id",
            "file_sha256",
            "label",
            "center",
            "width",
            "invert",
            "request_id",
            "confirm",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "instance_id")?;
    let label = text(&v, "label")?;
    if label.len() > 140 || label.contains(['\\', '/']) || label.chars().any(char::is_control) {
        return Err(bad("Use a short view name without path separators."));
    }
    let window = Window {
        center: number(&v, "center", -1_000_000.)?,
        width: number(&v, "width", 1.)?,
    };
    let invert = v["invert"]
        .as_bool()
        .ok_or_else(|| bad("Select the grayscale polarity."))?;
    let (r, bytes) = {
        let c = lock(&db)?;
        if let Some(prior) = signed_attempt(&c, VIEW, &v)?.1 {
            return Ok(Json(prior));
        }
        let (r, bytes) = source(&c, pid, id)?;
        if r["image"]["file_sha256"] != v["file_sha256"] {
            return Err(conflict("Reopen the exact source image before saving."));
        }
        (r, bytes)
    };
    let slot = SLOTS
        .acquire()
        .await
        .map_err(|_| conflict("DICOM reader is unavailable."))?;
    let (r, display) = tokio::task::spawn_blocking(move || -> ApiResult<_> {
        let _slot = slot;
        let mut img = image(&r, &bytes)?;
        img.negative ^= invert;
        Ok((r, img.png(window, 8192)?))
    })
    .await
    .map_err(|_| bad("Unable to render this view."))??;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, VIEW, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let now = on_patient(&tx, pid, INSTANCE, id)?;
    if r != now {
        return Err(conflict("The study changed while rendering the image."));
    }
    let digest = sha256_bytes(&display);
    if r["display_sha256"] == digest
        || list(&tx, VIEW)?
            .iter()
            .any(|item| item["instance_id"] == id && item["display_sha256"] == digest)
    {
        return Err(conflict(
            "This display already exists. Adjust the window before saving another copy.",
        ));
    }
    let first = on_patient(&tx, pid, "documents", integer(&r, "display_id")?)?;
    let doc = series::store_bytes(
        &tx,
        json!({
           "patient_id":pid,"service_date":r["service_date"],"name":format!("{label} · window.png"),
           "category":"DICOM window","media_type":"image/png","dicom_uid":r["image"]["instance_uid"],
           "dicom_original_id":r["original_id"],"tooth":first["tooth"],
        }),
        &display,
    )?;
    let saved = create(
        &tx,
        VIEW,
        json!({
           "patient_id":pid,"service_date":r["service_date"],"instance_id":id,"original_id":r["original_id"],
           "display_id":doc["id"],"display_sha256":digest,"label":label,"center":window.center,"width":window.width,
           "invert":invert,"request_id":v["request_id"],"fingerprint":fingerprint
        }),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
