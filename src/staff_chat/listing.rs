use super::*;
use axum::extract::Query;
use serde::Deserialize;
use std::collections::BTreeMap;

fn pulse(c: &Connection, a: &auth::Actor) -> ApiResult<Value> {
    // Index range lookups skip each thread's already-read history. A receipt
    // changes the fingerprint without sending message content or participant
    // identities to a client polling in another part of the app.
    let mut stmt=c.prepare_cached("SELECT m.thread_id,m.through_id,m.archive_id,
  (SELECT max(n.id) FROM chat_messages n WHERE n.thread_id=m.thread_id),
  (SELECT count(*) FROM chat_messages n WHERE n.thread_id=m.thread_id AND n.id>m.through_id AND n.staff_id<>m.staff_id),
  (SELECT sum(p.through_id) FROM chat_members p WHERE p.thread_id=m.thread_id AND p.staff_id<>m.staff_id),
  (SELECT sum(p.retired) FROM chat_members p WHERE p.thread_id=m.thread_id)
 FROM chat_members m WHERE m.staff_id=? AND m.retired=0 ORDER BY m.thread_id")?;
    let mut rev = Vec::new();
    let mut unread = 0;
    let mut rows = stmt.query([a.id])?;
    while let Some(row) = rows.next()? {
        let fields = (0..7)
            .map(|i| row.get::<_, i64>(i))
            .collect::<Result<Vec<_>, _>>()?;
        unread += fields[4];
        rev.push(fields);
    }
    Ok(json!({"unread":unread,"token":sha256_hex(&json!(rev).to_string())}))
}
pub(super) async fn signal(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let a = actor(&c)?;
    Ok(Json(pulse(&c, &a)?))
}

fn roster(c: &Connection) -> ApiResult<Vec<Value>> {
    let now = Utc::now().timestamp();
    let seen = c
        .prepare_cached(
            "SELECT DISTINCT staff_id FROM sessions WHERE last_active>? AND expires_at>?",
        )?
        .query_map(params![now - 120, now], |r| r.get(0))?
        .collect::<Result<BTreeSet<i64>, _>>()?;
    Ok(team::directory(c)?
        .into_iter()
        .filter(|p| p["role"] != "read_only")
        .map(|mut p| {
            p["recent"] = json!(p["id"].as_i64().is_some_and(|id| seen.contains(&id)));
            p
        })
        .collect())
}

pub(super) async fn inbox(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let a = actor(&c)?;
    let enabled = auth::permissions::office_message(&c, &a).is_ok();
    let mut people: BTreeMap<i64, Vec<Value>> = BTreeMap::new();
    let mut stmt=c.prepare_cached("SELECT p.thread_id,p.staff_id,p.name,p.role,p.through_id,p.retired,s.display_name
    FROM chat_members m JOIN chat_members p ON p.thread_id=m.thread_id JOIN staff s ON s.id=p.staff_id
    WHERE m.staff_id=? AND m.retired=0 ORDER BY p.thread_id,p.staff_id")?;
    let mut rows = stmt.query([a.id])?;
    while let Some(r) = rows.next()? {
        let retired: bool = r.get(5)?;
        people.entry(r.get(0)?).or_default().push(json!({"id":r.get::<_,i64>(1)?,"name":r.get::<_,String>(if retired{2}else{6})?,"role":r.get::<_,String>(3)?,
   "seen":r.get::<_,i64>(4)?,"retired":retired}));
    }
    let mut stmt=c.prepare_cached("SELECT t.id,t.title,t.creator_id,m.through_id,m.archive_id,l.id,l.sent_at,l.staff_id,
   (SELECT count(*) FROM chat_messages e WHERE e.thread_id=t.id AND e.id>m.through_id AND e.staff_id<>m.staff_id)
   FROM chat_members m JOIN chat_threads t ON t.id=m.thread_id
   JOIN chat_messages l ON l.id=(SELECT max(e.id) FROM chat_messages e WHERE e.thread_id=t.id)
   WHERE m.staff_id=? AND m.retired=0 ORDER BY l.id DESC")?;
    let threads=stmt.query_map([a.id],|r|{
   let id:i64=r.get(0)?;
   let latest:i64=r.get(5)?;
   let members=people.remove(&id).unwrap_or_default();
   Ok(json!({"id":id,"title":r.get::<_,String>(1)?,"creator_id":r.get::<_,i64>(2)?,"seen":r.get::<_,i64>(3)?,"archived":r.get::<_,i64>(4)?==latest,
    "latest":latest,"sent_at":r.get::<_,String>(6)?,"sender_id":r.get::<_,i64>(7)?,"unread":r.get::<_,i64>(8)?,
    "closed":members.iter().any(|p|p["retired"]==true),"members":members}))
 })?.collect::<Result<Vec<_>,_>>()?;
    Ok(Json(
        json!({"signal":pulse(&c,&a)?,"threads":threads,"roster":roster(&c)?,"can_send":enabled}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    before: Option<i64>,
}
pub(super) async fn history(
    State(db): State<Db>,
    Path(id): Path<i64>,
    Query(q): Query<History>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let a = actor(&c)?;
    member(&c, &a, id)?;
    if let Some(at) = q.before {
        verify_reference(&c, id, at)?
    }
    let mut stmt = c.prepare_cached(
        "SELECT n.id,n.sent_at,n.staff_id,n.name,n.body,n.reply_id,p.name,p.body
 FROM chat_messages n LEFT JOIN chat_messages p ON p.thread_id=n.thread_id AND p.id=n.reply_id
 WHERE n.thread_id=? AND n.id<? ORDER BY n.id DESC LIMIT 51",
    )?;
    let mut entries=stmt.query_map(params![id,q.before.unwrap_or(i64::MAX)],|r|{
   let reply=r.get::<_,Option<i64>>(5)?;
   let quote=if let Some(id)=reply{json!({"id":id,"name":r.get::<_,String>(6)?,"text":r.get::<_,String>(7)?.chars().take(120).collect::<String>()})}else{Value::Null};
   Ok(json!({"id":r.get::<_,i64>(0)?,"sent_at":r.get::<_,String>(1)?,"author_id":r.get::<_,i64>(2)?,"name":r.get::<_,String>(3)?,"body":r.get::<_,String>(4)?,"quote":quote}))
 })?.collect::<Result<Vec<_>,_>>()?;
    let earlier = entries.len() > 50;
    entries.truncate(50);
    entries.reverse();
    audit(&c, "view", "chat_threads", id)?;
    Ok(Json(
        json!({"thread_id":id,"entries":entries,"earlier":earlier}),
    ))
}
