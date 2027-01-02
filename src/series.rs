//! Local file import and image series. The files are originals. Mounts,
//! membership and signed reports record immutable metadata snapshots.
use super::*;
pub(crate) mod capture;
use std::collections::BTreeSet;
use workflow::{create, object, on_patient, optional, past_day};
pub(super) const RECORDS: &[&str] = &[
    "image_mounts",
    "image_imports",
    "image_series",
    capture::RECORD,
];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(capture::routes())
        .route(
            "/series.js",
            asset("text/javascript", include_str!("../static/series.js")),
        )
        .route(
            "/series.css",
            asset("text/css", include_str!("../static/series.css")),
        )
        .route(
            "/study-selection.js",
            asset(
                "text/javascript",
                include_str!("../static/study-selection.js"),
            ),
        )
        .route(
            "/image-sheet.js",
            asset("text/javascript", include_str!("../static/image-sheet.js")),
        )
        .route("/api/care/images/sheet", post(check_sheet))
        .route("/api/care/images/import", post(import))
        .route("/api/care/images/mounts", post(mount))
        .route("/api/care/images/series", post(series))
}
const MAX: usize = 5 * 1024 * 1024;

pub(super) fn store_document(
    c: &Connection,
    mut doc: Value,
    allow_duplicate: bool,
) -> ApiResult<Value> {
    if doc
        .as_object()
        .is_some_and(|m| m.keys().any(|k| k.starts_with("dicom_")))
    {
        return Err(bad("Use the DICOM import workflow."));
    }
    if doc.get("service_date").is_some() {
        past_day(&doc, "service_date")?;
    }
    let encoded = doc["content_base64"]
        .as_str()
        .ok_or_else(|| bad("File content required"))?;
    let bytes = STANDARD
        .decode(encoded.trim())
        .map_err(|_| bad("Invalid base64 file"))?;
    if bytes.is_empty() || bytes.len() > MAX {
        return Err(bad("File must be 1 byte to 5 MB"));
    }
    let valid = match doc["media_type"].as_str() {
        Some("image/png") => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        Some("image/jpeg") => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        Some("application/pdf") => bytes.starts_with(b"%PDF-"),
        _ => false,
    };
    if !valid {
        return Err(bad(
            "Supported files: PNG, JPEG, PDF; content must match type",
        ));
    }
    if !allow_duplicate {
        let pid = integer(&doc, "patient_id")?;
        let duplicate=c.query_row(
            "SELECT f.id FROM files f JOIN records r ON r.id=f.id WHERE r.kind='documents' AND json_extract(r.data,'$.patient_id')=?1 AND length(f.content)=?2 AND f.content=?3 LIMIT 1",
            params![pid,bytes.len() as i64,&bytes],|row|row.get::<_,i64>(0)).optional()?;
        if duplicate.is_some() {
            return Err(conflict(
                "A file duplicates another original for this patient. Remove duplicates or confirm a separate copy.",
            ));
        }
    }
    doc.as_object_mut()
        .ok_or_else(|| bad("Expected object"))?
        .remove("content_base64");
    store_bytes(c, doc, &bytes)
}
/// Private to verified upload paths. Binary content is never copied into the state record.
pub(super) fn store_bytes(c: &Connection, mut doc: Value, bytes: &[u8]) -> ApiResult<Value> {
    doc["byte_count"] = json!(bytes.len());
    doc["revision"] = json!(1);
    doc["recorded_by"] = json!(auth::actor_snapshot());
    let mut item = insert(c, "documents", doc)?;
    let id = integer(&item, "id")?;
    c.execute(
        "INSERT INTO files(id,media_type,content) VALUES(?,?,?)",
        params![id, text(&item, "media_type")?, bytes],
    )?;
    item["url"] = json!(format!("/api/documents/{id}/file"));
    save(c, "documents", id, &item)?;
    Ok(item)
}

