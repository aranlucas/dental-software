//! Local office chat. Content is available only to participants and never
//! projected into patient data, the full staff state or passive notifications.
use super::*;
use std::collections::BTreeSet;
use workflow::{object, optional};
mod listing;
pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/staff-chat.js",
            asset("text/javascript", include_str!("../static/staff-chat.js")),
        )
        .route(
            "/staff-chat.css",
            asset("text/css", include_str!("../static/staff-chat.css")),
        )
        .route("/api/staff-chat/signal", get(listing::signal))
        .route("/api/staff-chat/list", get(listing::inbox))
        .route("/api/staff-chat/history/{id}", get(listing::history))
        .route("/api/staff-chat/send", post(send))
        .route("/api/staff-chat/mark", post(mark))
}

fn denied() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "This conversation is not available to this account.".into(),
    )
}
fn actor(c: &Connection) -> ApiResult<auth::Actor> {
    let a = auth::current_actor().ok_or_else(denied)?;
    // A role change ends a session. Check again inside this transaction in
    // case an administrator changed the account after request authentication.
    let current:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM staff WHERE id=? AND active=1 AND role=? AND role<>'read_only')",params![a.id,a.role],|r|r.get(0))?;
    if !current {
        return Err(denied());
    }
    Ok(a)
}
fn member(c: &Connection, a: &auth::Actor, id: i64) -> ApiResult<()> {
    let yes:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM chat_members WHERE thread_id=? AND staff_id=? AND role=? AND retired=0)",params![id,a.id,a.role],|r|r.get(0))?;
    if !yes {
        return Err(denied());
    }
    Ok(())
}
fn verify_reference(c: &Connection, id: i64, at: i64) -> ApiResult<()> {
    let valid: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_messages WHERE thread_id=? AND id=?)",
        params![id, at],
        |r| r.get(0),
    )?;
    if !valid {
        return Err(bad("Select a message in this conversation."));
    }
    Ok(())
}
fn create_thread(c: &Connection, a: &auth::Actor, v: &Value, now: &str) -> ApiResult<i64> {
    let recipients = v["recipients"]
        .as_array()
        .filter(|people| (1..=30).contains(&people.len()))
        .ok_or_else(|| bad("Choose 1 to 30 co-workers."))?;
    let title = optional(v, "title")?;
    let direct = recipients.len() == 1;
    if direct != title.is_empty() || title.len() > 120 || title.chars().any(char::is_control) {
        return Err(bad("Use a short group name for multiple recipients only."));
    }
    let staff = team::directory(c)?;
    let mut ids = BTreeSet::from([a.id]);
    for person in recipients {
        let id = integer(person, "id")?;
        if !ids.insert(id) {
            return Err(bad("Choose each recipient once, excluding yourself."));
        }
        if !staff
            .iter()
            .any(|p| p == person && p["role"] != "read_only")
        {
            return Err(conflict("The team changed. Review the recipients again."));
        }
    }
    if direct {
        let other = integer(&recipients[0], "id")?;
        let old = c
            .query_row(
                "SELECT t.id FROM chat_members m
   JOIN chat_threads t ON t.id=m.thread_id AND t.title=''
   JOIN chat_members p ON p.thread_id=t.id AND p.staff_id=? AND p.retired=0
   WHERE m.staff_id=? AND m.retired=0 LIMIT 1",
                params![other, a.id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if let Some(id) = old {
            return Ok(id);
        }
    }
    c.execute(
        "INSERT INTO chat_threads(title,created_at,creator_id) VALUES(?,?,?)",
        params![title, now, a.id],
    )?;
    let id = c.last_insert_rowid();
    for person in staff
        .iter()
        .filter(|p| p["id"].as_i64().is_some_and(|i| ids.contains(&i)))
    {
        c.execute(
            "INSERT INTO chat_members(thread_id,staff_id,name,role) VALUES(?,?,?,?)",
            params![
                id,
                integer(person, "id")?,
                text(person, "name")?,
                text(person, "role")?
            ],
        )?;
    }
    Ok(id)
}
async fn send(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    let new = v["thread_id"].is_null();
    if new {
        object(&v, &["recipients", "title", "body", "request_id"])?
    } else {
        object(&v, &["thread_id", "body", "reply_id", "request_id"])?
    }
    let key = text(&v, "request_id")?;
    if !(16..=128).contains(&key.len()) {
        return Err(bad("Missing message identifier."));
    }
    let body = text(&v, "body")?;
    if body.chars().count() > 2000
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err(bad("Write a message of up to 2,000 characters."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = actor(&tx)?;
    auth::permissions::office_message(&tx, &a)?;
    let fingerprint = sha256_hex(&v.to_string());
    let old = tx
        .query_row(
            "SELECT thread_id,id,fingerprint FROM chat_messages WHERE staff_id=? AND request_id=?",
            params![a.id, key],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    if let Some((thread, id, hash)) = old {
        member(&tx, &a, thread)?;
        if fingerprint != hash {
            return Err(conflict("This reference already sent another message."));
        }
        return Ok((StatusCode::OK, Json(json!({"thread_id":thread,"id":id}))));
    }
    let now = Utc::now().to_rfc3339();
    let thread = if new {
        create_thread(&tx, &a, &v, &now)?
    } else {
        integer(&v, "thread_id")?
    };
    member(&tx, &a, thread)?;
    let archived: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_members WHERE thread_id=? AND retired=1)",
        [thread],
        |r| r.get(0),
    )?;
    if archived {
        return Err(conflict(
            "This staff group changed. Start a new conversation.",
        ));
    }
    let reply = if v["reply_id"].is_null() {
        None
    } else {
        let id = integer(&v, "reply_id")?;
        verify_reference(&tx, thread, id)?;
        Some(id)
    };
    tx.execute("INSERT INTO chat_messages(thread_id,staff_id,name,sent_at,body,reply_id,request_id,fingerprint) VALUES(?,?,?,?,?,?,?,?)",
  params![thread,a.id,a.name,now,body,reply,key,fingerprint])?;
    let id = tx.last_insert_rowid();
    audit(&tx, "send", "chat_messages", id)?;
    tx.commit()?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"thread_id":thread,"id":id})),
    ))
}
async fn mark(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["thread_id", "through", "action"])?;
    let id = integer(&v, "thread_id")?;
    let at = integer(&v, "through")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let actor = actor(&tx)?;
    member(&tx, &actor, id)?;
    verify_reference(&tx, id, at)?;
    let mode = text(&v, "action")?;
    match mode {
        "read" => {
            tx.execute("UPDATE chat_members SET through_id=MAX(through_id,?) WHERE thread_id=? AND staff_id=?",params![at,id,actor.id])?;
        }
        "archive" | "restore" => {
            let last: i64 = tx.query_row(
                "SELECT max(id) FROM chat_messages WHERE thread_id=?",
                [id],
                |r| r.get(0),
            )?;
            if last != at {
                return Err(conflict(
                    "New messages arrived. Review the latest entry first.",
                ));
            }
            let archive = if mode == "archive" { at } else { 0 };
            tx.execute("UPDATE chat_members SET archive_id=?,through_id=MAX(through_id,?) WHERE thread_id=? AND staff_id=?",params![archive,at,id,actor.id])?;
        }
        _ => return Err(bad("Choose read, archive or restore.")),
    }
    let through: i64 = tx.query_row(
        "SELECT through_id FROM chat_members WHERE thread_id=? AND staff_id=?",
        params![id, actor.id],
        |r| r.get(0),
    )?;
    tx.commit()?;
    Ok(Json(json!({"thread_id":id,"through":through})))
}
