//! Patient-portal conversations. Replies are linked explicitly. A shared
//! subject or a matching chart alone never joins two conversations.
use super::*;
use workflow::{create, object, on_patient, signed_attempt};

pub(super) mod routing;
pub(crate) const EVENT: &str = "mail_events";
pub(super) const RECORDS: &[&str] = &[EVENT, routing::ROUTE];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/mailbox.js",
            asset("text/javascript", include_str!("../static/mailbox.js")),
        )
        .route(
            "/mailbox.css",
            asset("text/css", include_str!("../static/mailbox.css")),
        )
        .route("/api/mailbox/status", post(status))
        .merge(routing::routes())
}
fn root(m: &Value) -> i64 {
    m["thread_id"]
        .as_i64()
        .or_else(|| m["id"].as_i64())
        .unwrap_or(0)
}
fn messages(c: &Connection, pid: i64) -> ApiResult<Vec<Value>> {
    Ok(list(c, "communications")?
        .into_iter()
        .filter(|r| r["channel"] == "portal" && r["patient_id"] == pid)
        .collect())
}
fn key(pid: i64, id: i64) -> String {
    sha256_hex(&format!("portal/{pid}/{id}"))
}
fn stale() -> ApiError {
    conflict("This conversation changed. Refresh and review the latest message.")
}
struct Thread {
    root: i64,
    latest: Value,
    task: Option<Value>,
}
fn thread(c: &Connection, pid: i64, selector: &Value, patient: bool) -> ApiResult<Thread> {
    let records = messages(c, pid)?;
    let parent = records
        .iter()
        .find(|m| {
            if patient {
                m["id"]
                    .as_i64()
                    .is_some_and(|id| selector.as_str() == Some(key(pid, id).as_str()))
            } else {
                selector == &m["id"]
            }
        })
        .ok_or_else(stale)?;
    let root = root(parent);
    let current = records
        .iter()
        .rev()
        .find(|m| self::root(m) == root)
        .ok_or_else(stale)?;
    if current["id"] != parent["id"] {
        return Err(stale());
    }
    let task = records
        .iter()
        .rev()
        .filter(|m| self::root(m) == root && m["direction"] == "inbound")
        .find_map(|m| m["task_id"].as_i64())
        .or(routing::linked(c, pid, root)?)
        .map(|id| on_patient(c, pid, "tasks", id))
        .transpose()?;
    Ok(Thread {
        root,
        latest: current.clone(),
        task,
    })
}
pub(crate) fn view(c: &Connection, pid: i64) -> ApiResult<Vec<Value>> {
    let seen = list(c, EVENT)?
        .into_iter()
        .filter(|e| e["patient_id"] == pid && e["action"] == "patient_seen")
        .filter_map(|r| Some((r["thread_id"].as_i64()?, r["message_id"].as_i64()?)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut rows = vec![];
    for m in messages(c, pid)? {
        let id = integer(&m, "id")?;
        let thread = root(&m);
        rows.push(
            json!({"key":key(pid,id),"thread":key(pid,thread),"direction":m["direction"],
      "subject":m["subject"],"body":m["body"],"created_at":m["created_at"],
      "read":m["direction"]!="outbound"||seen.get(&thread).is_some_and(|last|*last>=id)}),
        );
    }
    Ok(rows)
}
fn marker(c: &Connection, pid: i64, thread: &Thread, action: &str) -> ApiResult<Value> {
    let actor = auth::actor_snapshot();
    let last = list(c, EVENT)?.into_iter().rev().find(|r| {
        r["patient_id"] == pid
            && r["thread_id"] == thread.root
            && r["recorded_by"]["id"] == actor.as_ref().unwrap_or(&Value::Null)["id"]
            && matches!(
                r["action"].as_str(),
                Some("patient_seen" | "read" | "unread")
            )
    });
    if let Some(prev) = last
        && prev["message_id"] == thread.latest["id"]
        && prev["action"] == action
    {
        return Ok(prev);
    }
    create(
        c,
        EVENT,
        json!({"patient_id":pid,"thread_id":thread.root,"message_id":thread.latest["id"],"action":action}),
    )
}
pub(crate) fn patient_seen(c: &Connection, pid: i64, v: &Value) -> ApiResult<()> {
    object(v, &["action", "latest"])?;
    let thread = thread(c, pid, &v["latest"], true)?;
    marker(c, pid, &thread, "patient_seen")?;
    Ok(())
}
async fn status(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "latest_id", "action"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let thread = thread(&tx, pid, &v["latest_id"], false)?;
    choice(&v, "action", &["read", "unread"])?;
    let row = marker(&tx, pid, &thread, text(&v, "action")?)?;
    tx.commit()?;
    Ok(Json(row))
}
fn followup(c: &Connection, pid: i64, previous: Option<&Value>, subject: &str) -> ApiResult<i64> {
    let today = Local::now().date_naive();
    let item = if let Some(t) = previous {
        let mut patch = json!({"revision":t["revision"],"status":"open","comment":"New patient reply in the portal."});
        if t["status"] != "open" || date(t, "due_date").map_or(true, |d| d > today) {
            patch["due_date"] = json!(today);
        }
        if let Some(id) = t["assignee"]["id"].as_i64()
            && !team::directory(c)?
                .iter()
                .any(|a| a["id"] == id && a["role"] != "read_only")
        {
            patch["assignee_id"] = Value::Null;
        }
        team::edit_task(c, integer(t, "id")?, patch)?
    } else {
        team::create_task(
            c,
            json!({"patient_id":pid,"title":format!("Portal · {subject}"),"due_date":today,"details":"Review this patient’s portal messages and reply in the portal."}),
        )?
    };
    integer(&item, "id")
}
pub(crate) fn send(c: &Connection, pid: i64, v: &Value, patient: bool) -> ApiResult<Value> {
    if patient {
        object(v, &["action", "subject", "body", "reply_to", "request_id"])?;
    } else {
        object(
            v,
            &[
                "patient_id",
                "subject",
                "body",
                "publish",
                "reply_to",
                "request_id",
            ],
        )?;
        if v["publish"] != true {
            return Err(bad("Confirm that this reply is for the patient"));
        }
    }
    let person = record(c, "patients", pid)?;
    if matches!(
        person["status"].as_str(),
        Some("archived" | "inactive" | "deceased")
    ) {
        return Err(conflict(
            "Review the patient status before posting messages.",
        ));
    }
    let proof = if v.get("request_id").is_some() {
        let (fp, retry) = signed_attempt(
            c,
            "communications",
            &json!({"request_id":v["request_id"],"confirm":true,"patient_id":pid,"message":v,"incoming":patient}),
        )?;
        if let Some(r) = retry {
            return Ok(r);
        }
        Some(fp)
    } else {
        None
    };
    let parent = if let Some(id) = v.get("reply_to") {
        Some(thread(c, pid, id, patient)?)
    } else {
        None
    };
    let subject = if let Some(p) = &parent {
        if v.get("subject").is_some() {
            return Err(bad("Keep the original subject on a reply."));
        }
        text(&p.latest, "subject")?
    } else {
        text(v, "subject")?
    };
    let body = text(v, "body")?;
    if subject.len() > 160 || body.len() > 3000 || subject.chars().any(char::is_control) {
        return Err(bad(
            "Use one subject line up to 160 bytes and a message up to 3,000 bytes.",
        ));
    }
    let mut row = json!({"patient_id":pid,"channel":"portal","direction":if patient{"inbound"}else{"outbound"},
   "subject":subject,"body":body,"delivery":"in_portal","outcome":if patient{"received"}else{"connected"}});
    if let Some(p) = &parent {
        row["thread_id"] = json!(p.root);
        row["reply_to"] = p.latest["id"].clone();
    }
    if patient {
        row["task_id"] = json!(followup(
            c,
            pid,
            parent.as_ref().and_then(|p| p.task.as_ref()),
            subject
        )?);
    }
    if let Some(fp) = proof {
        row["request_id"] = v["request_id"].clone();
        row["fingerprint"] = json!(fp);
    }
    create(c, "communications", row)
}
