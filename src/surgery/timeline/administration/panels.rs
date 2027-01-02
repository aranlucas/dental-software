//! Practice-wide shortcuts for recording. Panels hold identifying fields
//! and units only. Each administration still needs a new amount and signature.
use super::*;
pub(in crate::surgery) const PANEL: &str = "surgery_panel_versions";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/surgery/panels", post(publish))
        .route(
            "/surgery-panels.js",
            asset(
                "text/javascript",
                include_str!("../../../../static/surgery-panels.js"),
            ),
        )
}
fn current(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, PANEL)?
        .into_iter()
        .map(|p| Ok((p["panel_id"].as_i64().unwrap_or(integer(&p, "id")?), p)))
        .collect()
}
fn fields(v: &Value) -> ApiResult<Vec<Value>> {
    let values = v["rows"]
        .as_array()
        .filter(|a| (1..=32).contains(&a.len()))
        .ok_or_else(|| bad("Add between 1 and 32 agents."))?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for r in values {
        object(r, &["name", "category", "formulation", "unit", "route"])?;
        let normalized = definition(r)?;
        if !seen.insert(normalized.to_string().to_lowercase()) {
            return Err(bad("Remove duplicate entries in the panel."));
        }
        rows.push(normalized);
    }
    Ok(rows)
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let publish = v["action"] == "publish";
    let mut keys = vec!["action", "previous_id", "reason", "confirm", "request_id"];
    if publish {
        keys.extend(["title", "rows"]);
    }
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, PANEL, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let latest = current(&tx)?;
    let old = if v["previous_id"].is_null() {
        if !publish {
            return Err(bad("Choose an existing panel."));
        }
        None
    } else {
        Some(
            latest
                .values()
                .find(|r| r["id"] == v["previous_id"])
                .ok_or_else(|| conflict("Panel changed. Review its current version."))?,
        )
    };
    let key = old
        .map(|p| integer(p, "id").map(|id| p["panel_id"].as_i64().unwrap_or(id)))
        .transpose()?;
    let active = old.is_some_and(|p| p["active"] == true);
    let (title, rows, active) = if publish {
        if old.is_some() && !active {
            return Err(conflict("Restore the panel before revising its entries."));
        }
        (
            label(&v, "title", 120, true)?.to_owned(),
            json!(fields(&v)?),
            true,
        )
    } else {
        let old = old.ok_or_else(|| bad("Choose a panel to change."))?;
        if !(v["action"] == "retire" && active || v["action"] == "restore" && !active) {
            return Err(bad("Choose retire or restore for the current panel."));
        }
        (text(old, "title")?.to_owned(), old["rows"].clone(), !active)
    };
    if active
        && latest.iter().any(|(id, r)| {
            Some(*id) != key
                && r["active"] == true
                && r["title"]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase() == title.to_lowercase())
        })
    {
        return Err(conflict("An active panel already uses this name."));
    }
    let revision = old.and_then(|p| p["version"].as_i64()).unwrap_or(0) + 1;
    let row = create(
        &tx,
        PANEL,
        json!({"title":title,"rows":rows,"panel_id":key,"previous_id":v["previous_id"],"version":revision,
 "reason":input(&v,"reason",1000,old.is_some())?,"action":v["action"],"active":active,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
pub(super) fn selected(c: &Connection, v: &Value, agent: &Value) -> ApiResult<Value> {
    if v["panel"].is_null() {
        return Ok(Value::Null);
    }
    if !v["supersedes_id"].is_null() || !v["repeat_id"].is_null() {
        return Err(bad("Select a panel for a new entry only."));
    }
    let p = &v["panel"];
    object(p, &["version_id", "position"])?;
    let id = integer(p, "version_id")?;
    let current = current(c)?;
    let item = current
        .values()
        .find(|r| r["id"] == id && r["active"] == true)
        .ok_or_else(|| conflict("The panel changed. Review the current list and details again."))?;
    let n = integer(p, "position")?;
    if !(1..=32).contains(&n) || item["rows"][(n - 1) as usize] != definition(agent)? {
        return Err(conflict(
            "The recorded details differ from the panel. Review the selected entry.",
        ));
    }
    Ok(json!({"version_id":id,"position":n,"version":item["version"],"title":item["title"]}))
}
