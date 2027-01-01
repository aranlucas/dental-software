//! A new visitor has no patient account. Their pass can create one inquiry
//! and one short reservation. No patient search runs on these endpoints.
use super::*;
use chrono::Duration;
mod slots;

pub(crate) const ROUTES: &[&str] = &["/api/welcome/enter", "/api/welcome/respond"];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/welcome.html",
            get(|| async { Html(include_str!("../../static/welcome.html")) }),
        )
        .route(
            "/welcome.css",
            asset("text/css", include_str!("../../static/welcome.css")),
        )
        .route(
            "/welcome.js",
            asset("text/javascript", include_str!("../../static/welcome.js")),
        )
        .route(
            "/welcome-staff.js",
            asset(
                "text/javascript",
                include_str!("../../static/welcome-staff.js"),
            ),
        )
        .route("/api/prospects/prepare", post(prepare))
        .route("/api/prospects/issue", post(issue))
        .route("/api/prospects/revoke", post(revoke))
        .route(ROUTES[0], post(enter))
        .route(ROUTES[1], post(respond))
}
fn invalid() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        "This welcome pass or session is unavailable. Ask the front desk for a new pass.".into(),
    )
}
fn storage(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS welcome_access(
      id INTEGER PRIMARY KEY AUTOINCREMENT,ref TEXT NOT NULL UNIQUE,digest TEXT NOT NULL UNIQUE,issued_by INTEGER NOT NULL,
      role TEXT NOT NULL,expires INTEGER NOT NULL,active INTEGER NOT NULL,scope TEXT NOT NULL);")?;
    c.execute(
        "DELETE FROM temp.welcome_access WHERE expires<=?",
        [Utc::now().timestamp()],
    )?;
    Ok(())
}

/// Only front desk staff can enumerate and revoke passes. The reference
/// is generated independently from the credential and is never a token.
pub(crate) fn issued(c: &Connection) -> ApiResult<Vec<Value>> {
    storage(c)?;
    let mut stmt=c.prepare("SELECT w.ref,w.expires,w.active,json_extract(w.scope,'$.label'),s.display_name,w.issued_by FROM temp.welcome_access w JOIN staff s ON s.id=w.issued_by ORDER BY w.id DESC")?;
    Ok(stmt.query_map([],|r|Ok(json!({"ref":r.get::<_,String>(0)?,"expires":r.get::<_,i64>(1)?,"active":r.get::<_,bool>(2)?,"label":r.get::<_,String>(3)?,"staff":r.get::<_,String>(4)?,"issued_by":r.get::<_,i64>(5)?})))?.collect::<Result<Vec<_>,_>>()?)
}
fn authorize(c: &Connection, plan: &Value) -> ApiResult<auth::Actor> {
    let a = auth::current_actor().ok_or_else(invalid)?;
    auth::permissions::welcome(
        c,
        a.id,
        &a.role,
        plan["windows"].as_array().is_some_and(|r| !r.is_empty()),
    )?;
    Ok(a)
}
async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    authorize(&c, &v)?;
    Ok(Json(slots::proposal(&c, &v)?))
}
async fn issue(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["plan", "digest", "starts", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Review the new visitor’s welcome pass."));
    }
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let a = authorize(&tx, &v["plan"])?;
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM temp.welcome_access WHERE issued_by=?",
        [a.id],
        |r| r.get(0),
    )?;
    if count >= 20 {
        return Err(conflict(
            "End an unused welcome pass before issuing another.",
        ));
    }
    let scope = slots::selected(&tx, &v)?;
    let pass = portal::secret()?;
    let reference = portal::secret()?;
    let expires = (Utc::now() + Duration::minutes(10)).timestamp();
    tx.execute("INSERT INTO temp.welcome_access(ref,digest,issued_by,role,expires,active,scope) VALUES(?,?,?,?,?,0,?)",
        params![reference,sha256_hex(&pass),a.id,a.role,expires,scope.to_string()])?;
    audit(
        &tx,
        "welcome_issue",
        "welcome_access",
        tx.last_insert_rowid(),
    )?;
    tx.commit()?;
    Ok(Json(
        json!({"pass":pass,"ref":reference,"expires":expires,"label":scope["label"],"count":scope["times"].as_array().unwrap().len()}),
    ))
}
async fn revoke(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["ref", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm ending this pass."));
    }
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let a = auth::current_actor().ok_or_else(invalid)?;
    let (id, issuer): (i64, i64) = tx
        .query_row(
            "SELECT id,issued_by FROM temp.welcome_access WHERE ref=?",
            [text(&v, "ref")?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| conflict("This pass is already closed."))?;
    if a.role != "admin" && a.id != issuer {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the issuer or an administrator can end this pass.".into(),
        ));
    }
    tx.execute("DELETE FROM temp.welcome_access WHERE id=?", [id])?;
    audit(&tx, "welcome_revoked", "welcome_access", id)?;
    tx.commit()?;
    Ok(Json(json!({"ended":true})))
}

