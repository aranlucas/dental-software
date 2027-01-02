//! Administrator-only backup checks. A file offered by the application is
//! separate from a signed comparison or a rehearsal of a restored practice.
use super::*;
use crate::workflow::{create, object, signed_attempt};

const EVIDENCE: &str = "backup_checks";
const PLAN: &str = "backup_plans";
const EXERCISE: &str = "recovery_drills";
const CLOSED: &str = "backup_retirements";
pub(crate) const RECORDS: &[&str] = &[PLAN, EVIDENCE, EXERCISE, CLOSED];
// A restored database inherits the source's historical checks. Its own
// reminders need fresh evidence, even if the snapshot is from today.
pub(crate) fn epoch(c: &Connection) -> ApiResult<i64> {
    scalar(
        c,
        "SELECT coalesce(max(id),0) FROM audit WHERE entity='backup' AND entity_id=0 AND action='restored'",
    )
}
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/recovery/record", post(sign))
        .route(
            "/recovery-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/recovery-model.js"),
            ),
        )
        .route(
            "/recovery-log.js",
            asset(
                "text/javascript",
                include_str!("../../static/recovery-log.js"),
            ),
        )
}

fn policy(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "action",
            "request_id",
            "confirm",
            "previous_id",
            "mode",
            "copy_days",
            "drill_days",
            "separate",
        ],
    )?;
    let previous = list(c, PLAN)?.pop();
    if v["previous_id"]
        != previous
            .as_ref()
            .map_or(Value::Null, |item| item["id"].clone())
    {
        return Err(conflict(
            "The backup reminders changed. Review the latest settings.",
        ));
    }
    choice(v, "mode", &["off", "protected", "either"])?;
    if !v["separate"].is_boolean() {
        return Err(bad("Choose the storage requirement."));
    }
    for key in ["copy_days", "drill_days"] {
        if !(1..=366).contains(&integer(v, key)?) {
            return Err(bad("Choose a reminder interval of 1–366 days."));
        }
    }
    Ok(
        json!({"previous_id":v["previous_id"],"mode":text(v,"mode")?,"copy_days":v["copy_days"],"drill_days":v["drill_days"],"separate":v["separate"]}),
    )
}
fn saved(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "action",
            "request_id",
            "confirm",
            "sha256",
            "bytes",
            "storage",
        ],
    )?;
    let hash = text(v, "sha256")?;
    let len = integer(v, "bytes")?;
    choice(v, "storage", &["local", "external", "offsite"])?;
    receipts(c)?;
    // Only snapshots exported from this running practice can be signed. A
    // recovery trial, previous restart or pasted report cannot create a match.
    let data:Option<String>=c.query_row(
        "SELECT report FROM temp.backup_results WHERE json_extract(report,'$.sha256')=?1 AND json_extract(report,'$.bytes')=?2 AND json_extract(report,'$.trial')=0 ORDER BY id DESC LIMIT 1",
        params![hash,len],|row|row.get(0)).optional()?;
    let Some(data) = data else {
        return Err(conflict(
            "Compare the saved file with a recent download from this workspace.",
        ));
    };
    let report: Value =
        serde_json::from_str(&data).map_err(|_| bad("Check report is unavailable."))?;
    if list(c, EVIDENCE)?
        .iter()
        .any(|r| r["report"]["sha256"] == hash)
    {
        return Err(conflict(
            "This saved copy already has a signed check. Prepare a new backup for a new check.",
        ));
    }
    let at = instant(&report, "at")?;
    Ok(
        json!({"report":report,"epoch":epoch(c)?,"snapshot_day":at.with_timezone(&Local).date_naive(),"storage":text(v,"storage")?}),
    )
}
fn active(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "check_id")?;
    let check = record(c, EVIDENCE, id)?;
    if check["epoch"] != epoch(c)? {
        return Err(conflict(
            "This file belongs to the source practice. Check a new copy of the restored practice.",
        ));
    }
    if list(c, CLOSED)?.iter().any(|r| r["check_id"] == id) {
        return Err(conflict(
            "This copy has been retired. Review the current checks.",
        ));
    }
    Ok(check)
}
fn instant(v: &Value, k: &str) -> ApiResult<chrono::DateTime<Utc>> {
    chrono::DateTime::parse_from_rfc3339(text(v, k)?)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|_| bad("A dated restore report is required."))
}
fn drill(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "action",
            "request_id",
            "confirm",
            "check_id",
            "report",
            "signin",
            "chart",
            "schedule",
            "account",
            "files",
        ],
    )?;
    let check = active(c, v)?;
    let report = &check["report"];
    let result = &v["report"];
    let verified = &result["restored"];
    object(
        result,
        &[
            "verified",
            "restored_at",
            "source_sha256",
            "sessions_removed",
            "restored",
        ],
    )?;
    object(
        verified,
        &[
            "schema",
            "integrity",
            "records",
            "patients",
            "appointments",
            "procedures",
            "ledger",
            "account_cents",
            "documents",
            "document_bytes",
            "patient_pictures",
            "pending_uploads",
            "staff",
            "audit",
            "sessions",
            "bytes",
            "sha256",
        ],
    )?;
    if result["verified"] != true
        || result["source_sha256"] != report["sha256"]
        || result["sessions_removed"] != 0
        || verified["sessions"] != 0
        || verified["integrity"] != "ok"
        || verified["audit"].as_i64() != report["audit"].as_i64().and_then(|x| x.checked_add(1))
        || verified["bytes"].as_u64().unwrap_or_default() == 0
        || !verified["sha256"].as_str().is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                && s != report["sha256"]
                && s != report["content_sha256"]
        })
    {
        return Err(bad(
            "Use the complete successful restore report for this saved file, with no active sessions.",
        ));
    }
    for key in [
        "schema",
        "patients",
        "records",
        "appointments",
        "procedures",
        "ledger",
        "account_cents",
        "staff",
        "documents",
        "document_bytes",
        "pending_uploads",
        "patient_pictures",
    ] {
        if verified.get(key).is_none() || verified[key] != report[key] {
            return Err(conflict(
                "The restored counts or balances differ from the saved file. Review the copy before continuing.",
            ));
        }
    }
    let at = instant(result, "restored_at")?;
    if at < instant(report, "at")? || at > Utc::now() {
        return Err(bad(
            "Use a restore report dated after the backup and no later than now.",
        ));
    }
    if ["signin", "chart", "schedule", "account", "files"]
        .iter()
        .any(|k| v[*k] != true)
    {
        return Err(bad(
            "Verify each step in the restored practice before signing.",
        ));
    }
    if list(c, EXERCISE)?
        .iter()
        .any(|d| d["restored_sha256"] == verified["sha256"])
    {
        return Err(conflict(
            "This restored practice is already recorded. Run a new rehearsal for a new entry.",
        ));
    }
    // Save the matched digest and date. Do not store supplied JSON or filenames.
    Ok(
        json!({"check_id":check["id"],"restored_sha256":verified["sha256"],"restored_at":at,"drill_day":at.with_timezone(&Local).date_naive(),
        "signin":true,"chart":true,"schedule":true,"account":true,"files":true}),
    )
}
fn retire(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &["action", "request_id", "confirm", "check_id", "reason"],
    )?;
    let check = active(c, v)?;
    choice(
        v,
        "reason",
        &["retired", "unavailable", "failed", "mistake"],
    )?;
    Ok(json!({"check_id":check["id"],"reason":text(v,"reason")?}))
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut db = lock(&db)?;
    let tx = db.transaction()?;
    auth::recheck_admin(&tx, &h)?;
    let kind = match text(&v, "action")? {
        "policy" => PLAN,
        "saved" => EVIDENCE,
        "drill" => EXERCISE,
        "retire" => CLOSED,
        _ => return Err(bad("Choose a recovery action.")),
    };
    let (fingerprint, prior) = signed_attempt(&tx, kind, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let mut item = match kind {
        PLAN => policy(&tx, &v)?,
        EVIDENCE => saved(&tx, &v)?,
        EXERCISE => drill(&tx, &v)?,
        _ => retire(&tx, &v)?,
    };
    item["fingerprint"] = json!(fingerprint);
    item["request_id"] = v["request_id"].clone();
    let result = create(&tx, kind, item)?;
    tx.commit()?;
    Ok(Json(result))
}
