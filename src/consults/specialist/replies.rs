//! A specialist response is unverified correspondence until the care team
//! explicitly handles it. File intake and clinical review are separate.
use super::*;
use std::collections::BTreeSet;
pub(crate) const REPLY: &str = "specialist_replies";
fn short<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    let t = text(v, k)?;
    if t.chars().any(char::is_control) || t.chars().count() > 140 {
        return Err(bad("Use one line of up to 140 characters."));
    }
    Ok(t)
}
fn attachment_upload(c: &Connection, s: &Session, file: &Value) -> ApiResult<Value> {
    if file.is_null() {
        return Ok(Value::Null);
    }
    object(file, &["title", "media_type", "content_base64"])?;
    if s.scope["allow_file"] != true {
        return Err(bad("This pass does not accept files."));
    }
    let p = record(c, "patients", s.pid)?;
    let mut grant = uploads::grant(&p, true);
    uploads::submit(
        c,
        &p,
        &mut grant,
        &json!({"title":file["title"],"media_type":file["media_type"],"content_base64":file["content_base64"],
 "kind":"referral","comment":"Received with a specialist reply. Check the patient and source before filing.","request_id":portal::secret()?,"confirm":true}),
    )?;
    Ok(grant["items"][0].clone())
}
pub(super) fn submit(c: &Connection, s: &Session, v: &Value) -> ApiResult<Response> {
    object(
        v,
        &[
            "action",
            "kind",
            "author",
            "message",
            "information",
            "file",
            "confirm",
        ],
    )?;
    if s.scope["allow_reply"] != true || s.scope["acknowledged"] != true || v["confirm"] != true {
        return Err(bad("Confirm receipt and use a pass that allows a reply."));
    }
    choice(v, "kind", &["report", "visit", "message", "decline"])?;
    let author = short(v, "author")?;
    let msg = text(v, "message")?;
    if msg.chars().count() > 5000 {
        return Err(bad("Use at most 5,000 characters in the reply."));
    }
    let info = &v["information"];
    let info = match text(v, "kind")? {
        "report" => {
            object(info, &["report_date"])?;
            json!({"report_date":past_day(info,"report_date")?})
        }
        "visit" => {
            object(info, &["visit_date", "provider", "location"])?;
            if s.data["letter"]["direction"] != "outgoing" {
                return Err(bad("An outside visit is not available for this letter."));
            }
            json!({"visit_date":canonical_day(text(info,"visit_date")?)?,"provider":short(info,"provider")?,"location":short(info,"location")?})
        }
        _ => {
            object(info, &[])?;
            json!({})
        }
    };
    let upload = attachment_upload(c, s, &v["file"])?;
    workflow::create(
        c,
        REPLY,
        json!({"patient_id":s.pid,"packet_id":s.id,"referral_id":s.data["referral_id"],"kind":v["kind"],
 "message":msg,"author":author,"information":info,"upload_id":upload}),
    )?;
    Ok(Json(json!({"submitted":true})).into_response())
}

pub(crate) fn unresolved(c: &Connection, id: i64) -> ApiResult<bool> {
    let reviewed = list(c, REVIEW)?
        .iter()
        .filter(|e| e["referral_id"] == id)
        .filter_map(|e| e["reply_id"].as_i64())
        .collect::<BTreeSet<_>>();
    Ok(list(c, REPLY)?.iter().any(|r| {
        r["referral_id"] == id && r["id"].as_i64().is_some_and(|x| !reviewed.contains(&x))
    }))
}

fn file_ref(c: &Connection, reply: &Value, d: &Value) -> ApiResult<Value> {
    if let Some(id) = reply["upload_id"].as_i64() {
        let decision = list(c, uploads::REVIEW)?
            .into_iter()
            .find(|log| log["upload_id"] == id && log["patient_id"] == reply["patient_id"])
            .ok_or_else(|| {
                conflict("File or decline the specialist upload in File intake first.")
            })?;
        if decision["id"] != d["upload_review_id"] {
            return Err(conflict("The file decision changed. Reload the reply."));
        }
        if decision["decision"] == "filed" {
            let key = integer(&decision, "document_id")?;
            let doc = on_patient(c, integer(reply, "patient_id")?, "documents", key)?;
            if doc["revision"] != d["document_revision"] {
                return Err(conflict("Review the current chart attachment."));
            }
            return Ok(json!({"document_id":key,"revision":doc["revision"]}));
        }
    } else if !d["upload_review_id"].is_null() {
        return Err(bad("This reply has no upload."));
    }
    if !d["document_revision"].is_null() {
        return Err(bad("Check the reviewed attachment."));
    }
    Ok(Value::Null)
}

/// Map an explicitly confirmed disposition to an ordinary referral event.
/// A report still needs a separate sign-off before it can close the case.
pub(crate) fn disposition(
    c: &Connection,
    r: &Value,
    d: &Value,
) -> ApiResult<(&'static str, Value, i64)> {
    object(
        d,
        &[
            "reply_id",
            "disposition",
            "upload_review_id",
            "document_revision",
        ],
    )?;
    let id = integer(d, "reply_id")?;
    let reply = on_patient(c, integer(r, "patient_id")?, REPLY, id)?;
    if reply["referral_id"] != r["id"] {
        return Err(bad("This reply belongs to another referral."));
    }
    if list(c, REVIEW)?.iter().any(|s| s["reply_id"] == id) {
        return Err(conflict("This reply has already been handled."));
    }
    let doc = file_ref(c, &reply, d)?;
    let (action, item) = match text(d, "disposition")? {
        "report" if reply["kind"] == "report" => (
            "report",
            json!({"document":doc,"author":reply["author"],"summary":reply["message"],"report_date":reply["information"]["report_date"]}),
        ),
        "visit" if reply["kind"] == "visit" => ("outside", reply["information"].clone()),
        "read" if matches!(reply["kind"].as_str(), Some("message" | "decline")) => {
            ("reply_read", json!({}))
        }
        "decline" => ("reply_declined", json!({})),
        _ => return Err(bad("Choose an available disposition for this reply.")),
    };
    Ok((action, item, id))
}
