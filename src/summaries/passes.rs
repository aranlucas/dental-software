//! A personal pass can grant exactly one checked copy. The portal overview
//! carries a title and receipt status only. Each open, print request and
//! acknowledgment checks the issuer, patient, signature and source versions.
use super::*;
fn unavailable() -> ApiError {
    conflict("This summary is unavailable. Please ask the office for a current copy.")
}
pub(crate) fn release(c: &Connection, pid: i64, selection: &Value) -> ApiResult<Value> {
    if selection.is_null() {
        return Ok(Value::Null);
    }
    object(
        selection,
        &["id", "source_digest", "verified", "allow_print"],
    )?;
    if selection["verified"] != true || !selection["allow_print"].is_boolean() {
        return Err(bad("Check the signed copy, patient and printing choice."));
    }
    let actor = auth::current_actor().ok_or_else(unavailable)?;
    auth::permissions::clinical_handoff(c, actor.id, &actor.role)?;
    let copy = current(c, pid, integer(selection, "id")?)?;
    if selection["source_digest"] != copy["source_digest"] {
        return Err(stale());
    }
    let grant = create(
        c,
        EVENT,
        json!({"patient_id":pid,"summary_id":copy["id"],"action":"portal_release","source_digest":copy["source_digest"],"allow_print":selection["allow_print"]}),
    )?;
    Ok(grant["id"].clone())
}
struct Grant {
    record: Value,
    copy: Value,
    opened: bool,
    received: Option<Value>,
}
impl Grant {
    fn get(c: &Connection, pid: i64, key: &Value) -> ApiResult<Self> {
        let id = key.as_i64().ok_or_else(unavailable)?;
        let r = on_patient(c, pid, EVENT, id)?;
        if r["action"] != "portal_release" {
            return Err(unavailable());
        }
        let actor = &r["recorded_by"];
        auth::permissions::clinical_handoff(c, integer(actor, "id")?, text(actor, "role")?)?;
        let copy = current(c, pid, integer(&r, "summary_id")?)?;
        if r["source_digest"] != copy["source_digest"] {
            return Err(unavailable());
        }
        let mut opened = false;
        let mut received = None;
        for row in list(c, EVENT)?
            .iter()
            .filter(|e| e["patient_id"] == pid && e["summary_id"] == copy["id"])
        {
            if row["action"] == "portal_open" && row["grant_id"] == id {
                opened = true
            }
            if row["action"] == "portal_receipt" {
                received = Some(row["created_at"].clone())
            }
        }
        Ok(Self {
            record: r,
            copy,
            opened,
            received,
        })
    }
    fn record(&self, c: &Connection, action: &str) -> ApiResult<()> {
        create(
            c,
            EVENT,
            json!({"action":action,"summary_id":self.copy["id"],"grant_id":self.record["id"],"patient_id":self.record["patient_id"]}),
        )?;
        Ok(())
    }
}
pub(crate) fn info(c: &Connection, pid: i64, key: &Value) -> ApiResult<Value> {
    if key.is_null() {
        return Ok(Value::Null);
    }
    match Grant::get(c, pid, key) {
        Ok(g) => Ok(
            json!({"title":g.copy["title"],"signed_at":g.copy["created_at"],"author":g.copy["provider"],"received_at":g.received,"allow_print":g.record["allow_print"]}),
        ),
        Err(e) if e.0.is_client_error() => Ok(Value::Null),
        Err(e) => Err(e),
    }
}
pub(crate) fn open(c: &Connection, pid: i64, key: &Value, v: &Value) -> ApiResult<Value> {
    object(v, &["action"])?;
    let g = Grant::get(c, pid, key).map_err(|_| unavailable())?;
    match v["action"].as_str() {
        Some("open_summary") => {
            if !g.opened {
                g.record(c, "portal_open")?;
            }
            audit(c, "portal_summary_open", COPY, integer(&g.copy, "id")?)?;
        }
        Some("print_summary") if g.opened && g.record["allow_print"] == true => {
            g.record(c, "portal_print")?
        }
        _ => return Err(unavailable()),
    }
    Ok(patient_view(&g.copy))
}
pub(crate) fn receipt(c: &Connection, pid: i64, key: &Value, v: &Value) -> ApiResult<()> {
    object(v, &["action", "received"])?;
    if v["received"] != true {
        return Err(bad("Confirm that you received this summary."));
    }
    let g = Grant::get(c, pid, key).map_err(|_| unavailable())?;
    if !g.opened {
        return Err(conflict(
            "Open the current summary before confirming receipt.",
        ));
    }
    if g.received.is_none() {
        g.record(c, "portal_receipt")?;
    }
    Ok(())
}
