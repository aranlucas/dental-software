//! Versioned clinical forms and captured attestations, not verified signer identity.
use super::*;
pub(crate) mod comparison;
pub(crate) mod conditions;
mod history;
pub(crate) mod prefill;
use std::collections::{BTreeMap, HashSet};
fn bounded<'a>(v: &'a Value, key: &str, max: usize, required: bool) -> ApiResult<&'a str> {
    let value = v[key]
        .as_str()
        .ok_or_else(|| bad(&format!("{key} must be text")))?;
    if value.len() > max || (required && value.trim().is_empty()) {
        return Err(bad(&format!("Invalid {key} length")));
    }
    Ok(value)
}
fn schema_fields(v: &Value) -> ApiResult<()> {
    bounded(v, "title", 200, true)?;
    bounded(v, "body", 20000, false)?;
    choice(v, "kind", &["consent", "intake", "exam"])?;
    let fields = v["fields"]
        .as_array()
        .filter(|a| a.len() <= 50)
        .ok_or_else(|| bad("Fields must be an array of at most 50"))?;
    if v["conditions_version"] == 1 {
        conditions::check(v)?;
    }
    let mut keys = HashSet::new();
    for field in fields {
        let key = bounded(field, "key", 64, true)?;
        if !key.as_bytes()[0].is_ascii_lowercase()
            || !key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || !keys.insert(key)
        {
            return Err(bad("Field keys must be unique lowercase identifiers"));
        }
        bounded(field, "label", 200, true)?;
        if field["required"].as_bool().is_none() {
            return Err(bad("Required must be boolean"));
        }
        match field["type"].as_str() {
            Some("text" | "checkbox" | "date") => {
                if field
                    .get("options")
                    .is_some_and(|o| !o.as_array().is_some_and(Vec::is_empty))
                {
                    return Err(bad("Only select fields may have options"));
                }
            }
            Some("select") => {
                let options = field["options"]
                    .as_array()
                    .filter(|a| !a.is_empty() && a.len() <= 30)
                    .ok_or_else(|| bad("Select requires 1–30 options"))?;
                let mut seen = HashSet::new();
                for option in options {
                    let s = option
                        .as_str()
                        .filter(|s| !s.trim().is_empty() && s.len() <= 100)
                        .ok_or_else(|| bad("Invalid select option"))?;
                    if !seen.insert(s) {
                        return Err(bad("Duplicate select option"));
                    }
                }
            }
            _ => return Err(bad("Invalid field type")),
        }
    }
    Ok(())
}
fn answers(snapshot: &Value, values: &Value, finalizing: bool) -> ApiResult<()> {
    let object = values
        .as_object()
        .ok_or_else(|| bad("Answers must be an object"))?;
    if values.to_string().len() > 100000 {
        return Err(bad("Answers exceed 100,000 bytes"));
    }
    let fields = snapshot["fields"]
        .as_array()
        .ok_or_else(|| bad("Invalid template snapshot"))?;
    for key in object.keys() {
        if !fields.iter().any(|f| f["key"] == key.as_str()) {
            return Err(bad("Unknown answer field"));
        }
    }
    let visible = conditions::visible(snapshot, values)?;
    for field in fields {
        let key = text(field, "key")?;
        let value = object.get(key);
        if !visible.contains(key) {
            if value.is_some() {
                return Err(bad(
                    "Remove answers to questions hidden by an earlier response.",
                ));
            }
            continue;
        }
        let required = field["required"] == true && finalizing;
        let Some(value) = value else {
            let controls_branch = snapshot["conditions_version"] == 1
                && field["type"] == "checkbox"
                && fields.iter().any(|q| q["show_if"]["field"] == key);
            if required || (finalizing && controls_branch) {
                return Err(bad(&format!("Required answer missing: {key}")));
            }
            continue;
        };
        match field["type"].as_str() {
            Some("text") => {
                let s = value
                    .as_str()
                    .filter(|s| s.len() <= 20000)
                    .ok_or_else(|| bad("Text answers must be at most 20,000 bytes"))?;
                if required && s.trim().is_empty() {
                    return Err(bad("Required text answer is empty"));
                }
            }
            Some("checkbox") => {
                let checked = value
                    .as_bool()
                    .ok_or_else(|| bad("Checkbox answers must be boolean"))?;
                if required && !checked {
                    return Err(bad("Required acknowledgements must be checked"));
                }
            }
            Some("select") => {
                let s = value
                    .as_str()
                    .ok_or_else(|| bad("Select answer must be text"))?;
                if !field["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|o| o.as_str() == Some(s))
                {
                    return Err(bad("Select answer must match an option"));
                }
            }
            Some("date") => {
                let s = value
                    .as_str()
                    .ok_or_else(|| bad("Date answer must be text"))?;
                let d = NaiveDate::parse_from_str(s, "%Y-%m-%d")
                    .map_err(|_| bad("Invalid date answer"))?;
                if s != d.to_string() {
                    return Err(bad("Date answers must use YYYY-MM-DD"));
                }
            }
            _ => return Err(bad("Invalid template field type")),
        }
    }
    Ok(())
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value) -> ApiResult<()> {
    match k {
        "form_templates" => {
            bounded(v, "title", 200, true)?;
            if v["active"].as_bool().is_none() || integer(v, "revision")? < 1 {
                return Err(bad("Invalid template state"));
            }
        }
        "form_template_versions" => {
            reference(c, v, "template_id", "form_templates")?;
            schema_fields(v)?;
            if integer(v, "version")? < 1 {
                return Err(bad("Invalid template version"));
            }
        }
        "patient_forms" => {
            reference(c, v, "patient_id", "patients")?;
            reference(c, v, "template_id", "form_templates")?;
            schema_fields(&v["template_snapshot"])?;
            answers(&v["template_snapshot"], &v["answers"], false)?;
            if v["status"] != "cancelled" || v.get("consent").is_none() {
                choice(v, "status", &["draft", "final"])?;
            }
            if integer(v, "revision")? < 1 {
                return Err(bad("Invalid form revision"));
            }
        }
        _ => return Err(bad("Unknown form collection")),
    }
    Ok(())
}
fn next(v: &Value, key: &str) -> ApiResult<i64> {
    integer(v, key)?
        .checked_add(1)
        .ok_or_else(|| bad("Revision limit reached"))
}
fn version_payload(v: &Value, template_id: i64, version: i64, parent: Value) -> Value {
    let mut payload = json!({"template_id":template_id,"version":version,"parent_version_id":parent,"title":v["title"],"kind":v["kind"],"body":v["body"],"fields":v["fields"]});
    if conditions::has_rules(v) {
        payload["conditions_version"] = json!(1);
    }
    payload
}
pub(super) async fn create_template(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    schema_fields(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut root = insert(
        &tx,
        "form_templates",
        json!({"title":v["title"],"active":true,"revision":1,"current_version_id":null}),
    )?;
    let id = integer(&root, "id")?;
    let version = insert(
        &tx,
        "form_template_versions",
        version_payload(&v, id, 1, Value::Null),
    )?;
    root["current_version_id"] = version["id"].clone();
    save(&tx, "form_templates", id, &root)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(root)))
}
pub(super) async fn version_template(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    schema_fields(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut root = record(&tx, "form_templates", id)?;
    if integer(&v, "revision")? != integer(&root, "revision")? {
        return Err(conflict("Template changed; reload"));
    }
    let current = record(
        &tx,
        "form_template_versions",
        integer(&root, "current_version_id")?,
    )?;
    let version = insert(
        &tx,
        "form_template_versions",
        version_payload(&v, id, next(&current, "version")?, current["id"].clone()),
    )?;
    root["current_version_id"] = version["id"].clone();
    root["title"] = version["title"].clone();
    root["revision"] = json!(next(&root, "revision")?);
    save(&tx, "form_templates", id, &root)?;
    audit(&tx, "version", "form_templates", id)?;
    tx.commit()?;
    Ok(Json(root))
}
pub(super) async fn update_template(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Active must be boolean"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut root = record(&tx, "form_templates", id)?;
    if integer(&v, "revision")? != integer(&root, "revision")? {
        return Err(conflict("Template changed; reload"));
    }
    root["active"] = json!(active);
    root["revision"] = json!(next(&root, "revision")?);
    save(&tx, "form_templates", id, &root)?;
    audit(&tx, "update", "form_templates", id)?;
    tx.commit()?;
    Ok(Json(root))
}
pub(super) async fn create_form(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let patient = record(&tx, "patients", integer(&v, "patient_id")?)?;
    let form = start(&tx, &patient, integer(&v, "template_id")?)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(form)))
}
pub(super) fn start(tx: &Connection, patient: &Value, template_id: i64) -> ApiResult<Value> {
    let template = record(tx, "form_templates", template_id)?;
    if template["active"] != true {
        return Err(conflict("Template is inactive"));
    }
    let snapshot = record(
        tx,
        "form_template_versions",
        integer(&template, "current_version_id")?,
    )?;
    let mut form = json!({"patient_id":patient["id"],"template_id":template["id"],"template_snapshot":snapshot,"patient_snapshot":{"id":patient["id"],"name":patient["name"],"dob":patient["dob"]},"answers":{},"status":"draft","revision":1});
    translations::preferred(tx, patient, &mut form)?;
    insert(tx, "patient_forms", form)
}
/// A correction is a new unsigned record; the signed source remains byte-for-byte intact.
pub(super) async fn correct_form(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    let reason = bounded(&v, "reason", 2000, true)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let source = record(&tx, "patient_forms", id)?;
    verify(&source)?;
    consents::check(&tx, &source)?;
    if integer(&v, "revision")? != integer(&source, "revision")? {
        return Err(conflict("Source form revision is stale"));
    }
    if list(&tx, "patient_forms")?
        .iter()
        .any(|f| f["correction"]["source_id"].as_i64() == Some(id))
    {
        return Err(conflict("A correction already exists; open it to continue"));
    }
    let correction = json!({"source_id":id,"source_sha256":source["sha256"],"reason":reason,"created_at":Utc::now().to_rfc3339(),"actor":auth::actor_snapshot()});
    let mut replacement = json!({"patient_id":source["patient_id"],"template_id":source["template_id"],"template_snapshot":source["template_snapshot"],"patient_snapshot":source["patient_snapshot"],"answers":source["answers"],"status":"draft","revision":1,"correction":correction});
    if let Some(scope) = source.get("consent") {
        replacement["consent"] = scope.clone();
    }
    if let Some(copy) = source.get("translation") {
        replacement["translation"] = copy.clone();
    }
    let form = insert(&tx, "patient_forms", replacement)?;
    audit(&tx, "correct", "patient_forms", integer(&form, "id")?)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(form)))
}
fn draft(c: &Connection, id: i64, v: &Value) -> ApiResult<Value> {
    let form = record(c, "patient_forms", id)?;
    if form["status"] != "draft" || integer(v, "revision")? != integer(&form, "revision")? {
        return Err(conflict("Form is finalized or revision is stale"));
    }
    Ok(form)
}
pub(super) async fn update_form(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut form = draft(&tx, id, &v)?;
    consents::check(&tx, &form)?;
    translations::check(&tx, &form)?;
    answers(&form["template_snapshot"], &v["answers"], false)?;
    form["answers"] = v["answers"].clone();
    form["revision"] = json!(next(&form, "revision")?);
    save(&tx, "patient_forms", id, &form)?;
    audit(&tx, "update", "patient_forms", id)?;
    tx.commit()?;
    Ok(Json(form))
}
pub(crate) fn signature(v: &Value) -> ApiResult<Value> {
    let name = bounded(v, "signer_name", 200, true)?;
    choice(v, "signer_role", &["patient", "guardian"])?;
    let relationship = if v["signer_role"] == "guardian" {
        bounded(v, "guardian_relationship", 200, true)?
    } else {
        ""
    };
    if v["acknowledged"] != true {
        return Err(bad("Explicit acknowledgement is required"));
    }
    let method = match v.get("signature_method") {
        None => "drawn",
        Some(value) => value
            .as_str()
            .ok_or_else(|| bad("Signature method must be text"))?,
    };
    if !["drawn", "typed"].contains(&method) {
        return Err(bad("Invalid signature method"));
    }
    let strokes = v["strokes"]
        .as_array()
        .ok_or_else(|| bad("Strokes must be an array"))?;
    let mut captured_strokes = Vec::new();
    if method == "typed" {
        if !strokes.is_empty() {
            return Err(bad("Typed attestation cannot contain drawn strokes"));
        }
    } else {
        if strokes.is_empty() || strokes.len() > 100 {
            return Err(bad("Drawn attestation requires 1–100 strokes"));
        }
        let mut total = 0;
        let mut movement = false;
        for stroke in strokes {
            let points = stroke
                .as_array()
                .filter(|p| (2..=1000).contains(&p.len()))
                .ok_or_else(|| bad("Each stroke requires 2–1000 points"))?;
            total += points.len();
            if total > 10000 {
                return Err(bad("Too many signature points"));
            }
            let mut previous = None;
            let mut captured_points = Vec::new();
            for point in points {
                let mut xy = [0.; 2];
                for (i, key) in ["x", "y"].iter().enumerate() {
                    xy[i] = point[*key]
                        .as_f64()
                        .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
                        .ok_or_else(|| {
                            bad("Signature coordinates must be finite and normalized")
                        })?;
                }
                if previous.is_some_and(|p| p != xy) {
                    movement = true;
                }
                captured_points.push(json!({"x":xy[0],"y":xy[1]}));
                previous = Some(xy);
            }
            captured_strokes.push(captured_points);
        }
        if !movement {
            return Err(bad("Drawn attestation requires visible movement"));
        }
    }
    Ok(
        json!({"method":method,"signer_name":name,"signer_role":v["signer_role"],"guardian_relationship":relationship,"acknowledged":true,"strokes":captured_strokes}),
    )
}
fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(fields) => {
            let ordered: BTreeMap<_, _> =
                fields.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
            Value::Object(ordered.into_iter().collect())
        }
        Value::Array(values) => Value::Array(values.iter().map(sorted).collect()),
        _ => v.clone(),
    }
}
pub(super) fn canonical_payload(form: &Value) -> ApiResult<String> {
    if form["status"] != "final" {
        return Err(conflict("Only finalized forms have a canonical payload"));
    }
    let mut payload = json!({"form_id":form["id"],"patient_id":form["patient_id"],"template_id":form["template_id"],"patient_snapshot":form["patient_snapshot"],"template_snapshot":form["template_snapshot"],"answers":form["answers"],"signature":form["signature"],"finalized_at":form["finalized_at"],"captured_actor":form["captured_actor"]});
    // Preserve checksums of all existing forms while binding new correction provenance.
    if let Some(correction) = form.get("correction") {
        payload["correction"] = correction.clone();
    }
    if let Some(scope) = form.get("consent") {
        payload["consent"] = scope.clone();
    }
    if let Some(source) = form.get("prefill") {
        payload["prefill"] = source.clone();
    }
    if let Some(copy) = form.get("translation") {
        payload["translation"] = copy.clone();
    }
    Ok(sorted(&payload).to_string())
}
pub(super) fn verify(form: &Value) -> ApiResult<String> {
    let payload = canonical_payload(form)?;
    if form["sha256"].as_str() != Some(&sha256_hex(&payload)) {
        return Err(conflict("Finalized form checksum mismatch"));
    }
    Ok(payload)
}
pub(super) async fn finalize_form(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    let captured = signature(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let form = draft(&tx, id, &v)?;
    let form = finalize(&tx, id, form, captured)?;
    tx.commit()?;
    Ok(Json(form))
}

/// Only a specifically released, unmodified blank consent or intake form can
/// be completed using a patient pass. Validate answers and sign atomically.
pub(super) fn portal_sign(c: &Connection, id: i64, form: Value, v: &Value) -> ApiResult<()> {
    let mut form = form;
    let captured = signature(v)?;
    form["answers"] = v["answers"].clone();
    finalize(c, id, form, captured)?;
    Ok(())
}

fn finalize(tx: &Connection, id: i64, mut form: Value, captured: Value) -> ApiResult<Value> {
    consents::check(tx, &form)?;
    translations::check(tx, &form)?;
    prefill::check_source(tx, &form)?;
    if let Some(correction) = form.get("correction") {
        let source = record(tx, "patient_forms", integer(correction, "source_id")?)?;
        verify(&source)?;
        if source["sha256"] != correction["source_sha256"]
            || source.get("consent") != form.get("consent")
            || source.get("translation") != form.get("translation")
            || source["patient_id"] != form["patient_id"]
        {
            return Err(conflict("Correction source integrity mismatch"));
        }
    }
    answers(&form["template_snapshot"], &form["answers"], true)?;
    form["signature"] = captured;
    form["status"] = json!("final");
    form["revision"] = json!(next(&form, "revision")?);
    form["finalized_at"] = json!(Utc::now().to_rfc3339());
    form["captured_actor"] = json!(auth::actor_snapshot());
    form["sha256"] = json!(sha256_hex(&canonical_payload(&form)?));
    save(tx, "patient_forms", id, &form)?;
    audit(tx, "finalize", "patient_forms", id)?;
    Ok(form)
}
pub(super) async fn export(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Response> {
    let c = lock(&db)?;
    let form = record(&c, "patient_forms", id)?;
    let payload = verify(&form)?;
    audit(&c, "export_form", "patient_forms", id)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=enamel-form-{id}.json"),
            ),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        Json(json!({"canonical_payload":payload,"sha256":form["sha256"],"valid":true,"form":form})),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn template() -> Value {
        json!({"title":"Consent","kind":"consent","body":"Original statement","fields":[{"key":"name","label":"Name","type":"text","required":true},{"key":"agree","label":"I agree","type":"checkbox","required":true},{"key":"choice","label":"Choice","type":"select","required":false,"options":["A","B"]},{"key":"date","label":"Date","type":"date","required":false}]})
    }
    fn attestation(revision: i64) -> Value {
        json!({"revision":revision,"signature_method":"typed","signer_name":"Declared Person","signer_role":"patient","acknowledged":true,"strokes":[]})
    }
    async fn setup() -> (Db, Value, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let patient = ok(insert(
            &c,
            "patients",
            json!({"name":"Original patient","medical_alerts":"private"}),
        ));
        let db = Arc::new(Mutex::new(c));
        let (_, Json(template)) =
            ok(create_template(State(db.clone()), HeaderMap::new(), Json(template())).await);
        (db, patient, template)
    }
    #[tokio::test]
    async fn versions_do_not_change_existing_forms_and_inactive_template_preserves_drafts() {
        let (db, patient, root) = setup().await;
        let (_, Json(form)) = ok(create_form(
            State(db.clone()),
            HeaderMap::new(),
            Json(json!({"patient_id":patient["id"],"template_id":root["id"]})),
        )
        .await);
        let id = form["id"].as_i64().unwrap();
        let mut new = template();
        new["revision"] = json!(1);
        new["body"] = json!("Changed statement");
        let Json(updated) = ok(version_template(
            State(db.clone()),
            Path(root["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(new),
        )
        .await);
        assert_eq!(updated["revision"], 2);
        let _ = ok(update_template(
            State(db.clone()),
            Path(root["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(json!({"revision":2,"active":false})),
        )
        .await);
        assert!(
            create_form(
                State(db.clone()),
                HeaderMap::new(),
                Json(json!({"patient_id":patient["id"],"template_id":root["id"]}))
            )
            .await
            .is_err()
        );
        let _ = ok(update_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"answers":{"name":"Patient","agree":true}})),
        )
        .await);
        let Json(finalized) = ok(finalize_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(attestation(2)),
        )
        .await);
        assert_eq!(finalized["template_snapshot"]["body"], "Original statement");
        assert_eq!(finalized["patient_snapshot"]["name"], "Original patient");
        assert!(
            finalized["patient_snapshot"]
                .get("medical_alerts")
                .is_none()
        );
        assert!(verify(&finalized).is_ok());
    }
    #[tokio::test]
    async fn typed_validation_required_fields_and_final_immutability() {
        let (db, p, t) = setup().await;
        let (_, Json(form)) = ok(create_form(
            State(db.clone()),
            HeaderMap::new(),
            Json(json!({"patient_id":p["id"],"template_id":t["id"]})),
        )
        .await);
        let id = form["id"].as_i64().unwrap();
        assert!(
            finalize_form(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(attestation(1))
            )
            .await
            .is_err()
        );
        for values in [
            json!({"unknown":"value"}),
            json!({"agree":"yes"}),
            json!({"choice":"C"}),
            json!({"date":"2026-02-30"}),
        ] {
            assert!(
                update_form(
                    State(db.clone()),
                    Path(id),
                    HeaderMap::new(),
                    Json(json!({"revision":1,"answers":values}))
                )
                .await
                .is_err()
            );
        }
        let _ = ok(update_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"answers":{"name":"Patient","agree":false}})),
        )
        .await);
        assert!(
            finalize_form(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(attestation(2))
            )
            .await
            .is_err()
        );
        assert!(
            update_form(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"answers":{}}))
            )
            .await
            .is_err()
        );
        let _ = ok(update_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":2,"answers":{"name":"Patient","agree":true}})),
        )
        .await);
        let Json(finalized) = ok(finalize_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(attestation(3)),
        )
        .await);
        assert_eq!(finalized["revision"], 4);
        assert!(
            finalize_form(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(attestation(4))
            )
            .await
            .is_err()
        );
        assert!(
            update_form(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":4,"answers":{}}))
            )
            .await
            .is_err()
        );
        let response = ok(export(State(db), Path(id)).await);
        let value: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(value["valid"], true);
        assert_eq!(value["sha256"], finalized["sha256"]);
    }
    #[test]
    fn signature_methods_guardian_and_drawn_motion_are_validated() {
        assert!(signature(&attestation(1)).is_ok());
        for (key, value) in [
            ("signature_method", json!(1)),
            ("signature_method", json!("unknown")),
            ("acknowledged", json!(false)),
            ("signer_role", json!("guardian")),
        ] {
            let mut v = attestation(1);
            v[key] = value;
            assert!(signature(&v).is_err());
        }
        let mut v = attestation(1);
        v["signature_method"] = json!("drawn");
        for strokes in [
            json!([]),
            json!([[{"x":0.,"y":0.},{"x":0.,"y":0.}]]),
            json!([[{"x":0.,"y":0.},{"x":2.,"y":1.}]]),
        ] {
            v["strokes"] = strokes;
            assert!(signature(&v).is_err());
        }
        v["strokes"] = json!([[{"x":0.,"y":0.},{"x":1.,"y":1.}]]);
        assert!(signature(&v).is_ok());
    }
    #[tokio::test]
    async fn checksum_binds_form_identity_answers_signature_and_snapshots() {
        let (db, p, t) = setup().await;
        let (_, Json(form)) = ok(create_form(
            State(db.clone()),
            HeaderMap::new(),
            Json(json!({"patient_id":p["id"],"template_id":t["id"]})),
        )
        .await);
        let id = form["id"].as_i64().unwrap();
        let _ = ok(update_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"answers":{"name":"Patient","agree":true}})),
        )
        .await);
        let Json(form) = ok(finalize_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(attestation(2)),
        )
        .await);
        for (key, value) in [
            ("id", json!(999)),
            ("patient_id", json!(999)),
            ("answers", json!({"name":"Changed"})),
            ("signature", json!({})),
            ("template_snapshot", json!({})),
            ("captured_actor", json!({"id":999})),
        ] {
            let mut tampered = form.clone();
            tampered[key] = value;
            assert!(verify(&tampered).is_err());
        }
        let mut tampered = form;
        tampered["answers"]["name"] = json!("Changed");
        {
            let c = ok(lock(&db));
            ok(save(&c, "patient_forms", id, &tampered));
        }
        assert!(export(State(db), Path(id)).await.is_err());
    }
    #[tokio::test]
    async fn corrections_preserve_signed_source_require_new_attestation_and_prevent_forks() {
        let (db, patient, root) = setup().await;
        let (_, Json(form)) = ok(create_form(
            State(db.clone()),
            HeaderMap::new(),
            Json(json!({"patient_id":patient["id"],"template_id":root["id"]})),
        )
        .await);
        let id = integer(&form, "id").unwrap_or(0);
        assert!(
            correct_form(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"reason":"Fix"}))
            )
            .await
            .is_err()
        );
        let _ = ok(update_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"answers":{"name":"Old answer","agree":true}})),
        )
        .await);
        let Json(original) = ok(finalize_form(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(attestation(2)),
        )
        .await);
        let original_payload = ok(verify(&original));
        for request in [
            json!({"revision":3,"reason":"   "}),
            json!({"revision":2,"reason":"Fix"}),
        ] {
            assert!(
                correct_form(State(db.clone()), Path(id), HeaderMap::new(), Json(request))
                    .await
                    .is_err()
            );
        }
        let (_,Json(correction)) = ok(correct_form(State(db.clone()),Path(id),HeaderMap::new(),Json(json!({"revision":3,"reason":"Correct name answer","actor":{"name":"Forged"},"signature":{"signer_name":"Forged"}}))).await);
        let cid = integer(&correction, "id").unwrap_or(0);
        assert_eq!(correction["status"], "draft");
        assert!(correction["signature"].is_null());
        assert!(correction["sha256"].is_null());
        assert!(correction["correction"]["actor"].is_null());
        assert_eq!(
            correction["correction"]["source_sha256"],
            original["sha256"]
        );
        assert_eq!(
            correction["template_snapshot"],
            original["template_snapshot"]
        );
        assert!(
            correct_form(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":3,"reason":"Second branch"}))
            )
            .await
            .is_err()
        );
        let _ = ok(update_form(
            State(db.clone()),
            Path(cid),
            HeaderMap::new(),
            Json(
                json!({"revision":1,"answers":{"name":"Corrected","agree":true},"correction":null}),
            ),
        )
        .await);
        let Json(finalized) = ok(finalize_form(
            State(db.clone()),
            Path(cid),
            HeaderMap::new(),
            Json(attestation(2)),
        )
        .await);
        assert_eq!(finalized["correction"]["reason"], "Correct name answer");
        assert!(verify(&finalized).is_ok());
        let mut tampered = finalized.clone();
        tampered["correction"]["reason"] = json!("Tampered");
        assert!(verify(&tampered).is_err());
        let stored = {
            let c = ok(lock(&db));
            ok(record(&c, "patient_forms", id))
        };
        assert_eq!(stored, original);
        assert_eq!(ok(verify(&stored)), original_payload);
        let (_, Json(next)) = ok(correct_form(
            State(db.clone()),
            Path(cid),
            HeaderMap::new(),
            Json(json!({"revision":3,"reason":"Further correction"})),
        )
        .await);
        assert_eq!(next["correction"]["source_id"], cid);
    }
}
