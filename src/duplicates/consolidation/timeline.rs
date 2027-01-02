//! Read-only clinical comparison. Each chart's own copy and print workflows
//! retain their original scope. Never send a combined timeline to a pass.
use super::*;
fn day(v: &Value, key: &str) -> ApiResult<Option<String>> {
    let s = optional(v, key)?;
    if s.is_empty() {
        Ok(None)
    } else {
        Ok(Some(canonical_day(s)?.to_string()))
    }
}
pub(super) async fn read(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["keep_id", "duplicate_id", "from", "through", "offset", "q"],
    )?;
    let keep = integer(&v, "keep_id")?;
    let source = integer(&v, "duplicate_id")?;
    let from = day(&v, "from")?;
    let to = day(&v, "through")?;
    let offset = if v.get("offset").is_some() {
        usize::try_from(integer(&v, "offset")?).map_err(|_| bad("Invalid paging offset."))?
    } else {
        0
    };
    let term = optional(&v, "q")?.to_lowercase();
    if term.len() > 200 {
        return Err(bad("Use up to 200 bytes of search text."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if filed(&tx, source)? != Some(keep) {
        return Err(conflict("Select a current chart link."));
    }
    let mut rows = vec![];
    let mut people = vec![];
    for pid in [keep, source] {
        let p = record(&tx, "patients", pid)?;
        let profile = Profile::from(&p)?;
        people.push(json!({"chart":profile.summary,"alerts":p["medical_alerts"]}));
        for mut entry in clinical_history::copy_events(&tx, pid, from.clone(), to.clone())? {
            if !term.is_empty()
                && !entry["kind"].as_str().unwrap_or("").contains(&term)
                && !entry["record"].to_string().to_lowercase().contains(&term)
            {
                continue;
            }
            entry["chart_id"] = json!(pid);
            rows.push(entry);
        }
        audit(&tx, "linked_history", "patients", pid)?;
    }
    tx.commit()?;
    rows.sort_unstable_by(|a, b| {
        b["date"]
            .as_str()
            .cmp(&a["date"].as_str())
            .then(b["id"].as_i64().cmp(&a["id"].as_i64()))
    });
    let total = rows.len();
    let events = rows.into_iter().skip(offset).take(60).collect::<Vec<_>>();
    Ok(Json(
        json!({"people":people,"total":total,"offset":offset,"events":events}),
    ))
}
