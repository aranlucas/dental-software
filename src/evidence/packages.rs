//! Link the finance request to a separate, private clinical selection. A
//! caller sees the package only while assigned or reviewing as an admin.
use super::*;
use axum::response::Response;
use material::Packet;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/evidence-package.js",
            asset(
                "text/javascript",
                include_str!("../../static/evidence-package.js"),
            ),
        )
        .route(
            "/evidence-package.css",
            asset(
                "text/css",
                include_str!("../../static/evidence-package.css"),
            ),
        )
        .route("/api/evidence/preview", post(preview))
        .route("/api/evidence/propose", post(propose))
        .route("/api/evidence/review", post(review))
        .route("/api/evidence/decision", post(decision))
        .route("/api/evidence/{id}/archive", get(export))
}
fn stale() -> ApiError {
    conflict("The request or supporting material changed. Refresh and review the current version.")
}
pub(super) fn context(c: &Connection, v: &Value, expected: &[&str]) -> ApiResult<(Value, Value)> {
    let claim = on_patient(
        c,
        integer(v, "patient_id")?,
        "claims",
        integer(v, "claim_id")?,
    )?;
    let registry = Registry::load(c)?;
    let row = registry.review(c, &claim)?;
    let event = registry
        .events
        .get(&integer(v, "claim_id")?)
        .ok_or_else(stale)?;
    let actor = auth::current_actor().ok_or_else(stale)?;
    if actor.role != "admin" && (actor.role != "clinician" || event["assignee"]["id"] != actor.id) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Review this request with the assigned clinician.".to_owned(),
        ));
    }
    if !row["stage"].as_str().is_some_and(|s| expected.contains(&s))
        || row["event_id"] != v["event_id"]
        || v["digest"] != row["digest"]
    {
        return Err(stale());
    }
    Ok((row, event.clone()))
}
pub(super) fn reviewed(c: &Connection, row: &Value, event: &Value) -> ApiResult<(Value, Packet)> {
    let proof = on_patient(
        c,
        integer(row, "patient_id")?,
        PROOF,
        integer(event, "proof_id")?,
    )?;
    if proof["claim_id"] != row["claim_id"] || proof["basis"] != row["basis"] {
        return Err(stale());
    }
    let mut packet = material::build(c, row, &proof["selection"])?;
    if packet.digest != proof["packet_digest"] {
        return Err(stale());
    }
    packet.manifest["reviewed_by"] = proof["recorded_by"]["name"].clone();
    packet.manifest["signed_at"] = proof["created_at"].clone();
    Ok((proof, packet))
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["patient_id", "claim_id", "event_id", "digest", "selection"],
    )?;
    let c = lock(&db)?;
    let (r, _) = context(&c, &v, &["requested", "returned"])?;
    let p = material::build(&c, &r, &v["selection"])?;
    Ok(Json(
        json!({"manifest":p.manifest,"packet_digest":p.digest}),
    ))
}
pub(super) fn next(r: &Value, e: &Value, status: &str, proof: &Value, note: &str) -> Value {
    json!({"patient_id":r["patient_id"],"claim_id":r["claim_id"],"previous_id":e["id"],"status":status,"basis":r["basis"],"policy_id":r["policy_id"],"suggestions":r["suggestions"],"needs":r["needs"],"assignee":e["assignee"],"due_date":e["due_date"],"proof_id":proof["id"],"note":note})
}
async fn propose(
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
            "selection",
            "packet_digest",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, PROOF, &v)?;
    if let Some(old) = replay {
        return Ok(Json(json!({"proof_id":old["id"]})));
    }
    let (r, e) = context(&tx, &v, &["requested", "returned"])?;
    let p = material::build(&tx, &r, &v["selection"])?;
    if p.digest != v["packet_digest"] {
        return Err(stale());
    }
    let proof = create(
        &tx,
        PROOF,
        json!({"claim_id":r["claim_id"],"patient_id":r["patient_id"],"event_id":e["id"],"basis":r["basis"],
 "packet_digest":p.digest,"selection":v["selection"],"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    let event = next(
        &r,
        &e,
        "proposed",
        &proof,
        "Clinical selection signed for administrative review.",
    );
    create(&tx, EVENT, event)?;
    tx.commit()?;
    Ok(Json(json!({"proof_id":proof["id"]})))
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "claim_id", "event_id", "digest"])?;
    let c = lock(&db)?;
    let (r, e) = context(&c, &v, &["proposed", "approved"])?;
    let (proof, p) = reviewed(&c, &r, &e)?;
    audit(&c, "reviewed", PROOF, integer(&proof, "id")?)?;
    Ok(Json(
        json!({"manifest":p.manifest,"packet_digest":p.digest,"documents":proof["selection"]["documents"],
 "proof_id":proof["id"],"expires_at":e["expires_at"],"recipient":e["recipient"]}),
    ))
}
pub(super) fn unexpired(event: &Value) -> ApiResult<()> {
    let expires =
        chrono::DateTime::parse_from_rfc3339(text(event, "expires_at")?).map_err(|_| stale())?;
    if Utc::now() >= expires {
        return Err(conflict(
            "This approval expired. Return the selection for a new review.",
        ));
    }
    Ok(())
}
async fn decision(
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
            "packet_digest",
            "status",
            "note",
            "recipient",
            "reference",
            "request_id",
            "confirm",
        ],
    )?;
    choice(&v, "status", &["approved", "returned", "external"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let status = text(&v, "status")?;
    let (r, e) = context(
        &tx,
        &v,
        match status {
            "approved" => &["proposed"],
            "external" => &["approved"],
            _ => &["proposed", "approved"],
        },
    )?;
    edi::replacement::guard(&tx, integer(&r, "claim_id")?)?;
    let id = integer(&e, "proof_id")?;
    let proof = on_patient(&tx, integer(&r, "patient_id")?, PROOF, id)?;
    let note = text(&v, "note")?;
    if note.chars().count() > 400 || note.chars().any(char::is_control) {
        return Err(bad("Use a short reason without clinical details."));
    }
    let mut event = next(&r, &e, status, &proof, note);
    if status != "returned" {
        let (_, p) = reviewed(&tx, &r, &e)?;
        if p.digest != v["packet_digest"] {
            return Err(stale());
        }
    }
    if status == "approved" {
        let recipient = text(&v, "recipient")?;
        if recipient.chars().count() > 100 || recipient.chars().any(char::is_control) {
            return Err(bad("Name the intended recipient."));
        }
        event["recipient"] = json!(recipient);
        event["expires_at"] = json!(Utc::now() + chrono::Duration::days(7));
    } else if !v["recipient"].is_null() {
        return Err(bad("Only name the recipient when approving."));
    }
    if status == "external" {
        unexpired(&e)?;
        let approval = integer(&e, "id")?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM audit WHERE entity=? AND entity_id=? AND action='prepared')",params![EVENT,approval],|r|r.get::<_,bool>(0))?{
      return Err(conflict("Prepare the approved ZIP before recording its outside delivery."));
    }
        event["reference"] = json!(control(&tx, &v)?);
        event["recipient"] = e["recipient"].clone();
    } else if !v["reference"].is_null() {
        return Err(bad("Only give a reference for a delivery."));
    }
    event["request_id"] = v["request_id"].clone();
    event["fingerprint"] = json!(fp);
    let item = create(&tx, EVENT, event)?;
    tx.commit()?;
    Ok(Json(item))
}
pub(super) fn approved(c: &Connection, id: i64) -> ApiResult<(Value, Packet)> {
    let event = record(c, EVENT, id)?;
    if event["status"] != "approved" {
        return Err(stale());
    }
    let claim = on_patient(
        c,
        integer(&event, "patient_id")?,
        "claims",
        integer(&event, "claim_id")?,
    )?;
    let r = Registry::load(c)?.review(c, &claim)?;
    if r["stage"] != "approved" || r["event_id"] != id {
        return Err(stale());
    }
    unexpired(&event)?;
    let (_, p) = reviewed(c, &r, &event)?;
    Ok((event, p))
}
async fn export(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Response> {
    let (approval, p) = {
        let c = lock(&db)?;
        approved(&c, id)?
    };
    let digest = p.digest.clone();
    let bytes = tokio::task::spawn_blocking(move || packet_zip::encode(approval, p))
        .await
        .map_err(|_| bad("Could not build attachment archive."))??;
    {
        let c = lock(&db)?;
        if approved(&c, id)?.1.digest != digest {
            return Err(stale());
        }
        audit(&c, "prepared", EVENT, id)?;
    }
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=enamel-attachments-{id}.zip"),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        bytes,
    )
        .into_response())
}
