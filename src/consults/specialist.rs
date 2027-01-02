//! One local recipient pass grants a single signed packet. External holders
//! never receive staff credentials, worklist views or chart identifiers.
use super::*;
use axum::response::{IntoResponse, Response};
use chrono::Duration;
use packet::{LOG, PACKET};
pub(crate) mod replies;

pub(crate) const PUBLIC: &[&str] = &["/api/specialist/enter", "/api/specialist/action"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/consults/issue", post(issue))
        .route("/api/consults/revoke", post(revoke))
        .route(PUBLIC[0], post(enter))
        .route(PUBLIC[1], post(action))
        .route(
            "/specialist.html",
            get(|| async { Html(include_str!("../../static/specialist.html")) }),
        )
        .route(
            "/specialist.js",
            asset(
                "text/javascript",
                include_str!("../../static/specialist.js"),
            ),
        )
        .route(
            "/specialist-staff.js",
            asset(
                "text/javascript",
                include_str!("../../static/specialist-staff.js"),
            ),
        )
        .route(
            "/specialist.css",
            asset("text/css", include_str!("../../static/specialist.css")),
        )
}
fn unavailable() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        "This specialist pass or packet is unavailable. Ask the sending office for a new pass."
            .into(),
    )
}
fn storage(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS specialist_access(
 packet_id INTEGER PRIMARY KEY,patient_id INTEGER NOT NULL,digest TEXT UNIQUE NOT NULL,reference TEXT UNIQUE NOT NULL,
 issued_by INTEGER NOT NULL,role TEXT NOT NULL,expires INTEGER NOT NULL,active INTEGER NOT NULL,scope TEXT NOT NULL);")?;
    c.execute(
        "DELETE FROM temp.specialist_access WHERE expires<=?",
        [Utc::now().timestamp()],
    )?;
    Ok(())
}
pub(crate) fn issued(c: &Connection) -> ApiResult<Vec<Value>> {
    storage(c)?;
    let mut stmt=c.prepare("SELECT packet_id,patient_id,reference,issued_by,active,expires,json_extract(scope, '$.allow_reply'),json_extract(scope, '$.allow_file') FROM temp.specialist_access ORDER BY expires")?;
    Ok(stmt.query_map([],|r|Ok(json!({"packet_id":r.get::<_,i64>(0)?,"patient_id":r.get::<_,i64>(1)?,
   "reference":r.get::<_,String>(2)?,"issued_by":r.get::<_,i64>(3)?,"active":r.get::<_,bool>(4)?,"expires":r.get::<_,i64>(5)?,"allow_reply":r.get::<_,bool>(6)?,"allow_file":r.get::<_,bool>(7)?})))?.collect::<Result<_,_>>()?)
}
pub(crate) fn expire_patient(c: &Connection, pid: i64) -> ApiResult<()> {
    storage(c)?;
    c.execute(
        "DELETE FROM temp.specialist_access WHERE patient_id=?",
        [pid],
    )?;
    Ok(())
}
pub(super) fn terminate(c: &Connection, id: i64) -> ApiResult<()> {
    storage(c)?;
    c.execute("DELETE FROM temp.specialist_access WHERE packet_id=?", [id])?;
    Ok(())
}
async fn issue(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "packet_id",
            "patient_id",
            "digest",
            "recipient",
            "allow_file",
            "allow_reply",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let a = auth::current_actor().ok_or_else(unavailable)?;
    auth::permissions::clinical_handoff(&tx, a.id, &a.role)?;
    let id = integer(&v, "packet_id")?;
    let pid = integer(&v, "patient_id")?;
    let data = packet::current(&tx, pid, id)?;
    if data["digest"] != v["digest"]
        || data["letter"]["recipient"] != text(&v, "recipient")?
        || v["confirm"] != true
    {
        return Err(bad("Confirm the approved recipient and packet."));
    }
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM temp.specialist_access WHERE packet_id=?)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(conflict(
            "End the current specialist pass before issuing another.",
        ));
    }
    let expires = (Utc::now() + Duration::minutes(10)).timestamp();
    let pass = portal::secret()?;
    let reference = portal::secret()?;
    let flag = |k: &str| -> ApiResult<bool> {
        match v.get(k) {
            None => Ok(false),
            Some(b) => b
                .as_bool()
                .ok_or_else(|| bad("Choose the specialist reply options.")),
        }
    };
    let allow_reply = flag("allow_reply")?;
    let allow_file = flag("allow_file")?;
    if allow_file && !allow_reply {
        return Err(bad("Enable a reply to accept a file."));
    }
    let scope = json!({"opened":[],"acknowledged":false,"digest":v["digest"],"allow_reply":allow_reply,"allow_file":allow_file});
    tx.execute("INSERT INTO temp.specialist_access(packet_id,patient_id,digest,reference,issued_by,role,expires,active,scope) VALUES(?,?,?,?,?,?,?,0,?)",
 params![id,pid,sha256_hex(&pass),reference,a.id,a.role,expires,scope.to_string()])?;
    audit(&tx, "specialist_pass", PACKET, id)?;
    tx.commit()?;
    Ok(Json(
        json!({"pass":pass,"reference":reference,"expires":expires}),
    ))
}
async fn revoke(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["packet_id", "patient_id", "reference", "confirm"])?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let id = integer(&v, "packet_id")?;
    let pid = integer(&v, "patient_id")?;
    let issuer=tx.query_row("SELECT issued_by FROM temp.specialist_access WHERE packet_id=? AND patient_id=? AND reference=?",params![id,pid,text(&v,"reference")?],|r|r.get::<_,i64>(0)).optional()?.ok_or_else(||conflict("The pass changed or has ended."))?;
    let a = auth::current_actor().ok_or_else(unavailable)?;
    if a.role != "admin" && issuer != a.id {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the issuer or an administrator can end this pass.".into(),
        ));
    }
    if v["confirm"] != true {
        return Err(bad("Confirm ending access."));
    }
    terminate(&tx, id)?;
    audit(&tx, "end_specialist_pass", PACKET, id)?;
    tx.commit()?;
    Ok(Json(json!({"ended":true})))
}
struct Session {
    id: i64,
    pid: i64,
    scope: Value,
    data: Value,
    expires: i64,
}
impl Session {
    fn read(c: &Connection, token: &str, active: bool) -> ApiResult<Self> {
        if token.len() != 32 {
            return Err(unavailable());
        }
        let(id,pid,scope,staff,role,expires):(i64,i64,String,i64,String,i64)=c.query_row("SELECT w.packet_id,w.patient_id,w.scope,w.issued_by,w.role,w.expires FROM temp.specialist_access w JOIN staff s ON w.issued_by=s.id
   WHERE w.digest=? AND w.active=? AND w.expires>? AND s.active=1 AND s.role=w.role",params![sha256_hex(token),active,Utc::now().timestamp()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(unavailable)?;
        auth::permissions::clinical_handoff(c, staff, &role).map_err(|_| unavailable())?;
        let scope: Value = serde_json::from_str(&scope).map_err(|_| unavailable())?;
        let data = packet::current(c, pid, id).map_err(|_| unavailable())?;
        if data["digest"] != scope["digest"] {
            return Err(unavailable());
        }
        Ok(Self {
            id,
            pid,
            scope,
            data,
            expires,
        })
    }
    fn view(&self) -> Value {
        json!({"expires":self.expires,"letter":self.data["letter"],"opened":self.scope["opened"],"acknowledged":self.scope["acknowledged"],"allow_reply":self.scope["allow_reply"],"allow_file":self.scope["allow_file"],"today":Local::now().date_naive()})
    }
}
async fn enter(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["pass", "recipient"])?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let mut s = Session::read(&tx, text(&v, "pass")?, false)?;
    if !text(&s.data["letter"], "recipient")?.eq_ignore_ascii_case(text(&v, "recipient")?) {
        return Err(unavailable());
    }
    let token = portal::secret()?;
    s.expires = (Utc::now() + Duration::minutes(15)).timestamp();
    tx.execute(
        "UPDATE temp.specialist_access SET active=1,digest=?,expires=? WHERE packet_id=?",
        params![sha256_hex(&token), s.expires, s.id],
    )?;
    auth::specialist_scope(|| audit(&tx, "specialist_enter", PACKET, s.id))?;
    tx.commit()?;
    Ok(Json(json!({"token":token,"view":s.view()})))
}
fn open(c: &Connection, s: &mut Session, v: &Value) -> ApiResult<Response> {
    object(v, &["action", "index"])?;
    let i = usize::try_from(integer(v, "index")?).map_err(|_| bad("Choose a listed file."))?;
    let entry = s.data["files"]
        .get(i)
        .ok_or_else(|| bad("Choose a listed file."))?;
    let key = integer(entry, "document_id")?;
    let bytes = sharing::file(c, key, entry).map_err(|_| unavailable())?;
    if sha256_bytes(&bytes) != entry["digest"] {
        return Err(unavailable());
    }
    let opened = s.scope["opened"].as_array_mut().ok_or_else(unavailable)?;
    if !opened.iter().any(|x| x == i) {
        opened.push(json!(i));
    }
    audit(c, "specialist_opened", "documents", key)?;
    sharing::file_response(text(entry, "media_type")?, bytes)
}
fn acknowledge(c: &Connection, s: &mut Session, v: &Value) -> ApiResult<()> {
    object(v, &["action", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm receipt of this packet."));
    }
    if s.scope["acknowledged"] == true {
        return Ok(());
    }
    if s.scope["opened"].as_array().ok_or_else(unavailable)?.len()
        != s.data["files"].as_array().ok_or_else(unavailable)?.len()
    {
        return Err(conflict(
            "Open each attachment before acknowledging the packet.",
        ));
    }
    let last = packet::latest(c, s.id)?;
    workflow::create(
        c,
        LOG,
        json!({"patient_id":s.pid,"packet_id":s.id,"referral_id":s.data["referral_id"],"previous_id":last["id"],
 "status":"received","method":"specialist","note":"Receipt acknowledged on a local specialist pass. Recipient identity was not independently verified."}),
    )?;
    s.scope["acknowledged"] = json!(true);
    Ok(())
}

async fn action(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Response> {
    origin(&h)?;
    let token = auth::token(&h).map_err(|_| unavailable())?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let mut s = Session::read(&tx, token, true)?;
    let op = text(&v, "action")?;
    let result = auth::specialist_scope(|| -> ApiResult<Response> {
        match op {
            "exit" => {
                object(&v, &["action"])?;
                audit(&tx, "specialist_exit", PACKET, s.id)?;
                return Ok(Json(json!({"ended":true})).into_response());
            }
            "refresh" => object(&v, &["action"])?,
            "open_file" => return open(&tx, &mut s, &v),
            "reply" => return replies::submit(&tx, &s, &v),
            "acknowledge" => acknowledge(&tx, &mut s, &v)?,
            _ => return Err(bad("Choose an available packet action.")),
        }
        Ok(Json(s.view()).into_response())
    })?;
    if matches!(op, "exit" | "reply") {
        terminate(&tx, s.id)?;
    } else if op != "refresh" {
        tx.execute(
            "UPDATE temp.specialist_access SET scope=? WHERE packet_id=?",
            params![s.scope.to_string(), s.id],
        )?;
    }
    tx.commit()?;
    Ok(result)
}
