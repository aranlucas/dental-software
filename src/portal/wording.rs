//! Allow only current staff-approved wording already available when the
//! personal pass was issued. Store IDs in TEMP and fetch text on demand.
use super::*;

pub(super) fn release(rows: &[Value], f: &Value) -> Value {
    json!(
        translations::active(rows, &f["template_snapshot"]["id"])
            .into_iter()
            .map(|t| &t["id"])
            .collect::<Vec<_>>()
    )
}
fn eligible(c: &Connection, s: &Session, f: &Value) -> ApiResult<Vec<Value>> {
    let key = integer(f, "id")?.to_string();
    let Some(ids) = s.scope["form_languages"][key].as_array() else {
        return Ok(Vec::new());
    };
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = list(c, translations::KIND)?;
    Ok(translations::active(&rows, &f["template_snapshot"]["id"])
        .into_iter()
        .filter(|x| ids.contains(&x["id"]))
        .map(translations::snapshot)
        .collect())
}

fn changed() -> ApiError {
    conflict(
        "This form or language changed. Refresh your forms or ask the practice for a new pass.",
    )
}

pub(super) fn apply(c: &Connection, s: &Session, f: &mut Value, v: &Value) -> ApiResult<()> {
    let choices = eligible(c, s, f)?;
    match v.get("translation_id") {
        None if choices.is_empty() && f.get("translation").is_none() => Ok(()),
        None => Err(bad("Review the language for this form.")),
        Some(Value::Null) => {
            f.as_object_mut().ok_or_else(changed)?.remove("translation");
            Ok(())
        }
        Some(id) => {
            f["translation"] = choices
                .into_iter()
                .find(|t| t["id"] == *id)
                .ok_or_else(changed)?;
            Ok(())
        }
    }
}
pub(super) fn document(f: &Value) -> ApiResult<Value> {
    let original = &f["template_snapshot"];
    let mut fields = forms::conditions::public_fields(original)?;
    let mut result = json!({"id":f["id"],"title":original["title"],"body":original["body"]});
    if let Some(w) = f.get("translation") {
        let text = &w["content"];
        for (i, q) in fields.iter_mut().enumerate() {
            let item = &text["fields"][i];
            if q["key"] != item["key"] {
                return Err(changed());
            }
            q["label"] = item["label"].clone();
            if q["type"] == "select" {
                q["option_labels"] = item["options"].clone();
            }
        }
        result["translation_id"] = w["id"].clone();
        result["language"] = w["language"].clone();
        result["language_name"] = w["name"].clone();
        result["title"] = text["title"].clone();
        result["body"] = text["body"].clone();
    }
    result["fields"] = json!(fields);
    Ok(result)
}
pub(super) fn summary(c: &Connection, s: &Session, f: &Value) -> ApiResult<Value> {
    let mut doc = document(f)?;
    let choices = eligible(c, s, f)?;
    if !choices.is_empty() {
        doc["translations"]=json!(choices.iter().map(|r|json!({"id":r["id"],"name":r["name"],"language":r["language"],"title":r["content"]["title"]})).collect::<Vec<_>>());
        doc["original_title"] = f["template_snapshot"]["title"].clone();
        doc["translation_id"] = f["translation"]["id"].clone();
    }
    doc["prior_available"] = json!(prefill::available(c, s, f));
    doc["consent"] = consents::patient_copy(f);
    Ok(doc)
}
pub(super) fn open(c: &Connection, s: &Session, v: &Value) -> ApiResult<Value> {
    object(v, &["action", "id", "translation_id"])?;
    let id = integer(v, "id")?;
    let revision = s.scope["forms"]
        .get(id.to_string())
        .ok_or_else(|| bad("This form was not released to you."))?;
    let mut f = released_form(c, s.id(), id)?;
    if *revision != f["revision"] {
        return Err(changed());
    }
    apply(c, s, &mut f, v)?;
    let mut result = document(&f)?;
    result["translation_id"] = f["translation"]["id"].clone();
    Ok(result)
}
