//! Dated device and component registers with append-only signed changes.
//! The latest device summary is rebuilt from its effective events on every write.
use super::*;
use std::collections::BTreeMap;
use workflow::{create, linked, object, on_patient, optional, past_day};
mod details;
const DEVICE: &str = "implant_devices";
const EVENT: &str = "implant_events";
pub(super) const RECORDS: &[&str] = &[DEVICE, EVENT];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/implants.js",
            asset("text/javascript", include_str!("../static/implants.js")),
        )
        .route(
            "/implants.css",
            asset("text/css", include_str!("../static/implants.css")),
        )
        .route("/api/implants/record", post(record_event))
}
fn latest(c: &Connection, id: i64) -> ApiResult<BTreeMap<i64, Value>> {
    let mut map = BTreeMap::new();
    for row in list(c, EVENT)?.into_iter().filter(|e| e["device_id"] == id) {
        map.insert(integer(&row, "sequence")?, row);
    }
    Ok(map)
}
fn summary(device: &Value, events: &BTreeMap<i64, Value>) -> ApiResult<Value> {
    let initial = events
        .get(&1)
        .ok_or_else(|| bad("Missing device registration"))?;
    let mut out = json!({});
    for k in ["id", "patient_id", "created_at", "recorded_by"] {
        out[k] = device[k].clone();
    }
    for k in [
        "tooth",
        "component",
        "fixture_id",
        "legacy_id",
        "source",
        "manufacturer",
        "system",
        "reference",
        "serial",
        "udi",
        "length",
        "diameter",
        "supplier",
        "batch",
        "expiry",
        "use_id",
        "units_issued",
        "item_id",
        "lot_id",
        "location",
        "sku",
        "stock_name",
    ] {
        out[k] = initial[k].clone();
    }
    out["placed_on"] = initial["service_date"].clone();
    out["placed_by"] = initial["provider"].clone();
    out["registered_id"] = initial["id"].clone();
    let mut last = None;
    let mut status = "void";
    let mut count = 0;
    for line in events.values().filter(|v| v["void"] != true) {
        let when = date(line, "service_date")?;
        if last.is_some_and(|d| when < d) {
            return Err(conflict("Device events must remain in date order"));
        }
        last = Some(when);
        status = match text(line, "action")? {
            "register" if count == 0 => "placed",
            "review" if !matches!(status, "removed" | "void") => status,
            "restore" if status == "placed" && out["component"] == "fixture" => {
                out["restored_on"] = json!(when);
                "restored"
            }
            "failure" if matches!(status, "placed" | "restored") => {
                out["failed_on"] = json!(when);
                "failed"
            }
            "remove" if matches!(status, "placed" | "restored" | "failed") => {
                out["removed_on"] = json!(when);
                "removed"
            }
            _ => {
                return Err(conflict(
                    "The change would leave an invalid sequence. Check later entries, removal and component links.",
                ));
            }
        };
        count += 1;
        out["last_date"] = line["service_date"].clone();
        out["last_event_id"] = line["id"].clone();
        out["next_date"] = line["next_date"].clone();
    }
    out["status"] = json!(status);
    out["event_count"] = json!(count);
    out["updated_at"] = json!(Utc::now().to_rfc3339());
    out["revision"] = json!(integer(device, "revision")? + 1);
    Ok(out)
}

