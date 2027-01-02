//! Shared filing and appointment links for administrative tasks. A staff member's
//! subscriptions and read markers are projected only to that member.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, create, object, on_patient, optional, signed_attempt, transition};
mod personal;
pub(crate) mod routines;
pub(crate) const ROUTINE: &str = "task_routines";
pub(super) use personal::mine;
pub(super) const PRIVATE: &str = "task_inbox_updates";
pub(crate) const LIST: &str = "task_lists";
pub(crate) const RECORDS: &[&str] = &[LIST, ROUTINE];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(routines::routes())
        .route("/api/tasklists/list", post(update))
        .route("/api/tasklists/mark", post(personal::mark))
        .route("/api/tasklists/move", post(move_to))
        .route(
            "/tasklists.js",
            asset("text/javascript", include_str!("../static/tasklists.js")),
        )
        .route(
            "/tasklists.css",
            asset("text/css", include_str!("../static/tasklists.css")),
        )
}
fn short<'a>(v: &'a Value, k: &str, size: usize, required: bool) -> ApiResult<&'a str> {
    let s = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if s.chars().count() > size || s.contains(char::is_control) {
        return Err(bad(&format!(
            "Check {k} (single line, up to {size} characters)."
        )));
    }
    Ok(s)
}
type Lists = BTreeMap<i64, Value>;
fn directory(c: &Connection) -> ApiResult<Lists> {
    list(c, LIST)?
        .into_iter()
        .map(|r| Ok((integer(&r, "id")?, r)))
        .collect()
}
fn path(dir: &Lists, mut id: Option<i64>) -> ApiResult<Value> {
    let mut ids = vec![];
    while let Some(key) = id {
        if ids.len() == 4 {
            return Err(bad(
                "Use at most four levels. A list cannot be inside itself or one of its children.",
            ));
        }
        let row = dir
            .get(&key)
            .filter(|r| r["status"] == "active")
            .ok_or_else(|| {
                conflict("Refresh the task list directory and choose an active list.")
            })?;
        ids.push(json!([row["id"], row["revision"]]));
        id = row["parent_id"].as_i64();
    }
    Ok(json!(ids))
}
fn selected(dir: &Lists, v: &Value) -> ApiResult<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    object(v, &["id", "path"])?;
    let id = integer(v, "id")?;
    if path(dir, Some(id))? != v["path"] {
        return Err(conflict(
            "The task list changed. Review its current location first.",
        ));
    }
    Ok(json!(id))
}
fn before(v: &Value) -> Value {
    json!({"status":v["status"],"name":v["name"],"purpose":v["purpose"],"parent_id":v["parent_id"]})
}
async fn update(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["id", "revision", "name", "purpose", "parent", "action"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut dir = directory(&tx)?;
    let id = if v["id"].is_null() {
        0
    } else {
        integer(&v, "id")?
    };
    let old = if id == 0 && v["id"].is_null() {
        if !v["revision"].is_null() {
            return Err(bad("New lists have no previous revision."));
        }
        Value::Null
    } else {
        let r = dir
            .get(&id)
            .ok_or_else(|| conflict("Choose a current task list."))?;
        check_revision(r, &v)?;
        r.clone()
    };
    let archive = match v["action"].as_str() {
        Some("save") if old.is_null() || old["status"] == "active" => false,
        Some("restore") if old["status"] == "archived" => false,
        Some("archive") if old["status"] == "active" => true,
        _ => return Err(bad("Choose a current directory action.")),
    };
    let mut item = old.clone();
    let status = if archive { "archived" } else { "active" };
    if archive {
        if ["name", "purpose", "parent"]
            .iter()
            .any(|k| !v[*k].is_null())
        {
            return Err(bad("Archive the current list without editing."));
        }
        if dir
            .values()
            .any(|r| r["status"] == "active" && r["parent_id"] == id)
            || list(&tx, "tasks")?
                .iter()
                .any(|t| t["task_list_id"] == id && t["status"] != "done")
        {
            return Err(conflict(
                "Finish or move open tasks and child lists before archiving.",
            ));
        }
    } else {
        let name = short(&v, "name", 80, true)?;
        let purpose = short(&v, "purpose", 240, false)?;
        let parent_id = selected(&dir, &v["parent"])?;
        if dir.values().any(|r| {
            r["id"] != id
                && r["status"] == "active"
                && r["parent_id"] == parent_id
                && r["name"]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase() == name.to_lowercase())
        }) {
            return Err(conflict(
                "An active list with this name already exists at this level.",
            ));
        }
        item["name"] = json!(name);
        item["purpose"] = json!(purpose);
        item["parent_id"] = parent_id;
    }
    item["status"] = json!(status);
    if before(&old) == before(&item) {
        return Err(bad("Change a list detail first."));
    }
    dir.insert(id, item.clone());
    for (key, entry) in &dir {
        if entry["status"] == "active" {
            path(&dir, Some(*key))?;
        }
    }
    let result = if old.is_null() {
        item["events"] = json!([]);
        create(&tx, LIST, item)?
    } else {
        transition(
            &tx,
            LIST,
            &mut item,
            json!({"status":status,"before":before(&old),"action":v["action"]}),
        )?;
        item
    };
    tx.commit()?;
    Ok(Json(result))
}
fn linked_visit(c: &Connection, item: &Value, v: &Value) -> ApiResult<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    object(v, &["id", "start", "provider", "status"])?;
    let r = on_patient(
        c,
        integer(item, "patient_id")?,
        "appointments",
        integer(v, "id")?,
    )?;
    if !active(&r)
        || ["start", "provider", "status"]
            .iter()
            .any(|k| v[*k] != r[*k])
    {
        return Err(conflict("Select the current visit for this patient."));
    }
    Ok(v.clone())
}
pub(super) fn file(
    c: &Connection,
    task: &mut Value,
    input: &Value,
    prior: &mut Value,
) -> ApiResult<()> {
    if let Some(v) = input.get("task_list") {
        let id = selected(&directory(c)?, v)?;
        if task["task_list_id"] != id {
            prior["task_list_id"] = task["task_list_id"].clone();
            task["task_list_id"] = id;
        }
    }
    if let Some(v) = input.get("appointment") {
        let visit = linked_visit(c, task, v)?;
        if task["appointment"] != visit {
            if !task["preparation"].is_null() {
                return Err(bad("The preparation step already identifies its visit."));
            }
            prior["appointment"] = task["appointment"].clone();
            task["appointment"] = visit;
        }
    }
    if task["status"] == "open"
        && let Some(key) = task["task_list_id"].as_i64()
        && record(c, LIST, key)?["status"] != "active"
    {
        return Err(conflict(
            "Select an active list or remove the archived list before reopening.",
        ));
    }
    Ok(())
}
fn tasks(c: &Connection, v: &Value) -> ApiResult<Vec<Value>> {
    let mut seen = BTreeSet::new();
    let references = v["tasks"]
        .as_array()
        .filter(|r| (1..=100).contains(&r.len()))
        .ok_or_else(|| bad("Select one to 100 tasks."))?;
    references
        .iter()
        .map(|r| {
            object(r, &["id", "revision"])?;
            let id = integer(r, "id")?;
            if !seen.insert(id) {
                return Err(bad("Select each task only once."));
            }
            let mut t = record(c, "tasks", id)?;
            if t.get("revision").is_none() {
                t["revision"] = json!(0);
            }
            check_revision(&t, r)?;
            Ok(t)
        })
        .collect()
}
async fn move_to(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["tasks", "task_list", "comment"])?;
    let dest = v
        .get("task_list")
        .ok_or_else(|| bad("Choose a destination or no list."))?;
    let note = short(&v, "comment", 240, false)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, "tasks", None, &v)?;
    let target = selected(&directory(&tx)?, dest)?;
    let mut ids = vec![];
    for r in tasks(&tx, &v)? {
        if r["task_list_id"] != target {
            let id = integer(&r, "id")?;
            team::edit_task(
                &tx,
                id,
                json!({"revision":r["revision"],"task_list":dest,"comment":note}),
            )?;
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Err(bad("The selected tasks already belong to this list."));
    }
    tx.commit()?;
    Ok(Json(json!({"moved":ids})))
}