async fn import(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "request_id",
            "service_date",
            "allow_duplicates",
            "files",
        ],
    )?;
    let files = v["files"]
        .as_array()
        .filter(|f| (1..=24).contains(&f.len()))
        .ok_or_else(|| bad("Choose 1–24 files"))?;
    let pid = integer(&v, "patient_id")?;
    let allow = v["allow_duplicates"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to allow duplicates"))?;
    let day = past_day(&v, "service_date")?;
    // Keep the idempotency evidence out of document metadata and never include
    // file content in the practice state, audit events or a JSON response.
    let fingerprint = sha256_hex(&v.to_string());
    let request = json!({"request_id":v["request_id"],"digest":fingerprint,"patient_id":pid});
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    reference(&tx, &v, "patient_id", "patients")?;
    if let Some(found) = cashier::previous(&tx, "image_imports", &request)? {
        return Ok((StatusCode::OK, Json(found)));
    }
    let mut ids = vec![];
    let mut total = 0;
    for file in files {
        object(
            file,
            &[
                "name",
                "category",
                "media_type",
                "tooth",
                "note",
                "content_base64",
            ],
        )?;
        let mut doc = file.clone();
        doc["patient_id"] = json!(pid);
        doc["service_date"] = json!(day);
        let saved = store_document(&tx, doc, allow)?;
        total += integer(&saved, "byte_count")?;
        if total > MAX as i64 {
            return Err(bad("Keep the combined file size within 5 MB"));
        }
        ids.push(integer(&saved, "id")?);
    }
    let batch = create(
        &tx,
        "image_imports",
        json!({"patient_id":pid,"service_date":day,"allow_duplicates":allow,"document_ids":ids,"byte_count":total,"request":request}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(batch)))
}
fn short<'a>(v: &'a Value, key: &str) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.len() > 160 || s.chars().any(char::is_control) {
        return Err(bad("Use a short one-line label"));
    }
    Ok(s)
}
fn shape(v: &Value, key: &str) -> ApiResult<(i64, Vec<String>)> {
    let columns = integer(v, "columns")?;
    let items = v[key]
        .as_array()
        .filter(|items| (1..=24).contains(&items.len()))
        .ok_or_else(|| bad("Use 1–24 image slots"))?;
    if !(1..=8).contains(&columns) || columns as usize > items.len() {
        return Err(bad("Use 1–8 columns, up to the number of slots"));
    }
    let mut labels = vec![];
    let mut seen = BTreeSet::new();
    for item in items {
        let label = short(item, "label")?;
        if !seen.insert(label.to_lowercase()) {
            return Err(bad("Give each slot a unique label"));
        }
        labels.push(label.to_owned());
    }
    Ok((columns, labels))
}
fn current(c: &Connection, kind: &str, id: i64) -> ApiResult<Value> {
    let before = record(c, kind, id)?;
    if list(c, kind)?.iter().any(|v| v["previous_id"] == id) {
        return Err(conflict(
            "A new version is already available. Reopen the current version.",
        ));
    }
    Ok(before)
}
async fn mount(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "title",
            "columns",
            "slots",
            "previous_id",
            "active",
            "reason",
        ],
    )?;
    let (columns, labels) = shape(&v, "slots")?;
    let title = short(&v, "title")?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Set an active state"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (version, reason) = if v["previous_id"].is_null() {
        if !active {
            return Err(bad("New mounts must be active"));
        }
        (1, "")
    } else {
        let prior = current(&tx, "image_mounts", integer(&v, "previous_id")?)?;
        if prior["active"] != true {
            return Err(conflict("This mount is retired"));
        }
        (integer(&prior, "version")? + 1, text(&v, "reason")?)
    };
    let layouts = list(&tx, "image_mounts")?;
    let replaced = layouts
        .iter()
        .filter_map(|r| r["previous_id"].as_i64())
        .collect::<BTreeSet<_>>();
    if active
        && layouts.iter().any(|t| {
            t["active"] == true
                && t["id"] != v["previous_id"]
                && !replaced.contains(&t["id"].as_i64().unwrap_or_default())
                && t["title"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(title))
        })
    {
        return Err(conflict("Choose another name for this mount"));
    }
    let item = create(
        &tx,
        "image_mounts",
        json!({"title":title,"columns":columns,"labels":labels,"active":active,"version":version,"previous_id":v["previous_id"],"reason":reason}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
fn snapshot(c: &Connection, pid: i64, slot: &Value) -> ApiResult<Value> {
    object(
        slot,
        &[
            "label",
            "document_id",
            "document_revision",
            "rotation",
            "flip_x",
        ],
    )?;
    let label = short(slot, "label")?;
    if slot["document_id"].is_null() {
        if !slot["document_revision"].is_null()
            || slot.get("rotation").is_some_and(|x| x != 0)
            || slot.get("flip_x").is_some_and(|x| x != false)
        {
            return Err(bad(
                "Empty slots cannot reference a document revision or orientation",
            ));
        }
        return Ok(json!({"label":label,"document_id":null,"rotation":0,"flip_x":false}));
    }
    let id = integer(slot, "document_id")?;
    let mut doc = on_patient(c, pid, "documents", id)?;
    imaging::defaults("documents", &mut doc);
    if !matches!(doc["media_type"].as_str(), Some("image/png" | "image/jpeg")) {
        return Err(bad("Use only PNG or JPEG images in a series"));
    }
    if doc["revision"] != slot["document_revision"] {
        return Err(conflict(
            "Document metadata changed. Review the current images.",
        ));
    }
    let rotation = integer(slot, "rotation")?;
    if ![0, 90, 180, 270].contains(&rotation) || !slot["flip_x"].is_boolean() {
        return Err(bad("Invalid image orientation"));
    }
    Ok(
        json!({"label":label,"document_id":id,"document_revision":doc["revision"],"name":doc["name"],"category":doc["category"],"tooth":doc["tooth"],"rotation":rotation,"flip_x":slot["flip_x"]}),
    )
}

async fn series(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let result = create_series(&tx, v)?;
    tx.commit()?;
    Ok(result)
}
fn create_series(tx: &Connection, v: Value) -> Created {
    object(
        &v,
        &[
            "request_id",
            "patient_id",
            "appointment_id",
            "previous_id",
            "title",
            "provider",
            "service_date",
            "columns",
            "slots",
            "mount_id",
            "body",
            "reason",
            "status",
            "attest",
            "partial_reason",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let day = past_day(&v, "service_date")?;
    let (columns, labels) = shape(&v, "slots")?;
    let provider = short(&v, "provider")?;
    let title = short(&v, "title")?;
    let status = text(&v, "status")?;
    let report = optional(&v, "body")?;
    if let Some(row) = cashier::previous(tx, "image_series", &v)? {
        return Ok((StatusCode::OK, Json(row)));
    }
    reference(tx, &v, "patient_id", "patients")?;
    if let Some(a) = workflow::linked(tx, &v, "appointment_id", "appointments")?
        && (!active(&a) || timestamp(&a, "start")?.date() != day)
    {
        return Err(bad("Link a visit for this patient and service date"));
    }
    let previous = if v["previous_id"].is_null() {
        None
    } else {
        let before = current(tx, "image_series", integer(&v, "previous_id")?)?;
        if before["patient_id"] != pid || before["status"] == "void" {
            return Err(bad("Choose a current series for this patient"));
        }
        if before["status"] == "final" {
            if status != "final" || before["service_date"] != v["service_date"] {
                return Err(bad(
                    "Correct a report with a new signed version for the same date",
                ));
            }
            text(&v, "reason")?;
        }
        Some(before)
    };
    if !v["mount_id"].is_null() {
        let id = integer(&v, "mount_id")?;
        let same = previous.as_ref().is_some_and(|e| e["mount_id"] == id);
        let layout = if same {
            record(tx, "image_mounts", id)?
        } else {
            current(tx, "image_mounts", id)?
        };
        if layout["active"] != true
            || layout["columns"] != columns
            || layout["labels"] != json!(labels)
        {
            return Err(conflict(
                "Choose an active mount and keep its labels and columns",
            ));
        }
    }
    let mut ids = BTreeSet::new();
    let mut slots = vec![];
    for raw in v["slots"].as_array().unwrap() {
        let slot = snapshot(tx, pid, raw)?;
        if let Some(id) = slot["document_id"].as_i64()
            && !ids.insert(id)
        {
            return Err(bad("Use an image only once per series"));
        }
        slots.push(slot);
    }
    let partial = optional(&v, "partial_reason")?;
    let reason = optional(&v, "reason")?;
    match status {
        "draft" => (),
        "final" => {
            if ids.is_empty() || report.is_empty() || v["attest"] != true {
                return Err(bad(
                    "A signed report requires an image, written findings and attestation",
                ));
            }
            if ids.len() < slots.len() && partial.is_empty() {
                return Err(bad("Explain any unfilled image slots"));
            }
        }
        "void" if previous.is_some() && !reason.is_empty() => (),
        _ => {
            return Err(bad(
                "Choose draft, signed report or a reason to close a draft",
            ));
        }
    }
    let version = previous
        .as_ref()
        .map(|e| integer(e, "version"))
        .transpose()?
        .unwrap_or(0)
        + 1;
    let saved = create(
        tx,
        "image_series",
        json!({"patient_id":pid,"appointment_id":v["appointment_id"],"mount_id":v["mount_id"],"previous_id":v["previous_id"],
        "version":version,"title":title,"provider":provider,"service_date":day,"columns":columns,"slots":slots,"document_ids":ids,
        "status":status,"body":report,"reason":reason,"partial_reason":partial,"request":v}),
    )?;
    Ok((StatusCode::CREATED, Json(saved)))
}
/// Confirm the current source selection immediately before a local composite
/// export. No rendered bytes, chart text or measurement labels enter the log.
async fn check_sheet(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "series_id",
            "files",
            "markups",
            "labels",
            "confirm",
        ],
    )?;
    if v["confirm"] != true || !v["markups"].is_boolean() || !v["labels"].is_boolean() {
        return Err(bad(
            "Review the selected images and captions before exporting.",
        ));
    }
    let pid = integer(&v, "patient_id")?;
    let sid = integer(&v, "series_id")?;
    let files = v["files"]
        .as_array()
        .filter(|files| (1..=24).contains(&files.len()))
        .ok_or_else(|| bad("Select 1–24 positions."))?;
    let c = lock(&db)?;
    let series = current(&c, "image_series", sid)?;
    if series["patient_id"] != pid || series["status"] == "void" {
        return Err(bad("Choose a current series for this patient."));
    }
    let overlays = if v["markups"] == true {
        list(&c, "image_overlays")?
    } else {
        vec![]
    };
    let mut seen = BTreeSet::new();
    for file in files {
        object(file, &["slot", "document_id", "overlay_id"])?;
        let i = integer(file, "slot")?;
        let id = integer(file, "document_id")?;
        if !(0..24).contains(&i)
            || !seen.insert(i)
            || series["slots"][i as usize]["document_id"] != id
        {
            return Err(bad("Select a distinct assigned image in each position."));
        }
        let doc = on_patient(&c, pid, "documents", id)?;
        if !matches!(doc["media_type"].as_str(),Some("image/png"|"image/jpeg"))||!c.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE id=? AND media_type=? AND length(content)>0)",params![id,doc["media_type"].as_str()],|r|r.get::<_,bool>(0))?{
        return Err(conflict("One or more source images are unavailable."))
    }
        let latest = overlays
            .iter()
            .rev()
            .find(|o| o["document_id"] == id && o["patient_id"] == pid);
        if latest.map(|o| &o["id"]).unwrap_or(&Value::Null) != &file["overlay_id"] {
            return Err(conflict(
                "Saved annotations changed. Reopen the series and review again.",
            ));
        }
    }
    audit(&c, "prepare_series_export", "image_series", sid)?;
    Ok(Json(
        json!({"series_id":sid,"version":series["version"],"count":files.len()}),
    ))
}
