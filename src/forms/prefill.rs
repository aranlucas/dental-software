//! Reuse a reviewed subset of answers from the latest signed intake only.
//! Never import acknowledgements, hidden questions or a prior signature.
use super::*;
use workflow::{object, on_patient};

pub(crate) fn proposed(c: &Connection, draft: &Value) -> ApiResult<Option<Value>> {
    let tpl = &draft["template_snapshot"];
    if tpl["kind"] != "intake"
        || draft["status"] != "draft"
        || draft["answers"] != json!({})
        || !draft["correction"].is_null()
        || !draft["prefill"].is_null()
        || !draft["consent"].is_null()
    {
        return Ok(None);
    }
    let p = record(c, "patients", integer(draft, "patient_id")?)?;
    let template = record(c, "form_templates", integer(draft, "template_id")?)?;
    if template["active"] != true
        || template["current_version_id"] != tpl["id"]
        || p["status"] != "active"
        || draft["patient_snapshot"] != json!({"id":p["id"],"name":p["name"],"dob":p["dob"]})
    {
        return Ok(None);
    }
    let series = history::Series::read(c, draft)?;
    let Some(source) = series.latest()? else {
        return Ok(None);
    };
    if source["template_snapshot"] != draft["template_snapshot"]
        || source["patient_snapshot"] != draft["patient_snapshot"]
    {
        return Ok(None);
    }
    let mut wording = json!({});
    let mut items = vec![];
    let mut values = json!({});
    for f in conditions::public_fields(tpl)? {
        if f["type"] == "checkbox" && f["required"] == true {
            continue;
        }
        let key = text(&f, "key")?;
        let value = &source["answers"][key];
        if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
            continue;
        }
        // A conditional child cannot be chosen if its parent could not be copied.
        if !conditions::visible(tpl, &values)?.contains(key) {
            continue;
        }
        values[key] = value.clone();
        if let Some(shown) = translations::wording(source, &f) {
            wording[key] = shown;
        }
        items.push(json!({"key":key,"label":f["label"],"type":f["type"],"parent":f["show_if"]["field"],"answer":value}));
    }
    if items.is_empty() {
        return Ok(None);
    }
    let mut doc = json!({"patient_id":p["id"],"form_id":draft["id"],"revision":draft["revision"],
        "title":tpl["title"],"version":tpl["version"],"source_id":source["id"],"signed_at":source["finalized_at"],"items":items});
    if let Some(t) = source.get("translation") {
        doc["source_translation"] = translations::summary(t);
        doc["source_wording"] = wording;
    }
    doc["digest"] = json!(sha256_hex(
        &json!([doc, source["sha256"], draft["patient_snapshot"]]).to_string()
    ));
    Ok(Some(doc))
}
fn available(c: &Connection, v: &Value) -> ApiResult<(Value, Option<Value>)> {
    let id = integer(v, "form_id")?;
    let f = on_patient(c, integer(v, "patient_id")?, "patient_forms", id)?;
    if f["status"] != "draft" || integer(&f, "revision")? != integer(v, "revision")? {
        return Err(conflict("This draft changed. Reopen the form."));
    }
    let doc = proposed(c, &f)?;
    Ok((f, doc))
}

pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/intake-prefill.css",
            asset("text/css", include_str!("../../static/intake-prefill.css")),
        )
        .route(
            "/intake-prefill.js",
            asset(
                "text/javascript",
                include_str!("../../static/intake-prefill.js"),
            ),
        )
        .route("/api/patient-forms/prefill-options", post(options))
        .route("/api/patient-forms/prefill", post(copy))
        .route("/api/patient-forms/reset-prefill", post(reset))
}

async fn options(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["form_id", "patient_id", "revision"])?;
    let c = lock(&db)?;
    let (f, doc) = available(&c, &v)?;
    audit(
        &c,
        "review_intake_prefill",
        "patient_forms",
        integer(&f, "id")?,
    )?;
    Ok(Json(json!({"proposal":doc})))
}

/// Resolve IDs into values server side. Hidden follow-up answers are never
/// imported without the reviewed controlling answer.
pub(crate) fn selected(draft: &Value, doc: &Value, v: &Value) -> ApiResult<Value> {
    if text(v, "digest")? != doc["digest"]
        || doc["form_id"] != draft["id"]
        || doc["patient_id"] != draft["patient_id"]
    {
        return Err(conflict(
            "The prior intake or current draft changed. Review the answers again.",
        ));
    }
    let keys = v["fields"]
        .as_array()
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or_else(|| bad("Select at least one previous answer."))?;
    let choices = doc["items"]
        .as_array()
        .ok_or_else(|| bad("Invalid answer selection."))?;
    let mut output = json!({});
    for k in keys {
        let key = k.as_str().ok_or_else(|| bad("Invalid question."))?;
        let item = choices
            .iter()
            .find(|item| item["key"] == key)
            .ok_or_else(|| bad("Choose only the offered questions."))?;
        if output.get(key).is_some() {
            return Err(bad("Select each answer once."));
        }
        output[key] = item["answer"].clone();
    }
    answers(&draft["template_snapshot"], &output, false)?;
    Ok(output)
}

async fn copy(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "form_id",
            "patient_id",
            "revision",
            "digest",
            "fields",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Review the previous answers before copying."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (mut draft, doc) = available(&tx, &v)?;
    let doc =
        doc.ok_or_else(|| conflict("No matching prior intake. Review the chart and start blank."))?;
    draft["answers"] = selected(&draft, &doc, &v)?;
    draft["revision"] = json!(next(&draft, "revision")?);
    draft["prefill"] = json!({"source_id":doc["source_id"],"source_signed_at":doc["signed_at"],"fields":v["fields"],
        "applied_at":Utc::now().to_rfc3339(),"applied_by":auth::actor_snapshot(),"via":"staff"});
    let id = integer(&draft, "id")?;
    save(&tx, "patient_forms", id, &draft)?;
    audit(&tx, "prefill_intake", "patient_forms", id)?;
    tx.commit()?;
    Ok(Json(draft))
}
pub(super) fn check_source(c: &Connection, draft: &Value) -> ApiResult<()> {
    let Some(prefill) = draft.get("prefill") else {
        return Ok(());
    };
    let mut clean = draft.clone();
    clean
        .as_object_mut()
        .ok_or_else(|| bad("Malformed draft."))?
        .remove("prefill");
    clean["answers"] = json!({});
    let Some(doc) = proposed(c, &clean)? else {
        return Err(stale());
    };
    if doc["source_id"] != prefill["source_id"] || doc["signed_at"] != prefill["source_signed_at"] {
        return Err(stale());
    }
    Ok(())
}
fn stale() -> ApiError {
    conflict(
        "The previous intake, template or patient changed. Clear the copied answers and review the chart before signing.",
    )
}
async fn reset(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["form_id", "patient_id", "revision", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm clearing all the answers on the draft."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (mut f, _) = available(&tx, &v)?;
    let id = integer(&f, "id")?;
    if f["prefill"]["via"] != "staff"
        || f["template_snapshot"]["kind"] != "intake"
        || !f["correction"].is_null()
    {
        return Err(conflict("Choose a draft with copied intake answers."));
    }
    f.as_object_mut()
        .ok_or_else(|| bad("Malformed draft."))?
        .remove("prefill");
    f["answers"] = json!({});
    f["revision"] = json!(next(&f, "revision")?);
    save(&tx, "patient_forms", id, &f)?;
    audit(&tx, "reset_intake_prefill", "patient_forms", id)?;
    tx.commit()?;
    Ok(Json(f))
}
