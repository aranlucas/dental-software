//! Only fields explicitly linked to this immutable intake template version
//! may be copied. The staff request never supplies the answers or signer.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, on_patient, transition};
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/answers.js",
            asset("text/javascript", include_str!("../static/answers.js")),
        )
        .route(
            "/api/patient-forms/{id}/comparison",
            get(forms::comparison::get_comparison),
        )
        .route(
            "/intake-compare.js",
            asset(
                "text/javascript",
                include_str!("../static/intake-compare.js"),
            ),
        )
        .route(
            "/intake-compare.css",
            asset("text/css", include_str!("../static/intake-compare.css")),
        )
        .route("/api/answer-maps", post(configure))
        .route("/api/answer-maps/{id}/retire", post(retire))
        .route("/api/care/answers", post(send))
}
const CONTACT: &[&str] = &[
    "preferred_name",
    "phone",
    "mobile_phone",
    "email",
    "address",
    "address2",
    "city",
    "region",
    "postal_code",
    "language",
];
const HEALTH: &[&str] = &["allergies", "medications", "conditions", "concerns"];

fn validate_mapping(version: &Value, links: &Value) -> ApiResult<()> {
    if version["kind"] != "intake" {
        return Err(bad("Choose an intake template"));
    }
    let map = links
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or_else(|| bad("Link at least one field"))?;
    let mut used = BTreeSet::new();
    let questions = version["fields"]
        .as_array()
        .ok_or_else(|| bad("Invalid form template"))?;
    for (dest, key) in map {
        if !CONTACT.contains(&dest.as_str()) && !HEALTH.contains(&dest.as_str()) {
            return Err(bad("Choose a supported contact or health field"));
        }
        let key = key.as_str().ok_or_else(|| bad("Choose a form question"))?;
        if !used.insert(key) {
            return Err(bad("Use each template question only once"));
        }
        if !questions
            .iter()
            .any(|q| q["key"] == key && matches!(q["type"].as_str(), Some("text" | "select")))
        {
            return Err(bad(
                "Use a text or choice question on the selected template version",
            ));
        }
    }
    if HEALTH.iter().any(|k| map.contains_key(*k))
        && HEALTH[..3].iter().any(|k| !map.contains_key(*k))
    {
        return Err(bad(
            "Map all three health history fields or leave health history unlinked",
        ));
    }
    Ok(())
}
async fn configure(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    object(&v, &["version_id", "links", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let id = integer(&v, "version_id")?;
    let version = record(&tx, "form_template_versions", id)?;
    validate_mapping(&version, &v["links"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the permitted contact fields"));
    }
    if list(&tx, "intake_mappings")?
        .iter()
        .any(|r| r["version_id"] == id && r["status"] == "active")
    {
        return Err(conflict("Retire the previous links for this version first"));
    }
    let out = create(
        &tx,
        "intake_mappings",
        json!({"template_id":version["template_id"],"version_id":id,"links":v["links"],"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
async fn retire(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut map = record(&tx, "intake_mappings", id)?;
    check_revision(&map, &v)?;
    if map["status"] != "active" {
        return Err(conflict("These fields are already retired"));
    }
    transition(
        &tx,
        "intake_mappings",
        &mut map,
        json!({"status":"retired","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(map))
}

fn selected(form: &Value, map: &Value, keys: &[&str]) -> ApiResult<Value> {
    let mut values = json!({});
    for &k in keys {
        if let Some(key) = map["links"][k].as_str()
            && let Some(s) = form["answers"][key].as_str()
            && !s.trim().is_empty()
        {
            values[k] = json!(s.trim());
        }
    }
    if values == json!({}) {
        return Err(bad("No completed answers to send for this section"));
    }
    Ok(values)
}

async fn send(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "form_id",
            "mapping_id",
            "comparison_digest",
            "revision",
            "contact",
            "health",
            "confirm",
        ],
    )?;
    let flags = |k: &str| {
        v[k].as_bool()
            .ok_or_else(|| bad("Choose the sections to review"))
    };
    let (contact, health) = (flags("contact")?, flags("health")?);
    if (!contact && !health) || v["confirm"] != true {
        return Err(bad("Check the source and confirm at least one section"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let patient = record(&tx, "patients", pid)?;
    let fid = integer(&v, "form_id")?;
    let form = on_patient(&tx, pid, "patient_forms", fid)?;
    forms::verify(&form)?;
    check_revision(&form, &v)?;
    if let Some(digest) = v.get("comparison_digest") {
        if digest != &forms::comparison::compare(&tx, &form)?["digest"] {
            return Err(conflict(
                "The prior intake or signed history changed. Review these answers again.",
            ));
        }
    } else if patient_records(&tx, "patient_forms", pid)?
        .iter()
        .any(|f| f["correction"]["source_id"] == fid)
    {
        return Err(conflict(
            "A correction has been started. Use the latest signed correction.",
        ));
    }
    let mapping = record(&tx, "intake_mappings", integer(&v, "mapping_id")?)?;
    if mapping["status"] != "active"
        || mapping["version_id"] != form["template_snapshot"]["id"]
        || mapping["template_id"] != form["template_id"]
    {
        return Err(conflict("Check the field links for this signed version"));
    }
    validate_mapping(&form["template_snapshot"], &mapping["links"])?;
    let signed = &form["signature"];
    let signer = json!({"name":signed["signer_name"],"role":if signed["signer_role"]=="guardian"{"representative"}else{"patient"},"relationship":signed["guardian_relationship"]});
    let source = json!({"form_id":fid,"mapping_id":mapping["id"],"signed_at":form["finalized_at"]});
    let mut scope = intake::release(
        &tx,
        &patient,
        &json!({"contact_review":contact,"collect_health":health}),
        &auth::current_actor()
            .ok_or_else(|| bad("Sign in to review forms"))?
            .role,
    )?;
    for (include, kind, action, fields) in [
        (contact, "contact_intakes", "contact_review", CONTACT),
        (health, "health_intakes", "health_intake", HEALTH),
    ] {
        if !include {
            continue;
        }
        if list(&tx, kind)?
            .iter()
            .any(|r| r["source"]["form_id"] == fid)
        {
            return Err(conflict("This section has already been sent for review"));
        }
        let values = selected(&form, &mapping, fields)?;
        intake::collect(
            &tx,
            &patient,
            &mut scope,
            &json!({"action":action,"values":values}),
            &signer,
            &source,
        )?;
    }
    audit(&tx, "route_for_review", "patient_forms", fid)?;
    tx.commit()?;
    Ok(Json(source))
}
pub(super) fn check_source(c: &Connection, entry: &Value) -> ApiResult<()> {
    let Some(id) = entry["source"]["form_id"].as_i64() else {
        return Ok(());
    };
    let signed = on_patient(c, integer(entry, "patient_id")?, "patient_forms", id)?;
    forms::verify(&signed)?;
    if patient_records(c, "patient_forms", integer(entry, "patient_id")?)?
        .iter()
        .any(|f| f["correction"]["source_id"] == id)
    {
        return Err(conflict(
            "The signed form has a correction. Decline this request and review its replacement.",
        ));
    }
    Ok(())
}
