//! Password-protected recovery exports use the interoperable age file format.
//! No passphrase, recipient, temporary decryption key or decrypted archive is
//! persisted by this path. Restore publishes an ordinary new SQLite database.
use super::*;
use age::secrecy::SecretString;
use std::io::Read;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;
const AGE_HEADER: &[u8] = b"age-encryption.org/v1\n";
// One memory-hard operation at a time. Bound recovery of files from disk
// to the same work factor used by this exporter.
const COST: u8 = 18;
static ACTIVE: Semaphore = Semaphore::const_new(1);
const UNLOCK: &str =
    "Cannot verify this protected backup. Check the passphrase and the complete original file.";

fn take(v: &mut Value, key: &str) -> ApiResult<Zeroizing<String>> {
    if let Some(Value::String(s)) = v.get_mut(key) {
        Ok(Zeroizing::new(std::mem::take(s)))
    } else {
        Err(bad("Enter the backup passphrase twice."))
    }
}
fn validate(mut v: Value) -> ApiResult<SecretString> {
    workflow::object(&v, &["passphrase", "repeat", "confirm"])?;
    let mut first = take(&mut v, "passphrase")?;
    let second = take(&mut v, "repeat")?;
    if first.trim().chars().count() < 16
        || first.len() > 1024
        || first.chars().any(char::is_control)
    {
        return Err(bad(
            "Use a separate passphrase of 16 or more characters, up to 1,024 bytes, without control characters.",
        ));
    }
    if *first != *second {
        return Err(bad("The backup passphrases do not match."));
    }
    if v["confirm"] != true {
        return Err(bad("Confirm you saved the passphrase separately."));
    }
    Ok(SecretString::from(std::mem::take(&mut *first)))
}
pub(super) async fn export(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Response> {
    origin(&headers)?;
    let secret = validate(v)?;
    let permit = ACTIVE.try_acquire().map_err(|_| {
        conflict("Another protected backup is in progress. Try again after it finishes.")
    })?;
    let (bytes, _) = prepare(&db, false, Some((secret, permit))).await?;
    {
        let c = lock(&db)?;
        auth::recheck_admin(&c, &headers)?;
    }
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=enamel-backup.sqlite3.age",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}
pub(super) fn inspect_header(path: &FilePath) -> Result<bool, String> {
    no_sidecars(path)?;
    if !fs::symlink_metadata(path)
        .map_err(|e| format!("Cannot read backup: {e}"))?
        .is_file()
    {
        return Err("Select a regular backup file".into());
    }
    let mut bytes = vec![0; AGE_HEADER.len()];
    match fs::File::open(path).and_then(|mut f| f.read_exact(&mut bytes)) {
        Ok(()) => Ok(bytes == AGE_HEADER),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(format!("Cannot read backup: {e}")),
    }
}
fn wrap(bytes: &[u8], secret: SecretString) -> Result<Vec<u8>, String> {
    let mut recipient = age::scrypt::Recipient::new(secret);
    recipient.set_work_factor(COST);
    age::encrypt(&recipient, bytes).map_err(|_| "Cannot protect the recovery copy.".into())
}
fn open(bytes: &[u8], secret: SecretString) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(AGE_HEADER) {
        return Err(UNLOCK.into());
    }
    let mut identity = age::scrypt::Identity::new(secret);
    identity.set_max_work_factor(COST);
    age::decrypt(&identity, bytes).map_err(|_| UNLOCK.into())
}
fn describe(report: &mut Value, outer: &[u8]) {
    report["protection"] = json!("age");
    report["content_sha256"] = report["sha256"].take();
    report["content_bytes"] = report["bytes"].take();
    report["sha256"] = json!(sha256_bytes(outer));
    report["bytes"] = json!(outer.len());
}
pub(super) fn seal(bytes: Vec<u8>, secret: SecretString, report: &mut Value) -> ApiResult<Vec<u8>> {
    let clear = Zeroizing::new(bytes);
    let encrypted = wrap(&clear, secret.clone()).map_err(|e| bad(&e))?;
    drop(clear);
    // Check the exact encrypted bytes and authenticate through the final chunk
    // before issuing a file or creating a successful preparation receipt.
    let decoded = Zeroizing::new(open(&encrypted, secret).map_err(|e| bad(&e))?);
    if report["sha256"] != sha256_bytes(&decoded) || report["bytes"] != decoded.len() {
        return Err(bad("The protected copy did not match the recovery trial."));
    }
    describe(report, &encrypted);
    Ok(encrypted)
}
pub(super) fn read(
    bytes: Vec<u8>,
    key: Option<SecretString>,
) -> Result<(Connection, Value), String> {
    if let Some(key) = key {
        let data = open(&bytes, key)?;
        let (db, mut report) = sample(data).map_err(|e| e.1)?;
        describe(&mut report, &bytes);
        Ok((db, report))
    } else if bytes.starts_with(AGE_HEADER) {
        Err("This protected backup requires its separate passphrase.".into())
    } else {
        sample(bytes).map_err(|e| e.1)
    }
}
