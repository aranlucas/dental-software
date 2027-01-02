//! The visitor receives just one expressly reviewed object. A reference
//! is meaningful only to this room and never acts as a document URL.
use super::*;
use crate::arch_model::presentation::RECORD;

struct Material {
    digest: String,
    document: Value,
    image: Value,
}
fn invalid() -> ApiError {
    bad("Select an available presentation for this chart.")
}
fn unavailable() -> ApiError {
    bad("This item is no longer being shared.")
}
fn plan(c: &Connection, pid: i64, id: i64) -> ApiResult<Material> {
    let case = on_patient(c, pid, "treatment_cases", id).map_err(|_| invalid())?;
    if !matches!(case["status"].as_str(), Some("presented" | "deferred")) {
        return Err(invalid());
    }
    let doc = cases::handout::document(c, &case)
        .map_err(|_| bad("The estimate changed. Check the case before presenting again."))?;
    // Construct the precise patient fields the staff member will preview.
    // Case IDs, health data, payer details, decision events and comments stay private.
    let mut options = Vec::new();
    for o in doc["options"].as_array().ok_or_else(invalid)? {
        let mut lines = Vec::new();
        let mut reductions = 0i64;
        for l in o["lines"].as_array().ok_or_else(invalid)? {
            if let Some(n) = l["savings_cents"].as_i64() {
                reductions = reductions.checked_add(n).ok_or_else(invalid)?;
            }
            lines.push(
                json!({"phase":l["phase"],"description":l["description"],"tooth":l["tooth"],
                  "surfaces":l["surfaces"],"fee_cents":l["fee_cents"]}),
            );
        }
        options.push(json!({"name":o["name"],"total_cents":o["total_cents"],"insurance_cents":o["insurance_cents"],
             "patient_cents":o["patient_cents"],"reductions_cents":reductions,"lines":lines}));
    }
    let public = json!({"name":doc["name"],"options":options});
    let digest = sha256_hex(&json!([public, doc["revision"]]).to_string());
    Ok(Material {
        digest,
        document: Value::Null,
        image: json!({"plan":public}),
    })
}

