//! Backup downloads, offline verification and non-destructive recovery.
//! A candidate database only runs in a temporary connection. Do not open
//! external database paths through the live router.
use super::*;
pub(crate) mod planning;
mod protected;
use age::secrecy::SecretString;
use rusqlite::config::DbConfig;

use std::{fs, io::Write, path::Path as FilePath};

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(planning::routes())
        .route(
            "/recovery.js",
            asset("text/javascript", include_str!("../static/recovery.js")),
        )
        .route(
            "/recovery.css",
            asset("text/css", include_str!("../static/recovery.css")),
        )
        .route("/api/recovery/protected", post(protected::export))
        .route("/api/recovery/trial", post(trial))
        .route("/api/recovery/history", get(history))
}
fn scalar(db: &Connection, sql: &str) -> ApiResult<i64> {
    Ok(db.query_row(sql, [], |r| r.get(0))?)
}
fn schema(c: &Connection) -> ApiResult<Vec<(String, String, String)>> {
    let mut q = c.prepare(
        "SELECT type,name,sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' ORDER BY type,name",
    )?;
    let items = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(items.collect::<Result<_, _>>()?)
}
fn format_check(bytes: &[u8]) -> ApiResult<()> {
    if bytes.len() < 512
        || !bytes.starts_with(b"SQLite format 3\0")
        || !matches!(&bytes[18..20], [1, 1] | [2, 2])
    {
        return Err(bad("Select a complete Enamel SQLite backup"));
    }
    let size = match u16::from_be_bytes([bytes[16], bytes[17]]) {
        1 => 65536,
        n => usize::from(n),
    };
    let count = u32::from_be_bytes(bytes[28..32].try_into().unwrap()) as usize;
    if size < 512
        || !size.is_power_of_two()
        || !bytes.len().is_multiple_of(size)
        || (count != 0 && bytes[24..28] == bytes[92..96] && count != bytes.len() / size)
    {
        return Err(bad("Backup length does not match its SQLite pages"));
    }
    Ok(())
}
fn memory(mut bytes: Vec<u8>) -> ApiResult<Connection> {
    format_check(&bytes)?;
    // SQLite's deserialize API requires rollback format. Serialized WAL
    // snapshots already contain all pages, including committed WAL content.
    bytes[18..20].copy_from_slice(&[1, 1]);
    let mut c = Connection::open_in_memory()?;
    c.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    c.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    c.execute_batch("PRAGMA temp_store=MEMORY;PRAGMA foreign_keys=ON;")?;
    c.deserialize_read_exact("main", bytes.as_slice(), bytes.len(), false)?;
    c.execute_batch("PRAGMA cell_size_check=ON;")?;
    Ok(c)
}
fn check_schema(c: &Connection) -> ApiResult<()> {
    let version = scalar(c, "PRAGMA user_version")?;
    // No triggers, views or tables from an unknown database may run during
    // cleanup. Match the precise source version, including pre-upgrade copies.
    let reference = storage::reference(version)?;
    if schema(c)? != schema(&reference)? {
        return Err(bad(
            "Database structure differs from the expected Enamel schema",
        ));
    }
    Ok(())
}
fn validate_copy(c: &Connection) -> ApiResult<Value> {
    check_schema(c)?;
    let check: String = c.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(bad("SQLite integrity check failed"));
    }
    if scalar(c, "SELECT count(*) FROM pragma_foreign_key_check")? != 0 {
        return Err(bad("Backup contains missing foreign keys"));
    }
    if scalar(c, "SELECT count(*) FROM records WHERE NOT json_valid(data)")? != 0
        || scalar(
            c,
            "SELECT count(*) FROM records WHERE json_type(data)!='object' OR json_extract(data,'$.id') IS NOT id",
        )? != 0
    {
        return Err(bad(
            "Stored records have invalid JSON or mismatched identifiers",
        ));
    }
    if scalar(
        c,
        "SELECT count(*) FROM records a LEFT JOIN records p ON p.kind='patients' AND p.id=json_extract(a.data,'$.patient_id') WHERE json_type(a.data,'$.patient_id')='integer' AND json_extract(a.data,'$.patient_id')>0 AND p.id IS NULL",
    )? != 0
    {
        return Err(bad("A stored record refers to an unavailable patient"));
    }
    if scalar(
        c,
        "SELECT count(*) FROM files f JOIN records r ON f.id=r.id WHERE r.kind!='documents' OR f.media_type IS NOT json_extract(r.data,'$.media_type') OR length(f.content)=0 OR (json_type(r.data,'$.byte_count') IS NOT NULL AND length(f.content) IS NOT json_extract(r.data,'$.byte_count'))",
    )? != 0
        || scalar(
            c,
            "SELECT count(*) FROM records r LEFT JOIN files f ON r.id=f.id WHERE r.kind='documents' AND f.id IS NULL",
        )? != 0
    {
        return Err(bad(
            "Document files do not match their record types and sizes",
        ));
    }
    if scalar(
        c,
        "SELECT count(*) FROM records WHERE kind='ledger' AND (json_type(data,'$.amount_cents') IS NOT 'integer' OR json_type(data,'$.patient_id') IS NOT 'integer' OR json_extract(data,'$.patient_id')<=0)",
    )? != 0
    {
        return Err(bad("A ledger amount or patient identifier is invalid"));
    }
    if scalar(c, "PRAGMA user_version")? >= 5
        && scalar(
            c,
            "SELECT count(*) FROM access_policy WHERE id=1 AND minutes BETWEEN 2 AND 240 AND revision>0",
        )? != 1
    {
        return Err(bad("Backup is missing the sign-in policy"));
    }
    let photo_count = if scalar(c, "PRAGMA user_version")? >= 12 {
        photos::verify(c)?
    } else {
        0
    };
    let pending_uploads = if scalar(c, "PRAGMA user_version")? >= 8 {
        uploads::verify(c)?
    } else {
        0
    };
    let staff = scalar(c, "SELECT count(*) FROM staff")?;
    if staff != 0
        && scalar(
            c,
            "SELECT count(*) FROM staff WHERE active=1 AND role='admin'",
        )? == 0
    {
        return Err(bad("The backup has staff but no active administrator"));
    }
    Ok(
        json!({"patient_pictures":photo_count,"pending_uploads":pending_uploads,"schema":scalar(c,"PRAGMA user_version")?,"integrity":"ok","records":scalar(c,"SELECT count(*) FROM records")?,
  "patients":scalar(c,"SELECT count(*) FROM records WHERE kind='patients'")?,"appointments":scalar(c,"SELECT count(*) FROM records WHERE kind='appointments'")?,
  "procedures":scalar(c,"SELECT count(*) FROM records WHERE kind='procedures'")?,"ledger":scalar(c,"SELECT count(*) FROM records WHERE kind='ledger'")?,
  "account_cents":scalar(c,"SELECT coalesce(sum(json_extract(data,'$.amount_cents')),0) FROM records WHERE kind='ledger'")?,
  "documents":scalar(c,"SELECT count(*) FROM files")?,"document_bytes":scalar(c,"SELECT coalesce(sum(length(content)),0) FROM files")?,"staff":staff,
  "audit":scalar(c,"SELECT count(*) FROM audit")?,"sessions":scalar(c,"SELECT count(*) FROM sessions")?}),
    )
}
fn clean(c: &mut Connection) -> ApiResult<Vec<u8>> {
    check_schema(c)?;
    c.execute_batch("PRAGMA secure_delete=ON; DELETE FROM sessions; VACUUM;")?;
    let mut bytes = c.serialize("main")?.to_vec();
    format_check(&bytes)?;
    bytes[18..20].copy_from_slice(&[1, 1]);
    Ok(bytes)
}
fn sample(bytes: Vec<u8>) -> ApiResult<(Connection, Value)> {
    let digest = sha256_bytes(&bytes);
    let len = bytes.len();
    let db = memory(bytes)?;
    let mut output = validate_copy(&db)?;
    output["sha256"] = json!(digest);
    output["bytes"] = json!(len);
    Ok((db, output))
}
fn receipts(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS backup_results(id INTEGER PRIMARY KEY,report TEXT NOT NULL)")?;
    Ok(())
}
async fn history(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    receipts(&c)?;
    let mut q = c.prepare("SELECT report FROM temp.backup_results ORDER BY id DESC LIMIT 12")?;
    let values = q
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let rows = values
        .iter()
        .map(|s| serde_json::from_str::<Value>(s))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| bad("Cannot read recovery check results"))?;
    Ok(Json(json!(rows)))
}
pub(super) async fn snapshot(db: &Db, trial: bool) -> ApiResult<(Vec<u8>, Value)> {
    prepare(db, trial, None).await
}
async fn prepare(
    db: &Db,
    trial: bool,
    protection: Option<(SecretString, tokio::sync::SemaphorePermit<'static>)>,
) -> ApiResult<(Vec<u8>, Value)> {
    let (bytes, at) = {
        let mut source = lock(db)?;
        if !trial {
            audit(
                &source,
                if protection.is_some() {
                    "protected_requested"
                } else {
                    "requested"
                },
                "backup",
                0,
            )?;
        }
        (source.serialize("main")?.to_vec(), Utc::now().to_rfc3339())
    };
    let (bytes, mut report) = tokio::task::spawn_blocking(move || {
        let mut copy = memory(bytes)?;
        let bytes = clean(&mut copy)?;
        drop(copy);
        let (_, mut report) = sample(bytes.clone())?;
        if report["sessions"] != 0 {
            return Err(bad("The recovery trial retained staff sessions"));
        }
        let bytes = if let Some((key, _permit)) = protection {
            protected::seal(bytes, key, &mut report)?
        } else {
            bytes
        };
        Ok((bytes, report))
    })
    .await
    .map_err(|_| bad("Could not complete recovery check"))??;
    report["at"] = json!(at);
    report["trial"] = json!(trial);
    report["by"] = json!(auth::current_actor().map(|a| a.name));
    let c = lock(db)?;
    if trial {
        audit(&c, "trial_passed", "backup", 0)?;
    }
    receipts(&c)?;
    c.execute(
        "INSERT INTO temp.backup_results(report) VALUES(?)",
        [report.to_string()],
    )?;
    c.execute(
        "DELETE FROM temp.backup_results WHERE id <= (SELECT max(id)-12 FROM temp.backup_results)",
        [],
    )?;
    Ok((bytes, report))
}
async fn trial(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    workflow::object(&v, &[])?;
    Ok(Json(snapshot(&db, true).await?.1))
}
fn present(path: &FilePath) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Cannot check path: {error}")),
    }
}
fn no_sidecars(path: &FilePath) -> Result<(), String> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sibling = path.as_os_str().to_owned();
        sibling.push(suffix);
        if present(FilePath::new(&sibling))? {
            return Err(
                "Use a standalone backup and a destination without database sidecar files".into(),
            );
        }
    }
    Ok(())
}
pub fn protected_backup(path: &FilePath) -> Result<bool, String> {
    protected::inspect_header(path)
}
fn offline(path: &FilePath, key: Option<SecretString>) -> Result<(Connection, Value), String> {
    no_sidecars(path)?;
    if !fs::symlink_metadata(path)
        .map_err(|e| format!("Cannot read backup: {e}"))?
        .is_file()
    {
        return Err("Select a regular backup file".into());
    }
    let bytes = fs::read(path).map_err(|e| format!("Cannot read backup: {e}"))?;
    no_sidecars(path)?;
    protected::read(bytes, key)
}
/// Validate a standalone Enamel export without opening a live practice.
pub fn verify_backup(path: &FilePath) -> Result<Value, String> {
    verify_with_key(path, None)
}
pub fn verify_with_key(path: &FilePath, key: Option<SecretString>) -> Result<Value, String> {
    offline(path, key).map(|(_, report)| report)
}
/// Publish a verified, session-free database at a new path. Never replace
/// an existing file, including the backup itself or a running database.
pub fn restore_backup(source: &FilePath, destination: &FilePath) -> Result<Value, String> {
    restore_with_key(source, destination, None)
}
pub fn restore_with_key(
    source: &FilePath,
    destination: &FilePath,
    key: Option<SecretString>,
) -> Result<Value, String> {
    if destination.as_os_str().is_empty()
        || destination == FilePath::new(":memory:")
        || destination.file_name().is_none()
    {
        return Err("Set ENAMEL_DB to a new database file".into());
    }
    if present(destination)? {
        return Err(
            "ENAMEL_DB already exists. Choose a new destination to protect the current practice."
                .into(),
        );
    }
    no_sidecars(destination)?;
    let (mut db, report) = offline(source, key)?;
    let restored_at = Utc::now().to_rfc3339();
    // This staging copy may still have an older verified audit schema.
    db.execute(
        "INSERT INTO audit(action,entity,entity_id,created_at) VALUES('restored','backup',0,?)",
        [&restored_at],
    )
    .map_err(|e| e.to_string())?;
    let bytes = clean(&mut db).map_err(|e| e.1)?;
    drop(db);
    let directory = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| FilePath::new("."));
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let mut stage = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    stage
        .write_all(&bytes)
        .and_then(|_| stage.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    drop(bytes);
    let restored = verify_backup(stage.path())?;
    for k in [
        "records",
        "patients",
        "appointments",
        "procedures",
        "staff",
        "documents",
        "document_bytes",
        "patient_pictures",
        "ledger",
        "account_cents",
    ] {
        if restored[k] != report[k] {
            return Err(format!("Recovery count changed for {k}"));
        }
    }
    if restored["sessions"] != 0 {
        return Err("Recovery must require a fresh sign-in".into());
    }
    no_sidecars(destination)?;
    stage
        .persist_noclobber(destination)
        .map_err(|e| format!("Could not create new ENAMEL_DB: {}", e.error))?;
    Ok(
        json!({"verified":true,"restored_at":restored_at,"source_sha256":report["sha256"],"sessions_removed":report["sessions"],"restored":restored}),
    )
}
