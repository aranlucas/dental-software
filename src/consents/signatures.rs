//! Staff attestations always point to the checksum of the actual signed
//! consent. A correction starts new reviews. A withdrawal covers the chain.
use super::*;
use workflow::{create, optional, signed_attempt};

pub(crate) fn root(c: &Connection, f: &Value) -> ApiResult<i64> {
    let pid = integer(f, "patient_id")?;
    let mut id = integer(f, "id")?;
    let mut prior = f["correction"]["source_id"].as_i64();
    while let Some(source) = prior {
        if source >= id {
            return Err(conflict("Invalid consent correction history."));
        }
        let earlier = on_patient(c, pid, "patient_forms", source)?;
        if earlier.get("consent") != f.get("consent") {
            return Err(conflict("Mismatched consent history."));
        }
        prior = earlier["correction"]["source_id"].as_i64();
        id = source;
    }
    Ok(id)
}

pub(crate) fn withdrawn(c: &Connection, f: &Value) -> ApiResult<bool> {
    if f.get("consent").is_none() {
        return Ok(false);
    }
    let original = root(c, f)?;
    Ok(patient_records(c, ACTION, integer(f, "patient_id")?)?
        .iter()
        .any(|e| e["status"] == "withdrawn" && e["root_id"] == original))
}
pub(crate) fn history(c: &Connection, f: &Value) -> ApiResult<Vec<Value>> {
    let original = root(c, f)?;
    Ok(patient_records(c, ACTION, integer(f, "patient_id")?)?
        .into_iter()
        .filter(|e| {
            e["form_id"] == f["id"] || e["status"] == "withdrawn" && e["root_id"] == original
        })
        .map(|mut e| {
            if let Some(o) = e.as_object_mut() {
                o.remove("fingerprint");
                o.remove("request_id");
            }
            e
        })
        .collect())
}
fn current(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let f = on_patient(c, pid, "patient_forms", id)?;
    if !f["consent"].is_object() || f["status"] != "final" {
        return Err(conflict("Select a signed procedure consent."));
    }
    forms::verify(&f)?;
    let rows = history(c, &f)?;
    let child = patient_records(c, "patient_forms", pid)?
        .into_iter()
        .find(|r| r["correction"]["source_id"] == id);
    let patient = record(c, "patients", pid)?;
    let matching = patient["status"] == "active"
        && ["name", "dob"]
            .iter()
            .all(|k| f["patient_snapshot"][*k] == patient[*k]);
    let mut doc = json!({"form":f,"events":rows,"replacement":child.map(|x|json!({"id":x["id"],"status":x["status"]})),"patient_current":matching});
    doc["digest"] = json!(sha256_hex(&doc.to_string()));
    Ok(doc)
}
pub(super) async fn document(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "form_id"])?;
    let c = lock(&db)?;
    let id = integer(&v, "form_id")?;
    let doc = current(&c, integer(&v, "patient_id")?, id)?;
    audit(&c, "read_consent_signatures", "patient_forms", id)?;
    Ok(Json(doc))
}

pub(super) fn active_signatures(history: &[Value]) -> Vec<&Value> {
    let retired = history
        .iter()
        .filter_map(|e| e["retracts"].as_i64())
        .collect::<BTreeSet<_>>();
    history
        .iter()
        .filter(|e| {
            matches!(e["status"].as_str(), Some("provider" | "witness"))
                && !e["id"].as_i64().is_some_and(|id| retired.contains(&id))
        })
        .collect()
}

