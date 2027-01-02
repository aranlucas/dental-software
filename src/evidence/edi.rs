//! Pair an approved package with a future test 837D. Only an administrator
//! can authorize a receiver or retrieve the contents. The finance team can
//! manage the two control numbers and record or retire the pair atomically.
//! No clinical payload is stored in a file record or the shared state.
use super::*;
use workflow::transition;
pub(crate) mod advice;
mod content;
mod encode;
pub(crate) mod replacement;
pub(crate) const FILE: &str = "claim_attachment_files";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(advice::routes())
        .merge(replacement::routes())
        .route(
            "/claim-275.js",
            asset("text/javascript", include_str!("../../static/claim-275.js")),
        )
        .route("/api/evidence/pair", post(pair))
        .route("/api/evidence/unpair", post(unpair))
        .route("/api/evidence/files/{id}", get(download))
}

fn stale() -> ApiError {
    conflict(
        "The 275 link or its supporting material changed. Retire any prepared file and review the link.",
    )
}
async fn pair(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "claim_id",
            "event_id",
            "digest",
            "packet_digest",
            "profile_id",
            "reference",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let (r, approval) = packages::context(&tx, &v, &["approved"])?;
    packages::unexpired(&approval)?;
    let id = integer(&r, "claim_id")?;
    let claim = record(&tx, "claims", id)?;
    if !matches!(claim["status"].as_str(), Some("ready" | "draft")) || exchange::reserved(&tx, id)?
    {
        return Err(conflict(
            "Select a draft or ready claim outside any prepared file.",
        ));
    }
    if claim["priority"] != 1
        || claim["enrollment_snapshot"]["relationship"] != "self"
        || claim["plan_snapshot"]["is_medical"] == true
    {
        return Err(bad(
            "Use a primary dental claim with self coverage for this 275 test. The reviewed ZIP supports other claims.",
        ));
    }
    let profile = list(&tx, exchange::PROFILE)?
        .into_iter()
        .rfind(|p| p["plan_id"] == r["plan_id"])
        .ok_or_else(|| bad("Create a payer profile under Claim files first."))?;
    if profile["format"] == "837P"
        || profile["id"] != v["profile_id"]
        || profile["carrier"] != r["carrier"]
        || profile["plan_name"] != r["plan"]
    {
        return Err(conflict("Review the latest payer profile and recipient."));
    }
    exchange::validation::profile(&profile["values"])?;
    let (proof, p) = packages::reviewed(&tx, &r, &approval)?;
    if p.digest != v["packet_digest"] {
        return Err(stale());
    }
    let (ext, bytes) = content::payload(&p)?;
    let mut event = packages::next(
        &r,
        &approval,
        "paired",
        &proof,
        "Linked approved selection to a local 275 and 837D test pair.",
    );
    event["reference"] = json!(control(&tx, &v)?);
    event["expires_at"] = approval["expires_at"].clone();
    event["recipient"] = approval["recipient"].clone();
    event["profile_id"] = profile["id"].clone();
    event["format"] = json!(ext);
    event["payload_digest"] = json!(sha256_bytes(&bytes));
    event["request_id"] = v["request_id"].clone();
    event["fingerprint"] = json!(fp);
    let saved = create(&tx, EVENT, event)?;
    tx.commit()?;
    Ok(Json(saved))
}

// The administrator must be able to release a stale or expired link.
// Restore the original scope and expiry, never a fresh approval window.
async fn unpair(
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
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let (r, e) = packages::context(&tx, &v, &["paired", "changed", "closed"])?;
    if e["status"] != "paired" || exchange::reserved(&tx, integer(&r, "claim_id")?)? {
        return Err(conflict("Retire the 837D before removing its 275 link."));
    }
    let note = text(&v, "note")?;
    if note.chars().count() > 300 || note.chars().any(char::is_control) {
        return Err(bad("Give a short single-line reason."));
    }
    let proof = on_patient(
        &tx,
        integer(&e, "patient_id")?,
        PROOF,
        integer(&e, "proof_id")?,
    )?;
    let mut event = packages::next(&e, &e, "approved", &proof, note);
    event["expires_at"] = e["expires_at"].clone();
    event["recipient"] = e["recipient"].clone();
    event["request_id"] = v["request_id"].clone();
    event["fingerprint"] = json!(fp);
    let saved = create(&tx, EVENT, event)?;
    tx.commit()?;
    Ok(Json(saved))
}

