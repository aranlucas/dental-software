//! Controlled, single-patient record copies. Review the projected information,
//! authorize its exact contents, and record any delivery as a separate action.
use super::*;
use std::collections::BTreeSet;
use workflow::{object, on_patient, optional};
mod archive;
mod contents;
const COPY: &str = "patient_copies";
pub(super) const RECORDS: &[&str] = &[COPY];
const GROUPS: &[&str] = &[
    "details",
    "medical",
    "clinical",
    "periodontal",
    "forms",
    "visits",
    "messages",
    "account",
    "originals",
];
const LIMIT: usize = 48 * 1024 * 1024;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/copies.js",
            asset("text/javascript", include_str!("../static/copies.js")),
        )
        .route(
            "/copies.css",
            asset("text/css", include_str!("../static/copies.css")),
        )
        .route("/api/copies/preview", post(preview))
        .route("/api/copies/approve", post(approve))
        .route("/api/copies/{id}/archive", get(export))
        .route("/api/copies/{id}/close", post(close))
}
type File = (String, Vec<u8>);
struct Packet {
    view: Value,
    files: Vec<File>,
    digest: String,
}
impl Packet {
    fn review(&self) -> Value {
        json!({"preview":self.view,"digest":self.digest})
    }
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    let c = lock(&db)?;
    let packet = contents::build(&c, &v)?;
    Ok(Json(packet.review()))
}
async fn approve(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    object(&v, &["request_id", "selection", "digest", "confirmed"])?;
    if v["confirmed"] != true {
        return Err(bad(
            "Check the recipient, authority, included records and exclusions",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, COPY, &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let set = &v["selection"];
    let packet = contents::build(&tx, set)?;
    if packet.digest != text(&v, "digest")? {
        return Err(conflict(
            "The selected chart or instructions changed. Preview this copy again.",
        ));
    }
    let row = workflow::create(
        &tx,
        COPY,
        json!({"patient_id":set["patient_id"],"recipient":set["recipient"],"purpose":set["purpose"],"sections":set["sections"],"status":"approved","digest":packet.digest,"request":v,"counts":packet.view["counts"],"expires_at":(Utc::now()+chrono::Duration::days(7)).to_rfc3339(),"events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(row)))
}
fn available(record: &Value) -> ApiResult<()> {
    if record["status"] != "approved" {
        return Err(conflict("This copy is closed"));
    }
    let end = chrono::DateTime::parse_from_rfc3339(text(record, "expires_at")?)
        .map_err(|_| bad("Invalid expiry"))?;
    if Utc::now() >= end {
        return Err(conflict("This approval expired. Preview a new copy."));
    }
    Ok(())
}
async fn export(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Response> {
    let (packet, row) = {
        let c = lock(&db)?;
        let row = record(&c, COPY, id)?;
        available(&row)?;
        let packet = contents::build(&c, &row["request"]["selection"])?;
        if packet.digest != row["digest"] {
            return Err(conflict(
                "The selected records changed after approval. Review a new copy.",
            ));
        }
        (packet, row)
    };
    let bytes = tokio::task::spawn_blocking(move || archive::encode(packet, &row))
        .await
        .map_err(|_| bad("Could not assemble archive"))??;
    {
        let c = lock(&db)?;
        available(&record(&c, COPY, id)?)?;
        audit(&c, "prepared", COPY, id)?;
    }
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=enamel-record-{id}.zip"),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        bytes,
    )
        .into_response())
}
async fn close(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    object(&v, &["patient_id", "status", "revision", "method", "note"])?;
    choice(&v, "status", &["delivered", "cancelled"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut row = on_patient(&tx, integer(&v, "patient_id")?, COPY, id)?;
    workflow::check_revision(&row, &v)?;
    if row["status"] != "approved" {
        return Err(conflict("This copy is closed"));
    }
    if v["status"] == "delivered" {
        choice(&v, "method", &["in_person", "external_secure", "postal"])?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM audit WHERE entity=? AND entity_id=? AND action='prepared')",params![COPY,id],|r|r.get::<_,bool>(0))?{return Err(conflict("Prepare the archive before recording its outside delivery"))}
    } else if v.get("method").is_some() {
        return Err(bad("A cancelled copy has no delivery method"));
    }
    workflow::transition(
        &tx,
        COPY,
        &mut row,
        json!({"status":v["status"],"method":v["method"],"note":text(&v,"note")?}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
