//! A deliberately narrow application-advice profile for an individual
//! 275. Match the original transaction, parties and response controls.
//! Save coded edits only. This does not adjudicate or reopen a claim.
use super::*;
use interchange::{field, required};
pub(crate) const RESPONSE: &str = "claim_attachment_responses";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/attachment-advice.js",
            asset(
                "text/javascript",
                include_str!("../../../static/attachment-advice.js"),
            ),
        )
        .route("/api/evidence/files/{id}/preview", post(preview))
        .route("/api/evidence/files/{id}/advice", post(commit))
}
fn short(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn time(s: &str) -> bool {
    if !matches!(s.len(), 4 | 6 | 7 | 8) || !s.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    &s[..2] < "24" && &s[2..4] < "60" && (s.len() == 4 || &s[4..6] < "60")
}
fn parse(f: &Value, profile: &Value, raw: &str) -> ApiResult<Value> {
    let msg = interchange::read(raw, &["824"])?;
    if (!msg.sender.is_empty()
        && (msg.sender != profile["receiver"] || msg.receiver != profile["sender"]))
        || !short(msg.control, 9)
    {
        return Err(bad(
            "Check the test interchange sender, receiver and transaction control.",
        ));
    }
    let [b, payer, submitter, original, edits @ ..] = msg.rows.as_slice() else {
        return Err(bad("Choose one complete 824 application advice."));
    };
    let status = match (field(b, 8), field(original, 1)) {
        ("WQ", "TA") => "accepted",
        ("U", "TR") => "rejected",
        _ => return Err(bad("Expected an unambiguous 275 acceptance or rejection.")),
    };
    let control = integer(f, "control")?;
    if b.len() != 9
        || field(b, 0) != "BGN"
        || field(b, 1) != "11"
        || !short(field(b, 2), 50)
        || field(b, 6) != format!("{control:09}")
        || !field(b, 5).is_empty()
        || !field(b, 7).is_empty()
        || !time(field(b, 4))
    {
        return Err(bad(
            "Check the 824 reference, date, time and original 275 control.",
        ));
    }
    let day = interchange::day(field(b, 3))?;
    if field(b, 3) < text(f, "date")? {
        return Err(bad("The response predates the attachment."));
    }
    for (party, code, qualifier, id) in [
        (payer, "41", "PI", "payer_id"),
        (submitter, "40", "46", "sender"),
    ] {
        if party.len() != 5
            || field(party, 0) != "N1"
            || field(party, 1) != code
            || field(party, 3) != qualifier
            || required(party, 4)? != profile[id]
        {
            return Err(bad("Check the payer and submitter on this 824."));
        }
    }
    if original.len() != 12
        || field(original, 0) != "OTI"
        || field(original, 2) != "TN"
        || field(original, 3) != "NA"
        || !field(original, 4).is_empty()
        || !field(original, 5).is_empty()
        || field(original, 6) != f["date"]
        || field(original, 7) != f["time"]
        || interchange::number(original, 8)? as u64 != control as u64
        || field(original, 9) != "0001"
        || field(original, 10) != "275"
        || field(original, 11) != "005010X210"
    {
        return Err(bad(
            "The original group, date, time or transaction does not identify this 275.",
        ));
    }
    if (status == "accepted") != edits.is_empty() || edits.len() > 200 {
        return Err(bad(
            "Choose an acceptance without edits or a rejection with up to 200 edit segments.",
        ));
    }
    let mut ted = "";
    let mut needs_detail = false;
    let mut errors = Vec::new();
    for s in edits {
        match field(s, 0) {
            "TED" if s.len() == 2 && !needs_detail && short(field(s, 1), 3) => {
                ted = field(s, 1);
                needs_detail = true;
            }
            "RED"
                if !ted.is_empty()
                    && s.len() == 7
                    && field(s, 1) == "NA"
                    && field(s, 2).is_empty()
                    && field(s, 3) == "94"
                    && field(s, 4).is_empty()
                    && field(s, 5) == "IBP"
                    && short(field(s, 6), 12) =>
            {
                errors.push(json!({"code":ted,"industry":field(s,6)}));
                needs_detail = false;
            }
            _ => return Err(bad("Use coded TED and RED edit pairs only.")),
        }
    }
    if needs_detail {
        return Err(bad("Include a RED industry code after each TED."));
    }
    Ok(
        json!({"result":status,"date":day,"advice_reference":field(b,2),"transaction":msg.control,"errors":errors,"digest":sha256_hex(raw.trim())}),
    )
}
fn review(c: &Connection, id: i64, v: &Value) -> ApiResult<Value> {
    let file = record(c, FILE, id)?;
    let batch = record(c, exchange::FILE, integer(&file, "exchange_file_id")?)?;
    if file["status"] != "recorded"
        || batch["status"] != "recorded"
        || batch["profile"]["id"] != file["profile_id"]
    {
        return Err(conflict("Choose a 275 with a recorded handoff."));
    }
    let profile = &batch["profile"]["values"];
    let mut result = parse(&file, profile, v["content"].as_str().unwrap_or(""))?;
    let prior = list(c, RESPONSE)?;
    if prior.iter().any(|x| {
        x["file_id"] == id
            || x["digest"] == result["digest"]
            || (x["payer_id"] == profile["payer_id"]
                && x["advice_reference"] == result["advice_reference"])
    }) {
        return Err(conflict(
            "This file or advice reference already has a response.",
        ));
    }
    let cl = on_patient(
        c,
        integer(&file, "patient_id")?,
        "claims",
        integer(&file, "claim_id")?,
    )?;
    let historical =
        cl["exchange_file_id"] != file["exchange_file_id"] || cl["status"] != "submitted";
    for k in [
        "control",
        "claim_id",
        "patient_id",
        "reference",
        "exchange_file_id",
        "profile_id",
    ] {
        result[k] = file[k].clone();
    }
    result["file_id"] = file["id"].clone();
    result["payer_id"] = profile["payer_id"].clone();
    result["historical"] = json!(historical);
    result["file_digest"] = file["digest"].clone();
    Ok(result)
}
async fn preview(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["content"])?;
    let c = lock(&db)?;
    Ok(Json(review(&c, id, &v)?))
}
async fn commit(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["content", "preview", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, RESPONSE, &v)?;
    if let Some(old) = replay {
        if old["file_id"] != id {
            return Err(stale());
        }
        return Ok(Json(old));
    }
    let mut r = review(&tx, id, &v)?;
    if r != v["preview"] {
        return Err(conflict(
            "The response or claim changed. Preview the current file.",
        ));
    }
    r["request_id"] = v["request_id"].clone();
    r["fingerprint"] = json!(fp);
    let saved = create(&tx, RESPONSE, r)?;
    tx.commit()?;
    Ok(Json(saved))
}
