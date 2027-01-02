//! Procedure-specific consent is separate from a financial decision. A
//! signed form binds the exact teeth, providers and treatment descriptions
//! that were shown. No route in this module changes treatment or money.
use super::*;
pub(crate) mod coverage;
pub(crate) mod rules;
pub(crate) mod signatures;
use std::collections::BTreeSet;
use workflow::{check_revision, linked, object, on_patient};

const ACTION: &str = "consent_actions";
pub(super) const RECORDS: &[&str] = &[ACTION, rules::RULE];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/consents.js",
            asset("text/javascript", include_str!("../static/consents.js")),
        )
        .route(
            "/consents.css",
            asset("text/css", include_str!("../static/consents.css")),
        )
        .route(
            "/consent-document.js",
            asset(
                "text/javascript",
                include_str!("../static/consent-document.js"),
            ),
        )
        .route(
            "/consent-review.js",
            asset(
                "text/javascript",
                include_str!("../static/consent-review.js"),
            ),
        )
        .route("/api/consents/requirements", post(rules::publish))
        .route("/api/consents/requests", post(rules::requests))
        .route(
            "/consent-rules.js",
            asset(
                "text/javascript",
                include_str!("../static/consent-rules.js"),
            ),
        )
        .route("/api/consents/document", post(signatures::document))
        .route("/api/consents/sign", post(signatures::sign))
        .route("/api/consents/preview", post(preview))
        .route("/api/consents/prepare", post(prepare))
        .route("/api/consents/cancel", post(cancel))
}

