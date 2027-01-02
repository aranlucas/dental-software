//! One explicitly reviewed illustration at a time. The guest never
//! receives the document identity, source chart, staff note or download URL.
use super::*;
use crate::arch_model::presentation::RECORD;
fn picture(c: &Connection, pid: i64, id: i64) -> ApiResult<(Value, Vec<u8>)> {
    let saved = on_patient(c, pid, RECORD, id)
        .map_err(|_| bad("Choose a filed illustration for this patient."))?;
    let document_id = integer(&saved, "document_id")?;
    let doc = on_patient(c, pid, "documents", document_id)?;
    let bytes = sharing::file(c, document_id, &doc)
        .map_err(|_| bad("The filed illustration is unavailable."))?;
    if doc["media_type"] != "image/png" || sha256_bytes(&bytes) != saved["document_digest"] {
        return Err(bad("The filed illustration cannot be verified."));
    }
    Ok((saved, bytes))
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
        return Err(bad("Unexpected illustration fields."));
    }
    let unavailable = || bad("This illustration is no longer being shared.");
    let mut image = Value::Null;
    match (staff, op) {
        (true, "preview" | "show") => {
            auth::permissions::guard(c, EVENT, None, &json!({"event":"displayed"}))?;
            if v.get("receipt").is_some() {
                return Err(bad("Unexpected receipt."));
            }
            let id = integer(v, "illustration_id")?;
            let (record, bytes) = picture(c, pid, id)?;
            if op == "preview" {
                room["preview"] = json!({"id":id,"digest":record["document_digest"]});
                image = json!({"bytes":STANDARD.encode(bytes),"digest":record["document_digest"],"id":id});
            } else {
                if v["digest"] != record["document_digest"]
                    || v["confirm"] != true
                    || room["preview"]["id"] != id
                    || room["preview"]["digest"] != v["digest"]
                {
                    return Err(bad("Review the exact illustration before sharing."));
                }
                if !room["display"].is_null() {
                    return Err(bad("Stop the current illustration before sharing another."));
                }
                let e = event(
                    c,
                    room,
                    "displayed",
                    json!({"illustration_id":id,"document_id":record["document_id"],"digest":record["document_digest"]}),
                )?;
                room["preview"] = Value::Null;
                room["display"] = json!({"illustration_id":id,"receipt":portal::secret()?,"share_event":e["id"],"opened":false});
            }
        }
        (true, "hide") | (false, "open") => {
            let active = &room["display"];
            if !active.is_object()
                || active["receipt"] != v["receipt"]
                || v.get("illustration_id").is_some()
            {
                return Err(unavailable());
            }
            let id = integer(active, "illustration_id")?;
            if staff {
                event(
                    c,
                    room,
                    "hidden",
                    json!({"share_event":active["share_event"],"illustration_id":id}),
                )?;
                room["display"] = Value::Null;
            } else {
                let (_, bytes) = picture(c, pid, id).map_err(|_| unavailable())?;
                if active["opened"] != true {
                    event(
                        c,
                        room,
                        "opened",
                        json!({"share_event":active["share_event"],"illustration_id":id}),
                    )?;
                    room["display"]["opened"] = json!(true);
                }
                image =
                    json!({"bytes":STANDARD.encode(bytes),"receipt":room["display"]["receipt"]});
            }
        }
        _ => return Err(unavailable()),
    }
    Ok(image)
}
pub(super) fn project(room: &Value, staff: bool) -> Value {
    let display = &room["display"];
    if display.is_null() {
        Value::Null
    } else if staff {
        display.clone()
    } else {
        json!({"receipt":display["receipt"]})
    }
}