struct Session {
    id: i64,
    scope: Value,
    expires: i64,
}
fn read(c: &Connection, token: &str, active: bool) -> ApiResult<Session> {
    if token.len() != 32 {
        return Err(invalid());
    }
    let (id,scope,staff,role,expires):(i64,String,i64,String,i64)=c.query_row(
      "SELECT w.id,w.scope,w.issued_by,w.role,w.expires FROM temp.welcome_access w JOIN staff s ON w.issued_by=s.id
       WHERE w.digest=? AND w.active=? AND w.expires>? AND s.active=1 AND s.role=w.role",
      params![sha256_hex(token),active,Utc::now().timestamp()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or_else(invalid)?;
    let scope: Value = serde_json::from_str(&scope).map_err(|_| invalid())?;
    auth::permissions::welcome(
        c,
        staff,
        &role,
        scope["times"].as_array().is_some_and(|v| !v.is_empty()),
    )
    .map_err(|_| invalid())?;
    slots::verify(c, &scope).map_err(|_| invalid())?;
    Ok(Session { id, scope, expires })
}

async fn enter(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["pass"])?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let session = read(&tx, text(&v, "pass")?, false)?;
    let token = portal::secret()?;
    let expires = (Utc::now() + Duration::minutes(15)).timestamp();
    let view = slots::view(&tx, &session.scope, expires)?;
    tx.execute(
        "UPDATE temp.welcome_access SET digest=?,expires=?,active=1 WHERE id=?",
        params![sha256_hex(&token), expires, session.id],
    )?;
    auth::welcome_scope(|| audit(&tx, "welcome_enter", "welcome_access", session.id))?;
    tx.commit()?;
    Ok(Json(json!({"token":token,"view":view})))
}

fn submit(c: &Connection, scope: &Value, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "action",
            "contact",
            "preference",
            "start",
            "confirm",
            "referral",
        ],
    )?;
    let professional = scope["professional"] == true;
    if professional != v.get("referral").is_some() {
        return Err(bad("Use the form authorized by the office."));
    }
    if v["confirm"] != true {
        return Err(bad("Review the request before sending it to reception."));
    }
    let input = json!({"contact":v["contact"],"site_id":scope["site_id"],"source_version_id":scope["source_version_id"],"interest":scope["label"],"preference":v["preference"]});
    let info = details(c, &input)?;
    if info["contact"]["dob"] == "" {
        return Err(bad(
            "Enter a date of birth to help the front desk review your request.",
        ));
    }
    let slot = slots::request(c, scope, &v["start"])?;
    let day = Local::now().date_naive();
    let channel = if professional { "referral" } else { "kiosk" };
    let arranged = routing::assign(c, scope, &json!(channel), &info, !slot.is_null(), Some(day))?;
    let item = create(
        c,
        INQUIRY,
        json!({"details":info,"received_on":day,"channel":channel,"professional":professional,"status":"new","routing":arranged,"assignee":arranged["assignee"],
        "next_on":arranged["next_on"],"note":"","events":[],"requested_time":slot["start"]}),
    )?;
    if professional {
        if scope["allow_files"] != true && v["referral"].get("files").is_some() {
            return Err(bad("This pass does not accept files."));
        }
        consults::incoming::submit(c, &item, &v["referral"])?;
    }
    if !slot.is_null() {
        holds::place(c, &item, &slot, integer(scope, "hold_minutes")?)?;
    }
    audit(c, "welcome_request", INQUIRY, integer(&item, "id")?)?;
    Ok(json!({"received":true}))
}
async fn respond(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let token = h
        .get(header::AUTHORIZATION)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or_else(invalid)?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let s = read(&tx, token, true)?;
    let action = text(&v, "action")?;
    let out = auth::welcome_scope(|| -> ApiResult<Value> {
        match action {
            "exit" => {
                object(&v, &["action"])?;
                Ok(json!({"ended":true}))
            }
            "refresh" => {
                object(&v, &["action"])?;
                slots::view(&tx, &s.scope, s.expires)
            }
            "submit" => submit(&tx, &s.scope, &v),
            _ => Err(bad("Choose an available action.")),
        }
    })?;
    if action != "refresh" {
        tx.execute("DELETE FROM temp.welcome_access WHERE id=?", [s.id])?;
        auth::welcome_scope(|| audit(&tx, "welcome_exit", "welcome_access", s.id))?;
    }
    tx.commit()?;
    Ok(Json(out))
}