fn paired(batch: &Value) -> impl Iterator<Item = &Value> {
    batch["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["source"]["packet"]["support"]["paired"] == true)
}
fn build(c: &Connection, batch: &Value, item: &Value, control: i64) -> ApiResult<(Value, String)> {
    let p = &item["source"]["packet"];
    let link = &p["support"];
    let id = integer(p, "claim_id")?;
    let claim = on_patient(c, integer(p, "patient_id")?, "claims", id)?;
    let registry = Registry::load(c)?;
    let row = registry.review(c, &claim)?;
    let e = registry.events.get(&id).ok_or_else(stale)?;
    if row["stage"] != "paired"
        || row["event_id"] != link["event_id"]
        || e["profile_id"] != batch["profile"]["id"]
        || row["reference"] != item["values"]["attachment_ref"]
        || p["relationship"] != "self"
        || p["priority"] != 1
    {
        return Err(stale());
    }
    packages::unexpired(e)?;
    let (_, packet) = packages::reviewed(c, &row, e)?;
    let (ext, bytes) = content::payload(&packet)?;
    if e["format"] != ext || e["payload_digest"] != sha256_bytes(&bytes) {
        return Err(stale());
    }
    let data = encode::message(batch, item, control, ext, &bytes)?;
    let meta = json!({"exchange_file_id":batch["id"],"claim_id":id,"patient_id":p["patient_id"],"event_id":e["id"],"reference":e["reference"],
    "control":control,"format":ext,"byte_count":bytes.len(),"date":batch["date"],"time":batch["time"],"profile_id":batch["profile"]["id"],
    "digest":sha256_hex(&data),"expires_at":e["expires_at"]});
    Ok((meta, data))
}

pub(crate) fn prepare_for(c: &Connection, batch: &Value) -> ApiResult<()> {
    for item in paired(batch) {
        let (mut file, _) = build(c, batch, item, exchange::next_control(c)?)?;
        file["status"] = json!("prepared");
        file["events"] = json!([]);
        create(c, FILE, file)?;
    }
    Ok(())
}

fn checked(c: &Connection, batch: &Value, item: &Value, file: &Value) -> ApiResult<String> {
    if file["status"] != "prepared" {
        return Err(stale());
    }
    let (meta, data) = build(c, batch, item, integer(file, "control")?)?;
    if meta.as_object().unwrap().iter().any(|(k, v)| file[k] != *v) {
        return Err(stale());
    }
    Ok(data)
}
async fn download(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<impl IntoResponse> {
    let c = lock(&db)?;
    let f = record(&c, FILE, id)?;
    let data = if f["replaces_id"].is_i64() {
        replacement::checked(&c, &f)?
    } else {
        let batch = record(&c, exchange::FILE, integer(&f, "exchange_file_id")?)?;
        if batch["status"] != "prepared" {
            return Err(conflict(
                "Only active prepared attachments can be downloaded.",
            ));
        }
        let item = paired(&batch)
            .find(|i| i["source"]["packet"]["claim_id"] == f["claim_id"])
            .ok_or_else(stale)?;
        exchange::verify_prepared(&c, &batch)?;
        checked(&c, &batch, item, &f)?
    };
    audit(&c, "exported", FILE, id)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"data":data,"digest":f["digest"]})),
    ))
}

fn batch_files(c: &Connection, batch: &Value) -> ApiResult<Vec<Value>> {
    Ok(list(c, FILE)?
        .into_iter()
        .filter(|f| f["exchange_file_id"] == batch["id"])
        .collect())
}

pub(crate) fn retire_for(c: &Connection, batch: &Value, note: &str) -> ApiResult<()> {
    if paired(batch).next().is_none() {
        return Ok(());
    }
    for mut file in batch_files(c, batch)? {
        if file["status"] != "prepared" {
            return Err(stale());
        }
        transition(c, FILE, &mut file, json!({"status":"retired","note":note}))?;
    }
    Ok(())
}

pub(crate) fn record_for(c: &Connection, batch: &Value, v: &Value) -> ApiResult<()> {
    if paired(batch).next().is_none() {
        if !v["attachments"].is_null() && v["attachments"] != json!([]) {
            return Err(stale());
        }
        return Ok(());
    }
    let files = batch_files(c, batch)?;
    let expected = files
        .iter()
        .map(|f| json!({"id":f["id"],"digest":f["digest"],"reference":f["reference"]}))
        .collect::<Vec<_>>();
    if files.len() != paired(batch).count() || v["attachments"] != json!(expected) {
        return Err(conflict(
            "Review the complete set of 275 files with the 837D before recording.",
        ));
    }
    for (item, mut file) in paired(batch).zip(files) {
        let id = integer(&file, "id")?;
        if !c.query_row("SELECT EXISTS(SELECT 1 FROM audit WHERE entity=? AND entity_id=? AND action='exported')",params![FILE,id],|r|r.get::<_,bool>(0))?{
        return Err(conflict("An administrator must download every linked 275 from Attachment files first."));
    }
        checked(c, batch, item, &file)?;
        let e = record(c, EVENT, integer(&file, "event_id")?)?;
        let proof = on_patient(
            c,
            integer(&e, "patient_id")?,
            PROOF,
            integer(&e, "proof_id")?,
        )?;
        let mut event = packages::next(
            &e,
            &e,
            "external",
            &proof,
            "Recorded a simulated joint handoff with the 837D.",
        );
        event["reference"] = e["reference"].clone();
        event["recipient"] = e["recipient"].clone();
        event["attachment_file_id"] = file["id"].clone();
        create(c, EVENT, event)?;
        transition(
            c,
            FILE,
            &mut file,
            json!({"status":"recorded","note":v["note"]}),
        )?;
    }
    Ok(())
}