fn material(c: &Connection, pid: i64, reference: &Value) -> ApiResult<Material> {
    let id = integer(reference, "id")?;
    let kind = text(reference, "kind")?;
    if kind == "photo" {
        object(reference, &["id", "kind", "slot"])?;
    } else {
        object(reference, &["id", "kind"])?;
    }
    let (doc_id, digest) = match kind {
        "plan" => return plan(c, pid, id),
        "chart" => {
            let r = on_patient(c, pid, RECORD, id).map_err(|_| invalid())?;
            (integer(&r, "document_id")?, r["document_digest"].clone())
        }
        "radiograph" | "window" => {
            let key = if kind == "window" {
                dicom::VIEW
            } else {
                dicom::INSTANCE
            };
            let r = on_patient(c, pid, key, id).map_err(|_| invalid())?;
            (integer(&r, "display_id")?, r["display_sha256"].clone())
        }
        "photo" => {
            let r = on_patient(c, pid, series::capture::RECORD, id).map_err(|_| invalid())?;
            let slot = integer(reference, "slot")?;
            let photo = r["views"]
                .as_array()
                .and_then(|a| a.iter().find(|r| r["slot"] == slot))
                .ok_or_else(invalid)?;
            (integer(photo, "document_id")?, photo["file_digest"].clone())
        }
        _ => return Err(invalid()),
    };
    let doc = on_patient(c, pid, "documents", doc_id).map_err(|_| invalid())?;
    let bytes = sharing::file(c, doc_id, &doc).map_err(|_| invalid())?;
    if doc["media_type"] != "image/png" || sha256_bytes(&bytes) != digest {
        return Err(invalid());
    }
    Ok(Material {
        digest: digest.as_str().ok_or_else(invalid)?.to_owned(),
        document: json!(doc_id),
        image: json!({"bytes":STANDARD.encode(bytes)}),
    })
}
fn reference(v: &Value) -> ApiResult<Value> {
    match (v.get("reference"), v.get("illustration_id")) {
        (Some(r), None) => Ok(r.clone()),
        (None, Some(id)) => Ok(json!({"kind":"chart","id":id})),
        _ => Err(invalid()),
    }
}
pub(super) fn operate(
    c: &Connection,
    room: &mut Value,
    v: &Value,
    staff: bool,
) -> ApiResult<Value> {
    let pid = integer(&room["appointment"], "patient_id")?;
    let op = text(v, "operation")?;
    if (v.get("digest").is_some() || v.get("confirm").is_some()) && op != "show" {
        return Err(bad("Unexpected presentation fields."));
    }
    let mut image = Value::Null;
    match (staff, op) {
        (true, "preview" | "show") => {
            if v.get("receipt").is_some() || !room["display"].is_null() {
                return Err(bad("Stop sharing before selecting another item."));
            }
            let item = reference(v)?;
            let id = integer(&item, "id")?;
            auth::permissions::guard(
                c,
                EVENT,
                None,
                &json!({"event":"displayed","details":{"reference":item}}),
            )?;
            let source = material(c, pid, &item)?;
            if op == "preview" {
                room["preview"] = json!({"reference":item,"digest":source.digest});
                image = source.image;
                image["id"] = json!(id);
                image["digest"] = json!(source.digest);
            } else {
                if v["digest"] != source.digest
                    || v["confirm"] != true
                    || room["preview"]["reference"] != item
                    || room["preview"]["digest"] != v["digest"]
                {
                    return Err(bad("Review the exact item before sharing."));
                }
                let illustration = if item["kind"] == "chart" {
                    Some(id)
                } else {
                    None
                };
                let e = event(
                    c,
                    room,
                    "displayed",
                    json!({"reference":item,"illustration_id":illustration,"document_id":source.document,"digest":source.digest}),
                )?;
                room["preview"] = Value::Null;
                room["display"] = json!({"reference":item,"digest":source.digest,"illustration_id":illustration,"receipt":portal::secret()?,"share_event":e["id"],"opened":false});
            }
        }
        (true, "hide") | (false, "open") => {
            let active = &room["display"];
            if !active.is_object()
                || active["receipt"] != v["receipt"]
                || v.get("illustration_id").is_some()
                || v.get("reference").is_some()
            {
                return Err(unavailable());
            }
            let log = json!({"share_event":active["share_event"],"reference":active["reference"],"illustration_id":active["illustration_id"]});
            if staff {
                event(c, room, "hidden", log)?;
                room["display"] = Value::Null;
            } else {
                let doc = material(c, pid, &active["reference"]).map_err(|_| unavailable())?;
                if active["digest"] != doc.digest {
                    return Err(unavailable());
                }
                if active["opened"] != true {
                    event(c, room, "opened", log)?;
                    room["display"]["opened"] = json!(true);
                }
                image = doc.image;
                image["receipt"] = room["display"]["receipt"].clone();
            }
        }
        _ => return Err(unavailable()),
    }
    Ok(image)
}
pub(super) fn withdraw_stale(c: &Connection, room: &mut Value) -> ApiResult<bool> {
    let active = &room["display"];
    let reference = &active["reference"];
    if reference["kind"] != "plan" {
        return Ok(false);
    }
    let pid = integer(&room["appointment"], "patient_id")?;
    if material(c, pid, reference).is_ok_and(|data| active["digest"] == data.digest) {
        return Ok(false);
    }
    event(
        c,
        room,
        "withdrawn",
        json!({"share_event":active["share_event"],"reference":reference}),
    )?;
    room["display"] = Value::Null;
    Ok(true)
}
pub(super) fn project(room: &Value, staff: bool) -> Value {
    let display = &room["display"];
    if display.is_null() {
        return Value::Null;
    }
    if staff {
        return display.clone();
    }
    let mut public = json!({"receipt":display["receipt"]});
    match display["reference"]["kind"].as_str() {
        Some("plan") => public["format"] = json!("plan"),
        Some("photo") => public["format"] = json!("photo"),
        Some("radiograph" | "window") => public["format"] = json!("radiograph"),
        _ => {}
    }
    public
}

pub(super) fn chart(c: &Connection, room: &Value) -> ApiResult<Value> {
    let a = &room["appointment"];
    let pid = integer(a, "patient_id")?;
    let p = record(c, "patients", pid)?;
    let appointment = on_patient(c, pid, "appointments", integer(a, "appointment_id")?)?;
    let latest = patient_records(c, "health_reviews", pid)?.pop();
    let history = latest.as_ref().map(|r| {
        json!({"reviewed_on":r["reviewed_on"],"allergies":r["allergies"],
       "medications":r["medications"],"conditions":r["conditions"]})
    });
    let active: Vec<_> = medical::latest(c, pid)?
        .into_iter()
        .filter(|r| r["status"] == "active")
        .map(|r| {
            json!({
       "category":r["category"],"title":r["title"],"body":r["body"],"flag":r["flag"],
       "reaction":r["reaction"],"severity":r["severity"]})
        })
        .collect();
    let mut procedures:Vec<_>=patient_records(c,"procedures",pid)?
        .into_iter()
        .rev()
        .map(|r|{
            let linked=appointment["procedure_ids"].as_array().is_some_and(|a|a.contains(&r["id"]));
            json!({"status":r["status"],"description":r["description"],"tooth":r["tooth"],"surfaces":r["surfaces"],
                "date":r["service_date"],"assigned":linked})
        }).collect();
    procedures.sort_by_key(|r| r["assigned"] != true);
    audit(c, "review_virtual_chart", EVENT, integer(room, "id")?)?;
    Ok(
        json!({"patient_id":pid,"name":p["name"],"dob":p["dob"],"alerts":p["medical_alerts"],"reason":appointment["reason"],
        "checked_at":now(),"history":history,"entries":active,"procedures":procedures}),
    )
}
