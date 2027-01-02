//! Personal triage has separate history. Reading does not change the task's
//! revision or mark it seen for another assignee or list subscriber.
use super::*;

pub(crate) fn mine(c: &Connection, a: &auth::Actor) -> ApiResult<Value> {
    let mut stmt=c.prepare("SELECT data FROM records WHERE kind=?1 AND json_extract(data,'$.recorded_by.id')=?2 ORDER BY id")?;
    let stream = stmt.query_map(params![PRIVATE, a.id], |r| r.get::<_, String>(0))?;
    let mut lists = BTreeSet::new();
    let mut watches = BTreeSet::new();
    let mut seen = BTreeMap::new();
    let mut last = Value::Null;
    for row in stream {
        let v: Value =
            serde_json::from_str(&row?).map_err(|_| bad("Invalid saved task setting."))?;
        last = v["id"].clone();
        let action = text(&v, "action")?;
        if let Some(id) = v["list_id"].as_i64() {
            if action == "subscribe" {
                lists.insert(id);
            } else {
                lists.remove(&id);
            }
            continue;
        }
        for t in v["tasks"]
            .as_array()
            .ok_or_else(|| bad("Invalid saved task selection."))?
        {
            let id = integer(t, "id")?;
            match action {
                "read" => {
                    seen.insert(id, integer(t, "revision")?);
                }
                "unread" => {
                    seen.remove(&id);
                }
                "watch" => {
                    watches.insert(id);
                }
                "unwatch" => {
                    watches.remove(&id);
                }
                _ => return Err(bad("Unknown saved task setting.")),
            }
        }
    }
    Ok(json!({"previous_id":last,"seen":seen,"subscriptions":lists,"watching":watches}))
}

pub(super) async fn mark(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let user = auth::current_actor().ok_or_else(|| bad("Sign in first."))?;
    let act = v["action"]
        .as_str()
        .ok_or_else(|| bad("Choose a personal task action."))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = signed_attempt(&tx, PRIVATE, &v)?;
    if let Some(r) = replay {
        return Ok(Json(json!({"id":r["id"]})));
    }
    let stored = mine(&tx, &user)?;
    if stored["previous_id"] != v["previous_id"] {
        return Err(conflict(
            "Your task preferences changed. Refresh before continuing.",
        ));
    }
    let mut item = json!({"action":act,"request_id":v["request_id"],"fingerprint":fingerprint});
    match act {
        "subscribe" | "unsubscribe" => {
            object(
                &v,
                &[
                    "action",
                    "previous_id",
                    "list_id",
                    "revision",
                    "request_id",
                    "confirm",
                ],
            )?;
            let id = integer(&v, "list_id")?;
            let r = record(&tx, LIST, id)?;
            check_revision(&r, &v)?;
            if act == "subscribe" && r["status"] != "active" {
                return Err(conflict("Restore the list before subscribing."));
            }
            if stored["subscriptions"]
                .as_array()
                .is_some_and(|ids| ids.contains(&v["list_id"]))
                == (act == "subscribe")
            {
                return Err(conflict("Your subscription already has this setting."));
            }
            item["list_id"] = json!(id);
            item["list_revision"] = v["revision"].clone();
        }
        "read" | "unread" | "watch" | "unwatch" => {
            object(
                &v,
                &["action", "previous_id", "tasks", "request_id", "confirm"],
            )?;
            tasks(&tx, &v)?;
            item["tasks"] = v["tasks"].clone();
        }
        _ => return Err(bad("Choose a personal task action.")),
    }
    let r = create(&tx, PRIVATE, item)?;
    tx.commit()?;
    Ok(Json(json!({"id":r["id"]})))
}