fn scope(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "patient_id",
            "template_id",
            "case_id",
            "appointment_id",
            "procedure_ids",
            "sign_by",
            "witness_required",
            "requirement",
        ],
    )?;
    let pid = integer(v, "patient_id")?;
    rules::recheck(c, v)?;
    let sign_by = canonical_day(text(v, "sign_by")?)?;
    let today = Local::now().date_naive();
    if !(0..=366).contains(&(sign_by - today).num_days()) {
        return Err(conflict(
            "Choose a signing deadline between today and 366 days from now.",
        ));
    }
    let witness = v["witness_required"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to request a second staff signature."))?;
    let ids = v["procedure_ids"]
        .as_array()
        .filter(|ids| !ids.is_empty() && ids.len() <= 40)
        .ok_or_else(|| bad("Choose 1–40 planned or accepted procedures."))?;
    let mut seen = BTreeSet::new();
    let mut services = Vec::with_capacity(ids.len());
    for id in ids {
        let id = id
            .as_i64()
            .filter(|k| *k > 0 && seen.insert(*k))
            .ok_or_else(|| bad("Choose each procedure once."))?;
        let p = on_patient(c, pid, "procedures", id)?;
        if !matches!(p["status"].as_str(), Some("planned" | "accepted")) {
            return Err(conflict(
                "Only planned or accepted procedures can be included. Review the chart.",
            ));
        }
        services.push(json!({"id":id,"code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"provider":p["provider"]}));
    }
    let case = if let Some(case) = linked(c, v, "case_id", "treatment_cases")? {
        if case["status"] != "accepted" {
            return Err(conflict("Select an accepted case."));
        }
        let choice = case["selected_option"]
            .as_u64()
            .ok_or_else(|| bad("The case has no selected option."))? as usize;
        let option = &case["options"][choice];
        let lines = option["lines"]
            .as_array()
            .ok_or_else(|| bad("The selected option has no lines."))?;
        for procedure in &services {
            let id = integer(procedure, "id")?;
            let line = lines
                .iter()
                .find(|l| l["procedure_id"] == id)
                .ok_or_else(|| bad("Use only procedures from the accepted option."))?;
            if ["code", "description", "tooth", "surfaces", "provider"]
                .iter()
                .any(|k| line[*k] != procedure[*k])
            {
                return Err(conflict(
                    "A procedure differs from the accepted option. Review the chart.",
                ));
            }
        }
        json!({"id":case["id"],"name":case["name"],"option":option["name"]})
    } else {
        Value::Null
    };
    let visit = if let Some(a) = linked(c, v, "appointment_id", "appointments")? {
        if !active(&a) || a["status"] == "completed" || timestamp(&a, "start")?.date() < today {
            return Err(conflict("Select an active visit from today onward."));
        }
        if !a["procedure_ids"]
            .as_array()
            .is_some_and(|assigned| ids.iter().all(|x| assigned.contains(x)))
        {
            return Err(bad("Choose procedures attached to the selected visit."));
        }
        json!({"id":a["id"],"start":a["start"],"provider":a["provider"]})
    } else {
        Value::Null
    };
    Ok(
        json!({"services":services,"case":case,"visit":visit,"sign_by":sign_by,"witness_required":witness}),
    )
}

fn build(c: &Connection, v: &Value) -> ApiResult<Value> {
    let p = record(c, "patients", integer(v, "patient_id")?)?;
    if p["status"] != "active" {
        return Err(conflict("Select an active patient."));
    }
    let template = record(c, "form_templates", integer(v, "template_id")?)?;
    let version = record(
        c,
        "form_template_versions",
        integer(&template, "current_version_id")?,
    )?;
    if template["active"] != true
        || version["kind"] != "consent"
        || version["template_id"] != template["id"]
    {
        return Err(conflict("Choose an active consent template."));
    }
    let mut form = json!({"patient_snapshot":{"name":p["name"],"dob":p["dob"],"id":p["id"]},"template_snapshot":version,"consent":scope(c,v)?});
    translations::preferred(c, &p, &mut form)?;
    Ok(form)
}

pub(crate) fn check(c: &Connection, form: &Value) -> ApiResult<()> {
    let Some(consent) = form.get("consent") else {
        return Ok(());
    };
    if signatures::withdrawn(c, form)? {
        return Err(conflict(
            "This consent has been withdrawn. Prepare a new consent if requested.",
        ));
    }
    let ids = consent["services"]
        .as_array()
        .ok_or_else(|| bad("Invalid consent items."))?
        .iter()
        .map(|f| f["id"].clone())
        .collect::<Vec<_>>();
    let input = json!({"patient_id":form["patient_id"],"template_id":form["template_id"],"case_id":consent["case"]["id"],"appointment_id":consent["visit"]["id"],"procedure_ids":ids,"sign_by":consent["sign_by"],"witness_required":consent["witness_required"]});
    let current = build(c, &input)?;
    if ["patient_snapshot", "template_snapshot", "consent"]
        .iter()
        .any(|k| current[*k] != form[*k])
    {
        return Err(conflict(
            "The patient, visit, care or consent template changed. Prepare a new form before signing.",
        ));
    }
    Ok(())
}
/// Return only the parts intended for the patient. Internal row IDs, event
/// actors, plan notes and all charges stay in the practice workspace.
pub(crate) fn patient_copy(form: &Value) -> Value {
    let Some(ctx) = form.get("consent") else {
        return Value::Null;
    };
    let mut copy = ctx.clone();
    for k in ["visit", "case"] {
        if let Some(obj) = copy[k].as_object_mut() {
            obj.remove("id");
        }
    }
    if let Some(services) = copy["services"].as_array_mut() {
        for p in services {
            if let Some(obj) = p.as_object_mut() {
                obj.remove("id");
            }
        }
    }
    copy
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let snapshot = build(&c, &v)?;
    Ok(Json(
        json!({"digest":sha256_hex(&snapshot.to_string()),"snapshot":snapshot}),
    ))
}

async fn prepare(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["selection", "digest", "confirm", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replayed) = workflow::signed_attempt(&tx, ACTION, &v)?;
    if let Some(event) = replayed {
        return Ok(Json(record(
            &tx,
            "patient_forms",
            integer(&event, "form_id")?,
        )?));
    }
    let mut form = build(&tx, &v["selection"])?;
    if sha256_hex(&form.to_string()) != text(&v, "digest")? {
        return Err(conflict(
            "The consent preview changed. Review the patient and treatment again.",
        ));
    }
    let pid = integer(&v["selection"], "patient_id")?;
    form["patient_id"] = json!(pid);
    form["template_id"] = v["selection"]["template_id"].clone();
    form["revision"] = json!(1);
    form["status"] = json!("draft");
    form["answers"] = json!({});
    let form = insert(&tx, "patient_forms", form)?;
    workflow::create(
        &tx,
        ACTION,
        json!({"request_id":v["request_id"],"fingerprint":fingerprint,
       "patient_id":pid,"form_id":form["id"],"status":"requested","preview_digest":v["digest"],"requirement_id":v["selection"]["requirement"]["id"]}),
    )?;
    tx.commit()?;
    Ok(Json(form))
}
async fn cancel(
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
            "revision",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replayed) = workflow::signed_attempt(&tx, ACTION, &v)?;
    if let Some(event) = replayed {
        return Ok(Json(event));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "form_id")?;
    let mut form = on_patient(&tx, pid, "patient_forms", id)?;
    check_revision(&form, &v)?;
    if form["status"] != "draft" || form.get("consent").is_none() {
        return Err(conflict("Only unsigned procedure consents may be closed."));
    }
    let reason = text(&v, "reason")?;
    if reason.len() > 1000 {
        return Err(bad("Keep the reason within 1,000 bytes."));
    }
    form["revision"] = json!(integer(&form, "revision")? + 1);
    form["status"] = json!("cancelled");
    save(&tx, "patient_forms", id, &form)?;
    audit(&tx, "close_consent_draft", "patient_forms", id)?;
    let event = workflow::create(
        &tx,
        ACTION,
        json!({"request_id":v["request_id"],"fingerprint":fingerprint,
     "patient_id":pid,"form_id":id,"status":"cancelled","reason":reason}),
    )?;
    tx.commit()?;
    Ok(Json(event))
}
