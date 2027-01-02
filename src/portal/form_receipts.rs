//! Keep a short-lived reference in the pass that actually submitted the
//! answers. A released draft alone never grants access to its signed copy.
use super::*;

pub(super) fn matches_patient(patient: &Value, form: &Value) -> bool {
    form["patient_snapshot"]
        == json!({"id":patient["id"],"name":patient["name"],"dob":patient["dob"]})
}

pub(super) fn remember(c: &Connection, s: &mut Session, id: i64) -> ApiResult<()> {
    let pid = s.id();
    let f = workflow::on_patient(c, pid, "patient_forms", id)?;
    forms::verify(&f)?;
    s.scope["signed_forms"][id.to_string()] =
        json!({"revision":f["revision"],"digest":f["sha256"]});
    if c.execute(
        "UPDATE temp.patient_access SET scope=? WHERE patient_id=? AND active=1",
        params![s.scope.to_string(), pid],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}

fn permitted(s: &Session, f: &Value) -> bool {
    let Some(id) = f["id"].as_i64() else {
        return false;
    };
    let Some(version) = s.scope["signed_forms"].get(id.to_string()) else {
        return false;
    };
    f["patient_id"] == s.id()
        && f["status"] == "final"
        && matches_patient(&s.patient, f)
        && f["captured_actor"]["role"] == "patient_portal"
        && version["revision"] == f["revision"]
        && version["digest"].is_string()
        && version["digest"] == f["sha256"]
        && f.get("correction").is_none()
}

pub(super) fn available(c: &Connection, s: &Session) -> ApiResult<Vec<Value>> {
    if s.scope["signed_forms"]
        .as_object()
        .is_none_or(|x| x.is_empty())
    {
        return Ok(vec![]);
    }
    let mut result = vec![];
    for (key, _) in s.scope["signed_forms"].as_object().ok_or_else(invalid)? {
        let id = key.parse().map_err(|_| invalid())?;
        let f = workflow::on_patient(c, s.id(), "patient_forms", id)?;
        if permitted(s, &f)
            && !consents::signatures::withdrawn(c, &f)?
            && !corrected(c, s.id(), id)?
            && forms::verify(&f).is_ok()
        {
            let mut entry = json!({"id":id,"title":f["template_snapshot"]["title"],"signed_at":f["finalized_at"]});
            if let Some(t) = f.get("translation") {
                entry["language"] = t["language"].clone();
                entry["title"] = t["content"]["title"].clone();
            }
            result.push(entry);
        }
    }
    Ok(result)
}
fn corrected(c: &Connection, pid: i64, id: i64) -> ApiResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE kind='patient_forms' AND json_extract(data,'$.patient_id')=? AND json_extract(data,'$.correction.source_id')=?)",params![pid,id],|r|r.get(0))?)
}

pub(super) fn open(c: &Connection, s: &Session, v: &Value) -> ApiResult<Value> {
    object(v, &["action", "id"])?;
    let printing = v["action"] == "print_form";
    let id = integer(v, "id")?;
    if s.scope["signed_forms"].get(id.to_string()).is_none()
        || printing && s.scope["allow_form_print"] != true
    {
        return Err(bad("This pass does not include that request."));
    }
    let f = workflow::on_patient(c, s.id(), "patient_forms", id)?;
    if !permitted(s, &f) || consents::signatures::withdrawn(c, &f)? || corrected(c, s.id(), id)? {
        return Err(conflict(
            "This form changed. Check with the practice for a current copy.",
        ));
    }
    forms::verify(&f)?;
    audit(
        c,
        if printing {
            "portal_form_print"
        } else {
            "portal_form_open"
        },
        "patient_forms",
        id,
    )?;
    let t = &f["template_snapshot"];
    let visible = forms::conditions::visible(t, &f["answers"])?;
    let doc = wording::document(&f)?;
    let answers = doc["fields"]
        .as_array()
        .ok_or_else(|| bad("Check the form version."))?
        .iter()
        .filter(|field| field["key"].as_str().is_some_and(|k| visible.contains(k)))
        .map(|field| {
            let key = field["key"].as_str().unwrap_or_default();
            let stored = &f["answers"][key];
            let display = field["options"]
                .as_array()
                .and_then(|values| values.iter().position(|value| value == stored))
                .and_then(|index| field["option_labels"].get(index))
                .unwrap_or(stored);
            json!({"label":field["label"],"value":display})
        })
        .collect::<Vec<_>>();
    let mut result = json!({"id":id,"consent":consents::patient_copy(&f),"patient":f["patient_snapshot"]["name"],"title":doc["title"],"body":doc["body"],"version":t["version"],"answers":answers,"signature":f["signature"],"signed_at":f["finalized_at"],"allow_print":s.scope["allow_form_print"]==true});
    if let Some(copy) = f.get("translation") {
        result["language"] = copy["language"].clone();
        result["language_name"] = copy["name"].clone();
    }
    Ok(result)
}
