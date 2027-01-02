//! Revisioned names for observations. A label has no assigned diagnosis,
//! severity, disposition or recommendation.
use super::*;
fn index(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, TERM)?
        .into_iter()
        .map(|row| Ok((row["term_id"].as_i64().unwrap_or(integer(&row, "id")?), row)))
        .collect()
}
pub(super) async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    object(
        &v,
        &[
            "previous_id",
            "action",
            "name",
            "description",
            "group",
            "reason",
            "request_id",
            "confirm",
        ],
    )?;
    let (fp, prior) = signed_attempt(&tx, TERM, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let versions = index(&tx)?;
    let previous = if !v["previous_id"].is_null() {
        Some(
            versions
                .iter()
                .find(|(_, r)| r["id"] == v["previous_id"])
                .ok_or_else(|| conflict("The term changed. Refresh and review the active list."))?,
        )
    } else {
        None
    };
    let (name, description, group, active) = match v["action"].as_str() {
        Some("save") => {
            if previous.is_some_and(|(_, r)| r["active"] != true) {
                return Err(conflict("Restore the term before editing it."));
            }
            let group = text(&v, "group")?;
            if !matches!(group, "appearance" | "anatomy" | "symptom" | "other") {
                return Err(bad("Choose a group for the term."));
            }
            (
                input(&v, "name", 100, true)?,
                input(&v, "description", 500, false)?,
                group,
                true,
            )
        }
        Some("archive" | "restore") => {
            let (_, old) = previous.ok_or_else(|| bad("Choose a term to archive or restore."))?;
            let restore = v["action"] == "restore";
            if old["active"] == restore {
                return Err(conflict("This term is already in that state."));
            }
            (
                text(old, "name")?,
                optional(old, "description")?,
                text(old, "group")?,
                restore,
            )
        }
        _ => return Err(bad("Choose whether to save, archive or restore a term.")),
    };
    let key = previous.map(|(id, _)| *id);
    if active
        && versions.iter().any(|(id, r)| {
            Some(*id) != key
                && r["active"] == true
                && r["name"]
                    .as_str()
                    .is_some_and(|a| a.to_lowercase() == name.to_lowercase())
        })
    {
        return Err(conflict("An active term already has this name."));
    }
    let entry = create(
        &tx,
        TERM,
        json!({"name":name,"description":description,"group":group,"term_id":key,"previous_id":v["previous_id"],"action":v["action"],"active":active,"reason":input(&v,"reason",500,key.is_some())?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(entry))
}
pub(super) fn available(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    index(c)?
        .into_values()
        .filter(|r| r["active"] == true)
        .map(|r| Ok((integer(&r, "id")?, r)))
        .collect()
}
