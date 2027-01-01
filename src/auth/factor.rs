//! Optional staff authenticator enrollment, sign-in and one-use recovery.
//! Only a verified enrollment is included in the practice file. The QR and
//! recovery codes are returned once to the enrolling session.
use super::*;
use qrcode::{QrCode, render::svg};
use totp_rs::{Builder, Secret, Totp};
use workflow::object;
mod vault;
const EXPIRY: i64 = 300;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/authenticator.js",
            asset(
                "text/javascript",
                include_str!("../../static/authenticator.js"),
            ),
        )
        .route(
            "/authenticator.css",
            asset("text/css", include_str!("../../static/authenticator.css")),
        )
        .route("/api/factor/begin", post(begin))
        .route("/api/factor/enable", post(enable))
        .route("/api/factor/change", post(change))
        .route("/api/factor/reset", post(reset))
}
pub(crate) fn migrate(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TABLE staff_factors(staff_id INTEGER PRIMARY KEY REFERENCES staff(id),vault BLOB NOT NULL CHECK(length(vault)=77),last_step INTEGER NOT NULL,enabled_at TEXT NOT NULL);
 CREATE TABLE recovery_codes(staff_id INTEGER NOT NULL REFERENCES staff_factors(staff_id) ON DELETE CASCADE,fingerprint TEXT NOT NULL,PRIMARY KEY(staff_id,fingerprint));")?;
    Ok(())
}
fn pending(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS factor_setup(staff_id INTEGER PRIMARY KEY,session_id TEXT NOT NULL,reference TEXT NOT NULL,vault BLOB NOT NULL,expires INTEGER NOT NULL)")?;
    c.execute("DELETE FROM temp.factor_setup WHERE expires<=? OR NOT EXISTS (SELECT 1 FROM main.sessions WHERE session_id=temp.factor_setup.session_id)",[Utc::now().timestamp()])?;
    Ok(())
}
fn unavailable() -> ApiError {
    bad(
        "The authenticator is unavailable. Check the setup or ask a different administrator to review recovery.",
    )
}
fn random<const N: usize>() -> ApiResult<[u8; N]> {
    let mut value = [0u8; N];
    SysRng
        .try_fill_bytes(&mut value)
        .map_err(|_| unavailable())?;
    Ok(value)
}
fn otp(secret: Secret, username: &str) -> ApiResult<Totp> {
    Builder::new()
        .with_secret(secret)
        .with_issuer(Some("Enamel"))
        .with_account_name(username)
        .with_skew(1)
        .build()
        .map_err(|_| unavailable())
}
fn codes(c: &Connection, id: i64) -> ApiResult<Vec<String>> {
    c.execute("DELETE FROM recovery_codes WHERE staff_id=?", [id])?;
    let mut out = vec![];
    for _ in 0..8 {
        let bytes = random::<16>()?;
        let data = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|part| part.iter().map(|b| format!("{b:02X}")).collect::<String>())
            .collect::<Vec<_>>();
        c.execute(
            "INSERT INTO recovery_codes(staff_id,fingerprint) VALUES(?,?)",
            params![id, digest(&data.join(""))],
        )?;
        out.push(data.join("-"));
    }
    Ok(out)
}
pub(super) fn enabled(c: &Connection, id: i64) -> ApiResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM staff_factors WHERE staff_id=?)",
        [id],
        |r| r.get(0),
    )?)
}
pub(super) fn status(c: &Connection, a: &Actor) -> ApiResult<Value> {
    let active = c
        .query_row(
            "SELECT enabled_at FROM staff_factors WHERE staff_id=?",
            [a.id],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let left: i64 = c.query_row(
        "SELECT count(*) FROM recovery_codes WHERE staff_id=?",
        [a.id],
        |r| r.get(0),
    )?;
    let mut others = vec![];
    if a.role == "admin" {
        let mut stmt=c.prepare("SELECT s.id,s.display_name,s.username,f.enabled_at FROM staff_factors f JOIN staff s ON s.id=f.staff_id WHERE s.id<>? ORDER BY s.display_name,s.id")?;
        others=stmt.query_map([a.id],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"username":r.get::<_,String>(2)?,"enabled_at":r.get::<_,String>(3)?})))?.collect::<Result<Vec<_>,_>>()?;
    }
    Ok(json!({"enabled":active.is_some(),"enabled_at":active,"remaining":left,"others":others}))
}
fn exhausted(c: &Connection, id: i64) -> ApiResult<bool> {
    Ok(c.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM recovery_codes WHERE staff_id=?)",
        [id],
        |r| r.get(0),
    )?)
}
pub(super) fn reserve_last(c: &Connection, id: i64, proof: &Proof) -> ApiResult<()> {
    if matches!(proof, Proof::Recovered) && exhausted(c, id)? {
        return Err(bad(
            "This is your last recovery code. Replace your recovery codes first, or use your authenticator.",
        ));
    }
    Ok(())
}
pub(super) fn recovered_sign_in(c: &Connection, id: i64) -> ApiResult<Option<Vec<String>>> {
    if !exhausted(c, id)? {
        return Ok(None);
    }
    c.execute("DELETE FROM sessions WHERE staff_id=?", [id])?;
    audit_identity(c, "replace_exhausted_recovery_codes", id)?;
    Ok(Some(codes(c, id)?))
}
fn key(id: i64) -> String {
    format!("factor:{id}")
}
fn blocked(c: &Connection, id: i64) -> ApiResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM auth_attempts WHERE username=? AND locked_until>?)",
        params![key(id), Utc::now().timestamp()],
        |r| r.get(0),
    )?)
}
fn failed(c: &Connection, id: i64) -> ApiResult<()> {
    let now = Utc::now().timestamp();
    let n = c
        .query_row(
            "SELECT failures FROM auth_attempts WHERE username=? AND locked_until=0",
            [key(id)],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0)
        + 1;
    let until = if n >= 5 { now + 300 } else { 0 };
    c.execute("INSERT INTO auth_attempts(username,failures,locked_until) VALUES(?,?,?) ON CONFLICT(username) DO UPDATE SET failures=excluded.failures,locked_until=excluded.locked_until",params![key(id),n,until])?;
    audit(
        c,
        if until > 0 {
            "factor_blocked"
        } else {
            "factor_rejected"
        },
        "staff",
        id,
    )
}
fn clear(c: &Connection, id: i64) -> ApiResult<()> {
    c.execute("DELETE FROM auth_attempts WHERE username=?", [key(id)])?;
    Ok(())
}
fn normalize_code(v: &Value) -> String {
    v["factor_code"]
        .as_str()
        .filter(|s| s.len() <= 80)
        .unwrap_or("")
        .replace([' ', '-'], "")
        .to_ascii_uppercase()
}
fn step(id: i64, password: &str, blob: &[u8], code: &str) -> ApiResult<Option<i64>> {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(None);
    }
    let secret = vault::open(id, password, blob)?;
    let clock = otp(Secret::from(secret.as_slice()), "Staff")?;
    Ok(clock
        .check(code, Utc::now().timestamp().max(0) as u64)
        .map(|n| n as i64))
}
pub(super) enum Proof {
    Off,
    Required,
    Rejected,
    Accepted,
    Recovered,
}
pub(super) fn check(c: &Connection, id: i64, password: &str, v: &Value) -> ApiResult<Proof> {
    let row: Option<(Vec<u8>, i64)> = c
        .query_row(
            "SELECT vault,last_step FROM staff_factors WHERE staff_id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((blob, last)) = row else {
        return Ok(Proof::Off);
    };
    let code = normalize_code(v);
    if blocked(c, id)? {
        return Ok(Proof::Rejected);
    }
    if v.get("factor_code").is_none() || v["factor_code"] == "" {
        return Ok(Proof::Required);
    }
    if code.len() == 32
        && code.bytes().all(|b| b.is_ascii_hexdigit())
        && c.execute(
            "DELETE FROM recovery_codes WHERE staff_id=? AND fingerprint=?",
            params![id, digest(&code)],
        )? == 1
    {
        clear(c, id)?;
        audit_identity(c, "factor_recovery_used", id)?;
        return Ok(Proof::Recovered);
    }
    if let Some(n) = step(id, password, &blob, &code)?
        && n > last
    {
        c.execute(
            "UPDATE staff_factors SET last_step=? WHERE staff_id=?",
            params![n, id],
        )?;
        clear(c, id)?;
        return Ok(Proof::Accepted);
    }
    failed(c, id)?;
    Ok(Proof::Rejected)
}
pub(super) fn rewrap(c: &Connection, id: i64, old: &str, next: &str) -> ApiResult<()> {
    if let Some(blob) = c
        .query_row(
            "SELECT vault FROM staff_factors WHERE staff_id=?",
            [id],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()?
    {
        let secret = vault::open(id, old, &blob)?;
        c.execute(
            "UPDATE staff_factors SET vault=? WHERE staff_id=?",
            params![vault::seal(id, next, &secret)?, id],
        )?;
    }
    Ok(())
}
fn password<'a>(c: &Connection, id: i64, v: &'a Value) -> ApiResult<Option<&'a str>> {
    let username = staff(c, id)?;
    let value = v["current_password"].as_str().unwrap_or("");
    Ok(verify(c, text(&username, "username")?, value)?
        .filter(|uid| *uid == id)
        .map(|_| value))
}
fn denied(tx: rusqlite::Transaction<'_>) -> ApiResult<Json<Value>> {
    tx.commit()?;
    Err(bad(
        "Check your current password and enter a fresh code if enabled. Repeated failures temporarily block verification.",
    ))
}
fn session_key(c: &Connection, h: &HeaderMap) -> ApiResult<String> {
    c.query_row(
        "SELECT session_id FROM sessions WHERE token_hash=?",
        [digest(token(h)?)],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(unauthorized)
}
async fn begin(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["current_password"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = access::identify(&tx, &h, false)?;
    if enabled(&tx, a.id)? {
        return Err(conflict("This account already uses an authenticator"));
    }
    let Some(pw) = password(&tx, a.id, &v)? else {
        return denied(tx);
    };
    let username = staff(&tx, a.id)?;
    let login = text(&username, "username")?;
    let value = otp(Secret::new_stack(random()?), login)?;
    let uri = value.to_url().map_err(|_| unavailable())?;
    let qr = QrCode::new(uri.as_bytes())
        .map_err(|_| unavailable())?
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .build();
    let blob = vault::seal(a.id, pw, value.secret().as_bytes())?;
    let reference = STANDARD.encode(random::<16>()?);
    let expires = Utc::now().timestamp() + EXPIRY;
    pending(&tx)?;
    tx.execute("INSERT OR REPLACE INTO temp.factor_setup(staff_id,session_id,reference,vault,expires) VALUES(?,?,?,?,?)",params![a.id,session_key(&tx,&h)?,reference,blob,expires])?;
    audit(&tx, "begin_authenticator", "staff", a.id)?;
    tx.commit()?;
    Ok(Json(
        json!({"reference":reference,"manual":value.secret().to_base32(),"qr":STANDARD.encode(qr),"valid_seconds":EXPIRY}),
    ))
}
async fn enable(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["reference", "current_password", "factor_code", "confirm"],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm that you can store the recovery codes"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = access::identify(&tx, &h, false)?;
    let session = session_key(&tx, &h)?;
    pending(&tx)?;
    if enabled(&tx, a.id)? {
        return Err(conflict("This account already uses an authenticator"));
    }
    let blob: Vec<u8> = tx
        .query_row(
            "SELECT vault FROM temp.factor_setup WHERE staff_id=? AND session_id=? AND reference=?",
            params![a.id, session, text(&v, "reference")?],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            conflict("Setup expired or changed. Start again from the same workstation.")
        })?;
    let Some(pw) = password(&tx, a.id, &v)? else {
        return denied(tx);
    };
    if blocked(&tx, a.id)? {
        return denied(tx);
    }
    let Some(n) = step(a.id, pw, &blob, &normalize_code(&v))? else {
        failed(&tx, a.id)?;
        return denied(tx);
    };
    tx.execute(
        "INSERT INTO staff_factors VALUES(?,?,?,?)",
        params![a.id, blob, n, Utc::now().to_rfc3339()],
    )?;
    tx.execute("DELETE FROM temp.factor_setup WHERE staff_id=?", [a.id])?;
    clear(&tx, a.id)?;
    let list = codes(&tx, a.id)?;
    tx.execute(
        "DELETE FROM sessions WHERE staff_id=? AND session_id<>?",
        params![a.id, session],
    )?;
    audit(&tx, "enable_authenticator", "staff", a.id)?;
    tx.commit()?;
    Ok(Json(json!({"codes":list})))
}
fn remove(c: &Connection, id: i64) -> ApiResult<()> {
    c.execute("DELETE FROM recovery_codes WHERE staff_id=?", [id])?;
    c.execute("DELETE FROM staff_factors WHERE staff_id=?", [id])?;
    clear(c, id)
}
async fn change(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["current_password", "factor_code", "operation", "confirm"],
    )?;
    choice(&v, "operation", &["disable", "replace"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the effect on existing recovery codes"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = access::identify(&tx, &h, false)?;
    let Some(pw) = password(&tx, a.id, &v)? else {
        return denied(tx);
    };
    if !matches!(
        check(&tx, a.id, pw, &v)?,
        Proof::Accepted | Proof::Recovered
    ) {
        return denied(tx);
    }
    let result = if v["operation"] == "disable" {
        remove(&tx, a.id)?;
        audit(&tx, "disable_authenticator", "staff", a.id)?;
        json!({"disabled":true})
    } else {
        let list = codes(&tx, a.id)?;
        audit(&tx, "replace_recovery_codes", "staff", a.id)?;
        json!({"codes":list})
    };
    tx.execute(
        "DELETE FROM sessions WHERE staff_id=? AND session_id<>?",
        params![a.id, session_key(&tx, &h)?],
    )?;
    tx.commit()?;
    Ok(Json(result))
}
// Administrator recovery is a separate, explicit credential reset. It always
// requires the operator's credentials, a different account and a new password.
async fn reset(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    administrator()?;
    object(
        &v,
        &[
            "staff_id",
            "username",
            "enabled_at",
            "current_password",
            "factor_code",
            "password",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad(
            "Confirm the identity check for the selected staff member",
        ));
    }
    let id = integer(&v, "staff_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = access::identify(&tx, &h, false)?;
    if a.id == id || a.role != "admin" {
        return Err(forbidden());
    }
    let target = staff(&tx, id)?;
    if target["username"] != v["username"]
        || !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM staff_factors WHERE staff_id=? AND enabled_at=?)",
            params![id, text(&v, "enabled_at")?],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(conflict(
            "Check the selected account and refresh its enrollment status",
        ));
    }
    let Some(pw) = password(&tx, a.id, &v)? else {
        return denied(tx);
    };
    let proof = check(&tx, a.id, pw, &v)?;
    if !matches!(proof, Proof::Off | Proof::Accepted | Proof::Recovered) {
        return denied(tx);
    }
    reserve_last(&tx, a.id, &proof)?;
    let hash = hash_password(&v)?;
    let new = v["password"]
        .as_str()
        .ok_or_else(|| bad("Choose a new password"))?;
    let current: String =
        tx.query_row("SELECT password_hash FROM staff WHERE id=?", [id], |r| {
            r.get(0)
        })?;
    if new == pw
        || PasswordHash::new(&current).is_ok_and(|h| {
            Argon2::default()
                .verify_password(new.as_bytes(), &h)
                .is_ok()
        })
    {
        return Err(bad("Choose a different password for this account"));
    }
    tx.execute(
        "UPDATE staff SET password_hash=? WHERE id=?",
        params![hash, id],
    )?;
    remove(&tx, id)?;
    tx.execute("DELETE FROM sessions WHERE staff_id=?", [id])?;
    tx.execute(
        "DELETE FROM auth_attempts WHERE username=?",
        [text(&target, "username")?],
    )?;
    audit(&tx, "administrator_authenticator_reset", "staff", id)?;
    tx.commit()?;
    Ok(Json(json!({"reset":true})))
}