pub(super) async fn sign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "form_id",
            "digest",
            "status",
            "password",
            "staff_name",
            "person",
            "reason",
            "retracts",
            "confirm",
            "request_id",
        ],
    )?;
    // Remove credentials before computing a replay key or building any record.
    let password = v
        .as_object_mut()
        .and_then(|o| o.remove("password"))
        .ok_or_else(|| bad("Enter your current password."))?;
    let password = password
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| bad("Enter your current password."))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let actor = auth::current_actor().ok_or_else(|| bad("Sign in first."))?;
    if text(&v, "staff_name")? != actor.name {
        return Err(bad("Enter your own staff display name."));
    }
    if !auth::check_consent_password(&tx, &headers, &actor, password)? {
        audit(&tx, "consent_password_rejected", "staff", actor.id)?;
        tx.commit()?;
        return Err(bad(
            "The password was not accepted. Repeated failures temporarily block verification and sign-in.",
        ));
    }
    let (fingerprint, replay) = signed_attempt(&tx, ACTION, &v)?;
    if let Some(prior) = replay {
        tx.commit()?;
        return Ok(Json(prior));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "form_id")?;
    let document = current(&tx, pid, id)?;
    if text(&v, "digest")? != document["digest"] {
        return Err(conflict(
            "Consent details or staff signatures changed. Review the latest copy.",
        ));
    }
    let events = document["events"]
        .as_array()
        .ok_or_else(|| bad("Invalid signature history."))?;
    let active = active_signatures(events);
    let f = &document["form"];
    let withdrawn = events.iter().any(|e| e["status"] == "withdrawn");
    let status = text(&v, "status")?;
    let reason = optional(&v, "reason")?;
    let person = optional(&v, "person")?;
    if reason.len() > 1500 || person.len() > 200 {
        return Err(bad("Shorten the name or reason."));
    }
    if status != "withdrawn" && !person.is_empty()
        || status != "retracted" && !v["retracts"].is_null()
    {
        return Err(bad("Unexpected consent action details."));
    }
    let statement = match status {
        "provider" | "witness" => {
            if withdrawn
                || !document["replacement"].is_null()
                || document["patient_current"] != true
            {
                return Err(conflict(
                    "Only a current signed consent for this patient can receive new staff signatures.",
                ));
            }
            if !reason.is_empty() {
                return Err(bad(
                    "Review the consent without adding notes to the signature.",
                ));
            }
            if active.iter().any(|e| e["status"] == status) {
                return Err(conflict("This staff signature is already present."));
            }
            if active.iter().any(|e| e["recorded_by"]["id"] == actor.id) {
                return Err(conflict(
                    "The provider and witness must be different staff members.",
                ));
            }
            if status == "witness" {
                if f["consent"]["witness_required"] != true {
                    return Err(conflict("A witness was not requested."));
                }
                "I witnessed the patient or guardian sign the displayed procedure consent."
            } else {
                "I reviewed the listed procedures, discussion and signed answers in this consent."
            }
        }
        "retracted" => {
            let target = integer(&v, "retracts")?;
            if reason.is_empty() {
                return Err(bad("Enter why you are retracting this staff signature."));
            }
            if !active
                .iter()
                .any(|e| e["id"] == target && e["recorded_by"]["id"] == actor.id)
            {
                return Err(conflict("Retract only your own current staff signature."));
            }
            "I retract my prior staff signature for the reason recorded."
        }
        "withdrawn" => {
            if withdrawn || document["replacement"]["status"] == "final" {
                return Err(conflict(
                    "Choose the latest signed consent that has not been withdrawn.",
                ));
            }
            if person.is_empty() || reason.is_empty() {
                return Err(bad(
                    "Record who asked to withdraw and the details of the request.",
                ));
            }
            "I received and recorded a request to withdraw this procedure consent."
        }
        _ => return Err(bad("Choose a valid consent action.")),
    };
    let entry = create(
        &tx,
        ACTION,
        json!({"patient_id":pid,"form_id":id,"root_id":root(&tx,f)?,
        "form_sha256":f["sha256"],"status":status,"statement":statement,"retracts":v["retracts"],
        "reason":reason,"person":person,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    audit(&tx, &format!("consent_{status}"), "patient_forms", id)?;
    tx.commit()?;
    Ok(Json(entry))
}
