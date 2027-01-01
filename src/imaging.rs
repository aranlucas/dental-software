//! Metadata revisions and nondestructive image edit instructions.
use super::*;
pub(super) fn defaults(k: &str, v: &mut Value) {
    if k == "documents" {
        let fields = json!({"category":"Uncategorized","note":"","tooth":"","revision":1});
        if let Some(object) = v.as_object_mut() {
            for (key, value) in fields.as_object().unwrap() {
                object.entry(key.clone()).or_insert(value.clone());
            }
        }
    }
}
fn bounded(v: &Value, key: &str, max: usize, empty: bool) -> ApiResult<()> {
    let s = v[key]
        .as_str()
        .ok_or_else(|| bad(&format!("{key} must be text")))?;
    if s.len() > max || (!empty && s.trim().is_empty()) {
        return Err(bad(&format!("Invalid {key} length")));
    }
    Ok(())
}
pub(super) fn validate_metadata(v: &Value) -> ApiResult<()> {
    bounded(v, "name", 256, false)?;
    bounded(v, "category", 80, false)?;
    bounded(v, "note", 20000, true)?;
    let tooth = v["tooth"]
        .as_str()
        .ok_or_else(|| bad("Tooth must be text"))?;
    if !tooth.is_empty() && !teeth::universal(tooth) {
        return Err(bad(
            "Tooth must be empty or canonical Universal 1–32, 51–82, A–T, AS–TS",
        ));
    }
    if integer(v, "revision")? < 1 {
        return Err(bad("Revision must be positive"));
    }
    Ok(())
}
fn number(v: &Value, key: &str, min: f64, max: f64) -> ApiResult<f64> {
    v[key]
        .as_f64()
        .filter(|n| n.is_finite() && (*n >= min && *n <= max))
        .ok_or_else(|| {
            bad(&format!(
                "{key} must be a finite number between {min} and {max}"
            ))
        })
}
fn settings(v: &Value) -> ApiResult<()> {
    if ![0, 90, 180, 270].contains(&integer(v, "rotation")?) {
        return Err(bad("Rotation must be 0, 90, 180, or 270"));
    }
    for key in ["flip_x", "flip_y"] {
        if v[key].as_bool().is_none() {
            return Err(bad("Flips must be boolean"));
        }
    }
    number(v, "brightness", 0.1, 3.)?;
    number(v, "contrast", 0.1, 3.)?;
    let crop = &v["crop"];
    let x = number(crop, "x", 0., 1.)?;
    let y = number(crop, "y", 0., 1.)?;
    let width = number(crop, "width", 0., 1.)?;
    let height = number(crop, "height", 0., 1.)?;
    if width <= 0. || height <= 0. || x + width > 1. || y + height > 1. {
        return Err(bad("Crop must have positive area within image bounds"));
    }
    let annotations = v["annotations"]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("Annotations must be an array of at most 100"))?;
    for annotation in annotations {
        if !matches!(annotation["kind"].as_str(), Some("line" | "text")) {
            return Err(bad("Annotation kind must be line or text"));
        }
        if !matches!(
            annotation["color"].as_str(),
            Some("yellow" | "red" | "blue" | "white")
        ) {
            return Err(bad("Invalid annotation color"));
        }
        for key in ["x1", "y1", "x2", "y2"] {
            number(annotation, key, 0., 1.)?;
        }
        if annotation["kind"] == "text" {
            bounded(annotation, "text", 500, false)?;
        } else if annotation.get("text").is_some() {
            bounded(annotation, "text", 500, true)?;
        }
    }
    Ok(())
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value) -> ApiResult<()> {
    if k == "documents" {
        return validate_metadata(v);
    }
    reference(c, v, "patient_id", "patients")?;
    let doc = record(c, "documents", integer(v, "document_id")?)?;
    if doc["patient_id"] != v["patient_id"] {
        return Err(bad("Document belongs to another patient"));
    }
    match k {
        "document_revisions" => {
            let mut metadata = v["metadata"].clone();
            metadata["revision"] = v["revision"].clone();
            validate_metadata(&metadata)?;
        }
        "image_edits" => {
            if !matches!(doc["media_type"].as_str(), Some("image/png" | "image/jpeg")) {
                return Err(bad("Only PNG and JPEG images support edits"));
            }
            if integer(v, "version")? < 1 {
                return Err(bad("Version must be positive"));
            }
            settings(&v["settings"])?;
        }
        _ => return Err(bad("Unknown imaging collection")),
    }
    Ok(())
}
fn metadata(doc: &Value) -> Value {
    json!({"name":doc["name"],"category":doc["category"],"note":doc["note"],"tooth":doc["tooth"]})
}
pub(super) async fn update_metadata(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut patch);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut doc = record(&tx, "documents", id)?;
    defaults("documents", &mut doc);
    if integer(&patch, "revision")? != integer(&doc, "revision")? {
        return Err(conflict("Document changed; reload before saving"));
    }
    if doc["media_type"] == "application/dicom"
        && patch
            .get("name")
            .is_some_and(|n| !n.as_str().is_some_and(|s| s.ends_with(".dcm")))
    {
        return Err(bad("Keep the .dcm extension on DICOM originals."));
    }
    let before = metadata(&doc);
    for key in ["name", "category", "note", "tooth"] {
        if let Some(value) = patch.get(key) {
            doc[key] = value.clone();
        }
    }
    doc["revision"] = json!(
        integer(&doc, "revision")?
            .checked_add(1)
            .ok_or_else(|| conflict("Document revision exhausted"))?
    );
    validate_metadata(&doc)?;
    let actor = auth::current_actor();
    insert(
        &tx,
        "document_revisions",
        json!({"patient_id":doc["patient_id"],"document_id":id,"revision":doc["revision"],"metadata":metadata(&doc),"previous_metadata":before,"actor_id":actor.as_ref().map(|a|a.id),"actor_name":actor.as_ref().map(|a|a.name.clone())}),
    )?;
    save(&tx, "documents", id, &doc)?;
    audit(&tx, "update_metadata", "documents", id)?;
    tx.commit()?;
    Ok(Json(doc))
}
pub(super) async fn save_edit(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    let expected = integer(&v, "expected_version")?;
    if expected < 0 {
        return Err(bad("Expected version must be nonnegative"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let doc = record(&tx, "documents", id)?;
    let latest = list(&tx, "image_edits")?
        .into_iter()
        .filter(|edit| edit["document_id"] == id)
        .max_by_key(|edit| edit["version"].as_i64().unwrap_or(0));
    let current = latest
        .as_ref()
        .map(|edit| integer(edit, "version"))
        .transpose()?
        .unwrap_or(0);
    if current != expected {
        return Err(conflict("Image edits changed; reload before saving"));
    }
    let next_version = current
        .checked_add(1)
        .ok_or_else(|| conflict("Image version exhausted"))?;
    let actor = auth::current_actor();
    let edit = insert(
        &tx,
        "image_edits",
        json!({"patient_id":doc["patient_id"],"document_id":id,"version":next_version,"parent_id":latest.as_ref().map(|edit|edit["id"].clone()),"settings":v["settings"],"actor_id":actor.as_ref().map(|a|a.id),"actor_name":actor.as_ref().map(|a|a.name.clone())}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(edit)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn basic() -> Value {
        json!({"rotation":0,"flip_x":false,"flip_y":false,"brightness":1.,"contrast":1.,"crop":{"x":0.,"y":0.,"width":1.,"height":1.},"annotations":[]})
    }
    async fn setup(mime: &str, bytes: &[u8]) -> (Db, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Test"})));
        let db = Arc::new(Mutex::new(c));
        let(_,Json(doc))=ok(create(State(db.clone()),Path("documents".into()),HeaderMap::new(),Json(json!({"patient_id":p["id"],"name":"Example","media_type":mime,"content_base64":STANDARD.encode(bytes)}))).await);
        (db, doc)
    }
    #[tokio::test]
    async fn metadata_and_edits_preserve_original_bytes_and_patient() {
        let (db, doc) = setup("image/png", b"\x89PNG\r\n\x1a\noriginal").await;
        let id = doc["id"].as_i64().unwrap();
        let Json(updated)=ok(update_metadata(State(db.clone()),Path(id),HeaderMap::new(),Json(json!({"revision":1,"name":"New","category":"X-ray","patient_id":999,"media_type":"application/pdf"}))).await);
        assert_eq!(updated["patient_id"], doc["patient_id"]);
        assert_eq!(updated["media_type"], "image/png");
        assert_eq!(updated["revision"], 2);
        assert!(
            update_metadata(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"name":"Stale"}))
            )
            .await
            .is_err()
        );
        let (_, Json(first)) = ok(save_edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"expected_version":0,"patient_id":999,"settings":basic()})),
        )
        .await);
        assert_eq!(first["patient_id"], doc["patient_id"]);
        assert_eq!(first["version"], 1);
        assert!(first["parent_id"].is_null());
        assert!(
            save_edit(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"expected_version":0,"settings":basic()}))
            )
            .await
            .is_err()
        );
        let (_, Json(second)) = ok(save_edit(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"expected_version":1,"settings":basic()})),
        )
        .await);
        assert_eq!(second["parent_id"], first["id"]);
        let c = ok(lock(&db));
        let bytes: Vec<u8> = c
            .query_row("SELECT content FROM files WHERE id=?", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\noriginal");
        assert_eq!(ok(list(&c, "document_revisions")).len(), 1);
    }
    #[tokio::test]
    async fn pdf_edits_and_invalid_settings_rejected() {
        let (db, doc) = setup("application/pdf", b"%PDF-example").await;
        assert!(
            save_edit(
                State(db),
                Path(doc["id"].as_i64().unwrap()),
                HeaderMap::new(),
                Json(json!({"expected_version":0,"settings":basic()}))
            )
            .await
            .is_err()
        );
        for (key, value) in [
            ("rotation", json!(45)),
            ("brightness", json!(0)),
            ("flip_x", json!(1)),
            ("crop", json!({"x":0.9,"y":0.,"width":0.2,"height":1.})),
            (
                "annotations",
                json!([{"kind":"text","color":"red","x1":0.,"y1":0.,"x2":1.,"y2":1.}]),
            ),
        ] {
            let mut v = basic();
            v[key] = value;
            assert!(settings(&v).is_err());
        }
    }
}
