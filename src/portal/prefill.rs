//! An optional, field-specific grant for a blank form on a personal pass.
//! Only identifiers, a reviewed digest and the permitted keys enter TEMP storage.
use super::*;
use forms::prefill::{proposed, selected};

fn changed() -> ApiError {
    conflict(
        "The earlier intake changed. Start without previous answers or ask the practice for a new pass.",
    )
}

pub(super) fn release(
    c: &Connection,
    pid: i64,
    forms: &serde_json::Map<String, Value>,
    v: &Value,
) -> ApiResult<Value> {
    let mut grants = json!({});
    let Some(value) = v.get("intake_prefills") else {
        return Ok(grants);
    };
    let offered = value
        .as_array()
        .filter(|a| a.len() <= 20)
        .ok_or_else(|| bad("Release previous answers for up to twenty intake forms."))?;
    for choice in offered {
        object(choice, &["form_id", "digest", "fields", "confirm"])?;
        let id = integer(choice, "form_id")?;
        let key = id.to_string();
        if choice["confirm"] != true || !forms.contains_key(&key) || grants.get(&key).is_some() {
            return Err(bad(
                "Review the selected answers once for each assigned intake.",
            ));
        }
        let f = released_form(c, pid, id)?;
        let doc = proposed(c, &f)?.ok_or_else(changed)?;
        selected(&f, &doc, choice)?;
        grants[key] = json!({"fields":choice["fields"],"digest":doc["digest"]});
        audit(c, "release_prior_answers", "patient_forms", id)?;
    }
    Ok(grants)
}

fn current(c: &Connection, s: &Session, f: &Value) -> ApiResult<(Value, Value)> {
    let id = integer(f, "id")?.to_string();
    let grant = s.scope["intake_prefills"]
        .get(&id)
        .ok_or_else(|| bad("This pass does not include prior answers for this form."))?;
    if f["patient_id"] != s.id() || s.scope["forms"][&id] != f["revision"] {
        return Err(changed());
    }
    let doc = proposed(c, f)?.ok_or_else(changed)?;
    let answers = selected(f, &doc, grant).map_err(|_| changed())?;
    Ok((doc, answers))
}

pub(super) fn available(c: &Connection, s: &Session, f: &Value) -> bool {
    s.scope["intake_prefills"]
        .get(f["id"].to_string())
        .is_some()
        && current(c, s, f).is_ok()
}

pub(super) fn review(c: &Connection, s: &mut Session, v: &Value) -> ApiResult<Value> {
    object(v, &["action", "id"])?;
    let id = integer(v, "id")?;
    let key = id.to_string();
    if s.scope["intake_prefills"].get(&key).is_none() {
        return Err(bad("This pass does not include that request."));
    }
    let f = released_form(c, s.id(), id)?;
    let (doc, answers) = current(c, s, &f)?;
    let items = doc["items"]
        .as_array()
        .ok_or_else(changed)?
        .iter()
        .filter(|q| q["key"].as_str().is_some_and(|k| answers.get(k).is_some()))
        .cloned()
        .collect::<Vec<_>>();
    s.scope["intake_prefills"][key]["reviewed_at"] = json!(Utc::now().to_rfc3339());
    if c.execute(
        "UPDATE temp.patient_access SET scope=? WHERE patient_id=? AND active=1",
        params![s.scope.to_string(), s.id()],
    )? != 1
    {
        return Err(invalid());
    }
    audit(c, "portal_review_prior", "patient_forms", id)?;
    Ok(json!({"id":id,"signed_at":doc["signed_at"],"items":items}))
}

pub(super) fn apply(c: &Connection, s: &Session, f: &mut Value, v: &Value) -> ApiResult<()> {
    let Some(fields) = v.get("prior_fields") else {
        return Ok(());
    };
    let (doc, allowed) = current(c, s, f)?;
    let grant = &s.scope["intake_prefills"][f["id"].to_string()];
    if !grant["reviewed_at"].is_string() {
        return Err(bad("Review the previous answers first."));
    }
    if fields.as_array().is_none_or(|a| {
        a.iter()
            .any(|k| k.as_str().is_none_or(|key| allowed.get(key).is_none()))
    }) {
        return Err(bad("Choose only the answers shared with this pass."));
    }
    selected(f, &doc, &json!({"digest":grant["digest"],"fields":fields}))?;
    f["prefill"] = json!({"source_id":doc["source_id"],"source_signed_at":doc["signed_at"],
       "fields":fields,"reviewed_at":grant["reviewed_at"],"applied_at":Utc::now().to_rfc3339(),"applied_by":auth::actor_snapshot(),"via":"portal"});
    Ok(())
}