fn clinical_links(tx: &Connection, v: &Value, entry: &mut Value, when: NaiveDate) -> ApiResult<()> {
    if let Some(appointment) = linked(tx, v, "appointment_id", "appointments")? {
        if timestamp(&appointment, "start")?.date() != when || !active(&appointment) {
            return Err(bad("Choose a current appointment on this event date"));
        }
        entry["appointment_id"] = appointment["id"].clone();
    }
    if let Some(p) = linked(tx, v, "procedure_id", "procedures")? {
        if !matches!(
            p["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        ) || p["tooth"]
            .as_str()
            .is_some_and(|t| !t.is_empty() && entry["tooth"] != t)
        {
            return Err(bad("Choose a current procedure for the same site"));
        }
        entry["procedure_id"] = p["id"].clone();
        entry["code"] = p["code"].clone();
    }
    if let Some(d) = linked(tx, v, "document_id", "documents")? {
        entry["document_id"] = d["id"].clone();
        entry["document_name"] = d["name"].clone();
        entry["document_revision"] = d["revision"].clone();
    }
    Ok(())
}
fn effective_entry(
    tx: &Connection,
    device: &Value,
    v: &Value,
    prior: Option<&Value>,
    sequence: i64,
) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    let action = text(v, "action")?;
    choice(
        v,
        "action",
        &["register", "restore", "review", "failure", "remove"],
    )?;
    let void = match v.get("void") {
        None => false,
        Some(b) => b.as_bool().ok_or_else(|| bad("Use a boolean void flag"))?,
    };
    let reason = if let Some(old) = prior {
        if old["action"] != action || old["void"] == true {
            return Err(conflict("Choose the latest active entry of the same type"));
        }
        text(v, "reason")?
    } else {
        if void {
            return Err(bad("Select a recorded entry to void"));
        }
        ""
    };
    let mut entry = json!({"patient_id":pid,"device_id":device["id"],"device_revision":integer(device,"revision")?+1,
   "action":action,"sequence":sequence,"void":void,"supersedes_id":v["supersedes_id"],"reason":reason});
    if void {
        let original = prior.ok_or_else(|| bad("Choose an event to void"))?;
        for key in [
            "service_date",
            "tooth",
            "component",
            "manufacturer",
            "system",
            "serial",
            "batch",
            "use_id",
            "item_id",
            "lot_id",
            "fixture_id",
            "provider",
        ] {
            entry[key] = original[key].clone();
        }
        return Ok(entry);
    }
    let when = past_day(v, "service_date")?;
    let next = optional(v, "next_date")?;
    if !next.is_empty() && (canonical_day(next)? <= when || action == "remove") {
        return Err(bad("Use a later follow-up date or clear it on removal"));
    }
    let provider = text(v, "provider")?;
    if provider.len() > 200 {
        return Err(bad("Keep the provider to 200 bytes"));
    }
    entry["service_date"] = json!(when);
    entry["next_date"] = json!(next);
    entry["provider"] = json!(provider);
    entry["notes"] = json!(text(v, "notes")?);
    if action == "register" {
        details::attach(tx, v, prior, &mut entry)?;
    } else {
        if !v["device"].is_null() {
            return Err(bad("Change the device through a registration correction"));
        }
        for key in [
            "tooth",
            "component",
            "system",
            "manufacturer",
            "batch",
            "serial",
            "fixture_id",
        ] {
            entry[key] = device[key].clone();
        }
    }
    clinical_links(tx, v, &mut entry, when)?;
    Ok(entry)
}

async fn record_event(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "device_id",
            "revision",
            "action",
            "service_date",
            "provider",
            "notes",
            "next_date",
            "device",
            "appointment_id",
            "procedure_id",
            "document_id",
            "supersedes_id",
            "void",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    normalize(&mut v);
    if v["device"].is_object() {
        normalize(&mut v["device"]);
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, EVENT, &v)?;
    if let Some(row) = replay {
        return Ok(Json(row));
    }
    let pid = integer(&v, "patient_id")?;
    let device = if let Some(device) = linked(&tx, &v, "device_id", DEVICE)? {
        if device["status"] == "void" {
            return Err(conflict("Register a new device after voiding an entry"));
        }
        device
    } else {
        if v["action"] != "register" || !v["supersedes_id"].is_null() {
            return Err(bad("Start with a device registration"));
        }
        insert(
            &tx,
            DEVICE,
            json!({"patient_id":pid,"revision":0,"recorded_by":auth::actor_snapshot()}),
        )?
    };
    workflow::check_revision(&device, &v)?;
    let id = integer(&device, "id")?;
    let mut events = latest(&tx, id)?;
    let prior = linked(&tx, &v, "supersedes_id", EVENT)?;
    let sequence = if let Some(ref original) = prior {
        let seq = integer(original, "sequence")?;
        if original["device_id"] != id || events.get(&seq).is_none_or(|e| e["id"] != original["id"])
        {
            return Err(conflict("Choose a current event for this device"));
        }
        seq
    } else {
        if v["action"] == "register" && !events.is_empty() {
            return Err(conflict("This device is already registered"));
        }
        events.keys().next_back().copied().unwrap_or(0) + 1
    };
    let mut entry = effective_entry(&tx, &device, &v, prior.as_ref(), sequence)?;
    if sequence == 1
        && events
            .values()
            .any(|e| e["sequence"] != 1 && e["void"] != true && e["tooth"] != entry["tooth"])
    {
        return Err(conflict(
            "Resolve later entries before moving a registration to a different site",
        ));
    }
    entry["request_id"] = v["request_id"].clone();
    entry["fingerprint"] = json!(fingerprint);
    let row = create(&tx, EVENT, entry)?;
    events.insert(sequence, row.clone());
    let updated = summary(&device, &events)?;
    details::validate(&tx, &updated)?;
    save(&tx, DEVICE, id, &updated)?;
    audit(
        &tx,
        if row["void"] == true {
            "void_implant_event"
        } else if prior.is_some() {
            "correct_implant_event"
        } else {
            "record_implant_event"
        },
        DEVICE,
        id,
    )?;
    tx.commit()?;
    Ok(Json(row))
}
