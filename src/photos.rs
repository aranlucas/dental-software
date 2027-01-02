//! Identification pictures belong to the active staff chart. They are not
//! clinical documents or pass attachments. Only the current fixed-size crop
//! is kept here, with an independent, append-only history of changes.
use super::*;
use std::collections::BTreeMap;
use workflow::{object, on_patient, signed_attempt};

mod pixels;
pub(crate) const CHANGE: &str = "patient_photo_changes";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/photos.js",
            asset("text/javascript", include_str!("../static/photos.js")),
        )
        .route(
            "/photos.css",
            asset("text/css", include_str!("../static/photos.css")),
        )
        .route("/api/photos/access", post(access))
        .route("/api/photos/change", post(change))
        .route("/api/photos/{pid}/history", get(history))
        .route("/api/photos/{pid}/{version}/{size}", get(picture))
}

pub(super) fn migrate(c: &Connection) -> ApiResult<()> {
    c.execute_batch(
        "CREATE TABLE patient_photos(
     patient_id INTEGER PRIMARY KEY REFERENCES records(id),
     change_id INTEGER NOT NULL UNIQUE REFERENCES records(id),
     pixels BLOB CHECK (pixels IS NULL OR (typeof(pixels)='blob' AND length(pixels)=196608))
 );",
    )?;
    Ok(())
}

pub(super) fn directory(c: &Connection) -> ApiResult<Value> {
    let mut q =
        c.prepare_cached("SELECT patient_id,change_id,pixels IS NOT NULL FROM patient_photos")?;
    let mut map = serde_json::Map::new();
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        map.insert(
            id.to_string(),
            json!({"version":r.get::<_,i64>(1)?,"visible":r.get::<_,bool>(2)?}),
        );
    }
    Ok(Value::Object(map))
}

fn current(c: &Connection, pid: i64) -> ApiResult<Option<(i64, bool)>> {
    Ok(c.query_row(
        "SELECT change_id,pixels IS NOT NULL FROM patient_photos WHERE patient_id=?",
        [pid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?)
}

fn safe_image(c: &Connection, pid: i64, version: i64) -> ApiResult<Vec<u8>> {
    let rev = on_patient(c, pid, CHANGE, version)?;
    let data=c.query_row("SELECT pixels FROM patient_photos WHERE patient_id=?1 AND change_id=?2 AND length(pixels)=?3",params![pid,version,pixels::BYTES as i64],|r|r.get::<_,Vec<u8>>(0)).optional()?;
    let pixels = data.ok_or_else(|| conflict("The patient photo changed. Reopen the chart."))?;
    if rev["action"] == "remove" || rev["pixel_sha256"] != sha256_bytes(&pixels) {
        return Err(conflict(
            "The saved picture does not match its photo record.",
        ));
    }
    Ok(pixels)
}

pub(super) fn verify(c: &Connection) -> ApiResult<i64> {
    let mut last = BTreeMap::new();
    for rev in list(c, CHANGE)? {
        let pid = integer(&rev, "patient_id")?;
        let version = integer(&rev, "id")?;
        choice(&rev, "action", &["add", "replace", "remove"])?;
        let old = last.insert(pid, (version, rev["action"] != "remove"));
        if rev["previous_id"] != json!(old.map(|x| x.0))
            || old.is_some_and(|x| x.1) == (rev["action"] == "add")
        {
            return Err(bad("Check the patient photo change sequence."));
        }
    }
    let mut stmt =
        c.prepare("SELECT patient_id, change_id, pixels IS NOT NULL FROM patient_photos")?;
    let mut rows = stmt.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let pid: i64 = row.get(0)?;
        let version: i64 = row.get(1)?;
        let has: bool = row.get(2)?;
        if last.remove(&pid) != Some((version, has)) || record(c, "patients", pid).is_err() {
            return Err(bad("Check the patient photo and chart links."));
        }
        if has {
            safe_image(c, pid, version)?;
            count += 1;
        }
    }
    if !last.is_empty() {
        return Err(bad("The indexed patient photo is missing."));
    }
    Ok(count)
}

fn brief(v: &Value) -> Value {
    json!({"id":v["id"],"patient_id":v["patient_id"],"action":v["action"],"at":v["created_at"],"author":v["recorded_by"]["name"],"reason":v["reason"],"source":v["source"]})
}
async fn history(State(db): State<Db>, Path(pid): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    record(&c, "patients", pid)?;
    let events = patient_records(&c, CHANGE, pid)?
        .iter()
        .rev()
        .map(brief)
        .collect::<Vec<_>>();
    audit(&c, "photo_history", "patients", pid)?;
    Ok(Json(json!({"entries":events})))
}

async fn picture(
    State(db): State<Db>,
    Path((pid, version, size)): Path<(i64, i64, String)>,
) -> ApiResult<Response> {
    let small = match size.as_str() {
        "thumb" => true,
        "full" => false,
        _ => return Err(bad("Choose the thumbnail or picture.")),
    };
    let data = {
        let c = lock(&db)?;
        if current(&c, pid)? != Some((version, true)) {
            return Err(conflict("The patient photo changed. Reopen the chart."));
        }
        let bytes = safe_image(&c, pid, version)?;
        audit(
            &c,
            if small {
                "photo_thumbnail"
            } else {
                "open_patient_photo"
            },
            "patients",
            pid,
        )?;
        bytes
    };
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        pixels::png(&data, small)?,
    )
        .into_response())
}

