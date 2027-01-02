//! Staff self-service and practice-wide session administration.
//! Session IDs exposed to staff are independent of bearer secrets.
use super::*;
const WINDOW: i64 = 8 * 60 * 60;
use workflow::object;
fn now() -> i64 {
    Utc::now().timestamp()
}
fn when(n: i64) -> ApiResult<String> {
    chrono::DateTime::from_timestamp(n, 0)
        .map(|v| v.to_rfc3339())
        .ok_or_else(unauthorized)
}
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/access.js",
            asset("text/javascript", include_str!("../../static/access.js")),
        )
        .route(
            "/access.css",
            asset("text/css", include_str!("../../static/access.css")),
        )
        .route("/api/access/sessions", get(sessions))
        .route("/api/access/activity", post(activity))
        .route("/api/access/dictation", get(dictation))
        .route("/api/access/policy", post(policy))
        .route("/api/access/sign-out", post(sign_out))
        .route("/api/access/label", post(label))
        .route("/api/access/password", post(password))
}
pub(crate) fn migrate(c: &Connection) -> ApiResult<()> {
    // Earlier sessions have no activity history. Require a new sign-in.
    c.execute_batch("DELETE FROM sessions;
 ALTER TABLE sessions ADD COLUMN session_id TEXT NOT NULL DEFAULT '';
 ALTER TABLE sessions ADD COLUMN issued_at INTEGER NOT NULL DEFAULT 0;
 ALTER TABLE sessions ADD COLUMN last_active INTEGER NOT NULL DEFAULT 0;
 ALTER TABLE sessions ADD COLUMN station TEXT NOT NULL DEFAULT '';
 CREATE UNIQUE INDEX sessions_id ON sessions(session_id);
 CREATE TABLE access_policy (id INTEGER PRIMARY KEY CHECK(id=1),minutes INTEGER NOT NULL CHECK(minutes BETWEEN 2 AND 240),revision INTEGER NOT NULL);
 INSERT INTO access_policy VALUES(1,15,1);")?;
    Ok(())
}
fn settings(c: &Connection) -> ApiResult<(i64, i64)> {
    Ok(c.query_row(
        "SELECT minutes,revision FROM access_policy WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}
fn prune(c: &Connection, minutes: i64, at: i64) -> ApiResult<()> {
    c.execute(
        "DELETE FROM sessions WHERE expires_at<=? OR last_active<=?",
        params![at, at - minutes * 60],
    )?;
    Ok(())
}
pub(super) fn start(c: &Connection, id: i64) -> ApiResult<Value> {
    let mut bytes = [0u8; 48];
    SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| bad("Unable to generate a session"))?;
    let value = STANDARD.encode(&bytes[..32]);
    let serial = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&bytes[32..]);
    let at = now();
    let expiry = at + WINDOW;
    let (minutes, _) = settings(c)?;
    prune(c, minutes, at)?;
    c.execute("INSERT INTO sessions(token_hash,staff_id,expires_at,session_id,issued_at,last_active) VALUES(?,?,?,?,?,?)",params![digest(&value),id,expiry,serial,at,at])?;
    Ok(
        json!({"token":value,"expires_at":when(expiry)?,"staff":staff(c,id)?,"idle_minutes":minutes,"remaining_seconds":minutes*60,"absolute_seconds":WINDOW}),
    )
}
pub(super) fn identify(c: &Connection, headers: &HeaderMap, touch: bool) -> ApiResult<Actor> {
    let key = digest(token(headers)?);
    let at = now();
    let (minutes, _) = settings(c)?;
    let record:Option<(Actor,i64,i64)>=c.query_row("SELECT s.id,s.display_name,s.role,t.expires_at,t.last_active,t.station FROM sessions t JOIN staff s ON s.id=t.staff_id WHERE t.token_hash=? AND s.active=1",[&key],|r|Ok((Actor{id:r.get(0)?,name:r.get(1)?,role:r.get(2)?,station:r.get(5)?},r.get(3)?,r.get(4)?))).optional()?;
    let (a, expires, last) = record.ok_or_else(unauthorized)?;
    if expires <= at || last <= at - minutes * 60 {
        c.execute("DELETE FROM sessions WHERE token_hash=?", [key])?;
        audit_identity(
            c,
            if expires <= at {
                "session_expired"
            } else {
                "idle_sign_out"
            },
            a.id,
        )?;
        return Err(unauthorized());
    }
    if touch && last < at {
        c.execute(
            "UPDATE sessions SET last_active=? WHERE token_hash=?",
            params![at, key],
        )?;
    }
    Ok(a)
}
pub(crate) fn current(c: &Connection, h: &HeaderMap) -> ApiResult<(String, i64, i64)> {
    c.query_row(
        "SELECT session_id,last_active,expires_at FROM sessions WHERE token_hash=?",
        [digest(token(h)?)],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()?
    .ok_or_else(unauthorized)
}
// The desktop bridge checks the same non-secret session identifier on
// every native speech transition. Reading it never renews an idle session.
async fn dictation(State(db): State<Db>, h: HeaderMap) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let a = identify(&c, &h, false)?;
    if !permissions::clinical_owner(&c, a.id, &a.role)? {
        return Err(forbidden());
    }
    Ok(Json(json!({"session_id":current(&c,&h)?.0})))
}
async fn activity(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["active", "workspace_token"])?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to renew the idle timer"))?;
    let c = lock(&db)?;
    let actor = identify(&c, &h, active)?;
    let changed = if v.get("workspace_token").is_some() {
        let token = text(&v, "workspace_token")?;
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad("Check the workspace token."));
        }
        changes::marker(&c, &actor)? != token
    } else {
        false
    };
    let (minutes, _) = settings(&c)?;
    let (_, last, expires) = current(&c, &h)?;
    let at = now();
    Ok(Json(
        json!({"idle_minutes":minutes,"remaining_seconds":(last+minutes*60).min(expires)-at,"absolute_seconds":expires-at,"workspace_changed":changed}),
    ))
}
async fn sessions(State(db): State<Db>, h: HeaderMap) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let a = identify(&c, &h, false)?;
    let (minutes, revision) = settings(&c)?;
    let at = now();
    prune(&c, minutes, at)?;
    let (mine, _, _) = current(&c, &h)?;
    let mut stmt=c.prepare("SELECT t.session_id,s.id,s.display_name,s.role,t.station,t.issued_at,t.last_active,t.expires_at FROM sessions t JOIN staff s ON s.id=t.staff_id WHERE s.active=1 AND (? OR t.staff_id=?) ORDER BY t.last_active DESC,t.session_id")?;
    let mut cur = stmt.query(params![a.role == "admin", a.id])?;
    let mut rows = vec![];
    while let Some(r) = cur.next()? {
        let serial: String = r.get(0)?;
        let last: i64 = r.get(6)?;
        let expiry: i64 = r.get(7)?;
        rows.push(json!({"session_id":serial,"current":serial==mine,"staff_id":r.get::<_,i64>(1)?,"name":r.get::<_,String>(2)?,"role":r.get::<_,String>(3)?,"station":r.get::<_,String>(4)?,
 "issued_at":when(r.get(5)?)?,"last_active":when(last)?,"expires_at":when(expiry)?,"idle_at":when((last+minutes*60).min(expiry))?}));
    }
    Ok(Json(
        json!({"sessions":rows,"minutes":minutes,"revision":revision,"factor":factor::status(&c,&a)?}),
    ))
}
async fn policy(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    administrator()?;
    object(&v, &["minutes", "revision", "confirm"])?;
    let n = integer(&v, "minutes")?;
    if !(2..=240).contains(&n) || v["confirm"] != true {
        return Err(bad("Confirm an idle limit from 2 to 240 minutes"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (old, revision) = settings(&tx)?;
    if revision != integer(&v, "revision")? {
        return Err(conflict("Sign-out settings have changed. Refresh first."));
    }
    if n == old {
        return Err(bad("Choose a different idle limit"));
    }
    prune(&tx, n.min(old), now())?;
    tx.execute(
        "UPDATE access_policy SET minutes=?,revision=revision+1 WHERE id=1",
        [n],
    )?;
    audit(&tx, "set_idle_minutes", "access_policy", n)?;
    tx.commit()?;
    Ok(Json(json!({"minutes":n})))
}
async fn sign_out(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["session_ids", "confirm"])?;
    let ids = v["session_ids"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 200)
        .ok_or_else(|| bad("Choose 1–200 active sessions"))?;
    if v["confirm"] != true {
        return Err(bad("Confirm the selected sessions"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let actor = identify(&tx, &h, false)?;
    let (mine, _, _) = current(&tx, &h)?;
    let (minutes, _) = settings(&tx)?;
    prune(&tx, minutes, now())?;
    for selected in ids {
        let id = selected
            .as_str()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| bad("Choose an active session"))?;
        if id == mine {
            return Err(bad("Use Sign out for this session"));
        }
        let owner: i64 = tx
            .query_row(
                "SELECT staff_id FROM sessions WHERE session_id=? AND (? OR staff_id=?)",
                params![id, actor.role == "admin", actor.id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| {
                conflict("One of these sessions is no longer available. Refresh first.")
            })?;
        tx.execute("DELETE FROM sessions WHERE session_id=?", [id])?;
        audit(&tx, "end_remote_session", "staff", owner)?;
    }
    tx.commit()?;
    Ok(Json(json!({"ended":ids.len()})))
}
async fn label(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["station"])?;
    let station = text(&v, "station")?;
    if station.chars().count() > 64 || station.chars().any(char::is_control) {
        return Err(bad("Enter a short workstation name on one line"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = identify(&tx, &h, false)?;
    tx.execute(
        "UPDATE sessions SET station=? WHERE token_hash=?",
        params![station, digest(token(&h)?)],
    )?;
    audit(&tx, "name_workstation", "staff", a.id)?;
    tx.commit()?;
    Ok(Json(json!({"station":station})))
}
async fn password(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["current_password", "password", "factor_code"])?;
    let old = v["current_password"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("Enter your current password"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = identify(&tx, &h, false)?;
    let person = staff(&tx, a.id)?;
    if verify(&tx, text(&person, "username")?, old)?.is_none() {
        audit(&tx, "password_change_rejected", "staff", a.id)?;
        tx.commit()?;
        return Err(bad(
            "The current password was not accepted. Repeated unsuccessful attempts temporarily block changes and new sign-ins.",
        ));
    }
    if v["password"] == old {
        return Err(bad("Choose a different password"));
    }
    let proof = factor::check(&tx, a.id, old, &v)?;
    if matches!(proof, factor::Proof::Required | factor::Proof::Rejected) {
        tx.commit()?;
        return Err(bad(
            "Enter a fresh authenticator code or an unused recovery code. Repeated failures temporarily block verification.",
        ));
    }
    factor::reserve_last(&tx, a.id, &proof)?;
    let hash = hash_password(&v)?;
    factor::rewrap(
        &tx,
        a.id,
        old,
        v["password"]
            .as_str()
            .ok_or_else(|| bad("Password required"))?,
    )?;
    tx.execute(
        "UPDATE staff SET password_hash=? WHERE id=?",
        params![hash, a.id],
    )?;
    tx.execute("DELETE FROM sessions WHERE staff_id=?", [a.id])?;
    audit(&tx, "change_password", "staff", a.id)?;
    tx.commit()?;
    Ok(Json(json!({"signed_out":true})))
}
