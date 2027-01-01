//! Correct a rejected attachment without creating another 837D. The
//! attachment reference must remain the one on the original dental claim.
//! A new signed selection after the rejection is required for each retry.
use super::*;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/attachment-retry.js",
            asset(
                "text/javascript",
                include_str!("../../../static/attachment-retry.js"),
            ),
        )
        .route("/api/evidence/replacement", post(prepare))
        .route("/api/evidence/files/{id}/finish", post(finish))
}
pub(crate) fn guard(c: &Connection, claim_id: i64) -> ApiResult<()> {
    if list(c, FILE)?.iter().any(|f| {
        f["claim_id"] == claim_id && f["replaces_id"].is_i64() && f["status"] == "prepared"
    }) {
        return Err(conflict(
            "Record or retire the prepared replacement in Attachment files first.",
        ));
    }
    Ok(())
}
fn refusal() -> ApiError {
    conflict(
        "Use the latest rejected 275 on this open submission. Review the recipient and sign new material after the rejection.",
    )
}

fn original(
    c: &Connection,
    old: &Value,
    response: &Value,
    approval: &Value,
) -> ApiResult<(Value, Value)> {
    if old["status"] != "recorded"
        || response["file_id"] != old["id"]
        || response["result"] != "rejected"
        || response["historical"] != false
        || old["claim_id"] != approval["claim_id"]
        || old["patient_id"] != approval["patient_id"]
        || response["file_digest"] != old["digest"]
        || integer(approval, "proof_id")? <= integer(response, "id")?
    {
        return Err(refusal());
    }
    let id = integer(old, "claim_id")?;
    let cl = on_patient(c, integer(old, "patient_id")?, "claims", id)?;
    if cl["status"] != "submitted"
        || cl["exchange_file_id"] != old["exchange_file_id"]
        || exchange::reserved(c, id)?
        || list(c, FILE)?
            .iter()
            .any(|f| f["replaces_id"] == old["id"] && f["status"] == "recorded")
    {
        return Err(refusal());
    }
    let acts = list(c, "claim_activities")?;
    if acts
        .iter()
        .rfind(|x| x["claim_id"] == id)
        .is_some_and(|x| x["open_issue"] == "rejected")
    {
        return Err(conflict("Review the rejected 837D in Claim files first."));
    }
    let batch = record(c, exchange::FILE, integer(old, "exchange_file_id")?)?;
    let current = list(c, exchange::PROFILE)?
        .into_iter()
        .rfind(|p| p["plan_id"] == cl["plan_id"])
        .ok_or_else(refusal)?;
    if batch["status"] != "recorded"
        || batch["profile"] != current
        || old["profile_id"] != current["id"]
        || sha256_hex(text(&batch, "content")?) != batch["digest"]
    {
        return Err(refusal());
    }
    let item = paired(&batch)
        .find(|i| i["source"]["packet"]["claim_id"] == id)
        .ok_or_else(refusal)?
        .clone();
    let p = &item["source"]["packet"];
    let now = revenue::claim_packet(c, &cl, &acts)?;
    if old["reference"] != item["values"]["attachment_ref"]
        || p["support"]["reference"] != old["reference"]
        || [
            "patient_id",
            "name",
            "dob",
            "carrier",
            "plan",
            "service_date",
            "subscriber_id",
            "subscriber_name",
            "relationship",
            "priority",
            "total_cents",
        ]
        .iter()
        .any(|k| p[*k] != now[*k])
    {
        return Err(refusal());
    }
    Ok((batch, item))
}
fn generate(c: &Connection, mut f: Value) -> ApiResult<(Value, String)> {
    let old = record(c, FILE, integer(&f, "replaces_id")?)?;
    let receipt = record(c, advice::RESPONSE, integer(&f, "response_id")?)?;
    let (e, packet) = packages::approved(c, integer(&f, "event_id")?)?;
    let (batch, item) = original(c, &old, &receipt, &e)?;
    if f["packet_digest"] != packet.digest || f["profile_id"] != batch["profile"]["id"] {
        return Err(stale());
    }
    let (format, bytes) = content::payload(&packet)?;
    let header = json!({"profile":batch["profile"],"date":f["date"],"time":f["time"]});
    let data = encode::message(&header, &item, integer(&f, "control")?, format, &bytes)?;
    for k in ["exchange_file_id", "claim_id", "patient_id", "reference"] {
        f[k] = old[k].clone();
    }
    f["format"] = json!(format);
    f["byte_count"] = json!(bytes.len());
    f["digest"] = json!(sha256_hex(&data));
    f["expires_at"] = e["expires_at"].clone();
    Ok((f, data))
}

pub(super) fn checked(c: &Connection, file: &Value) -> ApiResult<String> {
    if file["status"] != "prepared" || !file["replaces_id"].is_i64() {
        return Err(stale());
    }
    let (current, data) = generate(c, file.clone())?;
    if current != *file {
        return Err(stale());
    }
    Ok(data)
}
async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "claim_id",
            "event_id",
            "digest",
            "profile_id",
            "replaces_id",
            "response_id",
            "packet_digest",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, FILE, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let (row, approval) = packages::context(&tx, &v, &["approved"])?;
    guard(&tx, integer(&row, "claim_id")?)?;
    let mut file = json!({"control":exchange::next_control(&tx)?,"replaces_id":v["replaces_id"],"event_id":approval["id"],
 "response_id":v["response_id"],"profile_id":v["profile_id"],"packet_digest":v["packet_digest"],
 "request_id":v["request_id"],"fingerprint":fp,"status":"prepared","events":[]});
    let now = Local::now();
    file["date"] = json!(now.format("%Y%m%d").to_string());
    file["time"] = json!(now.format("%H%M").to_string());
    let (f, _) = generate(&tx, file)?;
    let saved = create(&tx, FILE, f)?;
    tx.commit()?;
    Ok(Json(saved))
}
async fn finish(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["revision", "digest", "status", "note", "confirm"])?;
    choice(&v, "status", &["recorded", "retired"])?;
    let note = text(&v, "note")?;
    if v["confirm"] != true || note.chars().count() > 150 || note.chars().any(char::is_control) {
        return Err(bad(
            "Confirm the replacement with a brief reference or reason.",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut f = record(&tx, FILE, id)?;
    workflow::check_revision(&f, &v)?;
    if f["status"] != "prepared" || !f["replaces_id"].is_i64() || f["digest"] != v["digest"] {
        return Err(stale());
    }
    if v["status"] == "recorded" {
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM audit WHERE entity=? AND entity_id=? AND action='exported')",params![FILE,id],|r|r.get::<_,bool>(0))?{
        return Err(conflict("Download the approved 275 replacement first."));
    }
        checked(&tx, &f)?;
        let e = record(&tx, EVENT, integer(&f, "event_id")?)?;
        let p = on_patient(
            &tx,
            integer(&e, "patient_id")?,
            PROOF,
            integer(&e, "proof_id")?,
        )?;
        let mut event = packages::next(
            &e,
            &e,
            "external",
            &p,
            "Recorded a simulated replacement 275 handoff.",
        );
        event["reference"] = f["reference"].clone();
        event["recipient"] = e["recipient"].clone();
        event["attachment_file_id"] = f["id"].clone();
        create(&tx, EVENT, event)?;
    }
    transition(&tx, FILE, &mut f, json!({"status":v["status"],"note":note}))?;
    tx.commit()?;
    Ok(Json(f))
}