fn origin_details(c: &Connection, pid: i64, v: &Value) -> ApiResult<()> {
    let source = text(v, "source")?;
    if !matches!(source, "file" | "camera" | "document") {
        return Err(bad(
            "Choose a file, camera or patient picture from the chart.",
        ));
    }
    if source != "document" {
        if !v["document_id"].is_null() || !v["document_revision"].is_null() {
            return Err(bad("A document was not selected."));
        }
        return Ok(());
    }
    if !auth::current_actor().is_some_and(|a| matches!(a.role.as_str(), "admin" | "clinician")) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Clinical document access required.".into(),
        ));
    }
    let doc = on_patient(c, pid, "documents", integer(v, "document_id")?)?;
    if !matches!(doc["media_type"].as_str(), Some("image/png" | "image/jpeg"))
        || !doc["category"].as_str().is_some_and(|s| {
            matches!(
                s.trim().to_lowercase().as_str(),
                "patient picture" | "patient photo"
            )
        })
        || doc["revision"].as_i64().unwrap_or(1) != integer(v, "document_revision")?
    {
        return Err(conflict(
            "Choose a current Patient photo or Patient picture image from this chart.",
        ));
    }
    Ok(())
}

// Identification pictures and clinical captures have different permissions.
// Include the current portrait revision so another save closes this stream.
async fn access(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "identity"])?;
    let c = lock(&db)?;
    let pid = integer(&v, "patient_id")?;
    let session = auth::access::current(&c, &h)?.0;
    auth::permissions::guard(&c, CHANGE, None, &v)?;
    duplicates::consolidation::working(&c, pid)?;
    let p = photo_patient(&c, pid, &v)?;
    check_status(&p)?;
    let binding = sha256_hex(
        &json!(["portrait", session, pid, v["identity"], current(&c, pid)?]).to_string(),
    );
    Ok(Json(json!({"binding":binding})))
}
fn photo_patient(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    let mut p = record(c, "patients", pid)?;
    defaults("patients", &mut p);
    if v["identity"] != json!({"name":p["name"],"dob":p["dob"],"status":p["status"]}) {
        return Err(conflict(
            "The patient's details changed. Recheck the selected chart before saving.",
        ));
    }
    Ok(p)
}
fn check_status(p: &Value) -> ApiResult<()> {
    if matches!(p["status"].as_str(), Some("deceased" | "archived")) {
        return Err(conflict("Check patient status before adding a picture."));
    }
    Ok(())
}
async fn change(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(
        &v,
        &[
            "action",
            "patient_id",
            "identity",
            "previous_id",
            "reason",
            "source",
            "document_id",
            "document_revision",
            "pixels",
            "permission",
            "confirm",
            "request_id",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    choice(&v, "action", &["add", "replace", "remove"])?;
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 350 {
        return Err(bad("Use a photo note of up to 350 characters."));
    }
    let action = text(&v, "action")?;
    let removing = action == "remove";
    let data = if removing {
        if [
            "pixels",
            "source",
            "document_id",
            "document_revision",
            "permission",
        ]
        .iter()
        .any(|k| !v[k].is_null())
        {
            return Err(bad("Remove only the current picture."));
        }
        None
    } else {
        if v["permission"] != true {
            return Err(bad("Confirm permission to display this picture first."));
        }
        Some(pixels::decode(&v)?)
    };
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, CHANGE, None, &v)?;
    duplicates::consolidation::working(&tx, pid)?;
    let (fp, prior) = signed_attempt(&tx, CHANGE, &v)?;
    if let Some(previous) = prior {
        return Ok((StatusCode::OK, Json(brief(&previous))));
    }
    let p = photo_patient(&tx, pid, &v)?;
    let old = current(&tx, pid)?;
    if v["previous_id"] != json!(old.map(|x| x.0)) || old.is_some_and(|x| x.1) == (action == "add")
    {
        return Err(conflict(
            "The patient photo changed. Review the latest picture first.",
        ));
    }
    if !removing {
        check_status(&p)?;
        origin_details(&tx, pid, &v)?;
    }
    let digest = data.as_deref().map(sha256_bytes);
    if let Some((id, true)) = old
        && !removing
        && record(&tx, CHANGE, id)?["pixel_sha256"] == json!(digest)
    {
        return Err(bad("This picture is already on the chart."));
    }
    let event = workflow::create(
        &tx,
        CHANGE,
        json!({"patient_id":pid,"previous_id":v["previous_id"],"action":action,
 "source":v["source"],"permission":v["permission"],"document_id":v["document_id"],"document_revision":v["document_revision"],"reason":reason,
 "pixel_sha256":digest,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.execute(
        "INSERT INTO patient_photos(patient_id,change_id,pixels) VALUES(?1,?2,?3)
 ON CONFLICT(patient_id) DO UPDATE SET change_id=excluded.change_id,pixels=excluded.pixels",
        params![pid, integer(&event, "id")?, data],
    )?;
    audit(&tx, "update_patient_photo", "patients", pid)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(brief(&event))))
}
