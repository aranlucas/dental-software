//! Reviewed form wording is pinned to one template version. Labels may
//! change language, but field identifiers and stored answer values never do.
use super::*;
use workflow::{create, object, on_patient};

pub(super) const KIND: &str = "form_translations";
pub(super) const RECORDS: &[&str] = &[KIND];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/translations.js",
            asset("text/javascript", include_str!("../static/translations.js")),
        )
        .route(
            "/translations.css",
            asset("text/css", include_str!("../static/translations.css")),
        )
        .route("/api/translations/publish", post(publish))
        .route("/api/translations/{id}/retire", post(retire))
        .route("/api/translations/{id}/use", post(change))
}

fn term<'a>(s: &'a Value, limit: usize, label: &str) -> ApiResult<&'a str> {
    s.as_str()
        .filter(|x| {
            x.trim() == *x && !x.is_empty() && x.len() <= limit && !x.chars().any(char::is_control)
        })
        .ok_or_else(|| {
            bad(&format!(
                "Enter {label} in 1–{limit} bytes, without line breaks."
            ))
        })
}
fn validate_copy(version: &Value, v: &Value) -> ApiResult<()> {
    object(v, &["title", "body", "fields"])?;
    term(&v["title"], 200, "a translated title")?;
    let body = v["body"]
        .as_str()
        .ok_or_else(|| bad("Check the translated introduction."))?;
    if body.len() > 20_000
        || body.trim().is_empty() != version["body"].as_str().unwrap_or("").trim().is_empty()
    {
        return Err(bad(
            "Include a translated introduction only when the original has one. The limit is 20,000 bytes.",
        ));
    }
    let questions = version["fields"]
        .as_array()
        .ok_or_else(|| bad("Review this template version."))?;
    let translations = v["fields"]
        .as_array()
        .filter(|a| a.len() == questions.len())
        .ok_or_else(|| bad("Translate each question, in its original order."))?;
    if v.to_string().len() > 96_000 {
        return Err(bad("Use up to 96 KB of translated wording."));
    }
    for (q, t) in questions.iter().zip(translations) {
        object(t, &["key", "label", "options"])?;
        if t["key"] != q["key"] {
            return Err(bad("Check the translated question order."));
        }
        term(&t["label"], 200, "each translated question")?;
        let n = q["options"].as_array().map_or(0, Vec::len);
        let options = t["options"]
            .as_array()
            .filter(|a| a.len() == n)
            .ok_or_else(|| bad("Enter one label for every original answer choice."))?;
        let mut seen = std::collections::HashSet::new();
        for choice in options {
            if !seen.insert(term(choice, 100, "each answer choice")?.to_lowercase()) {
                return Err(bad(
                    "Use a different translated label for each answer choice.",
                ));
            }
        }
    }
    Ok(())
}

fn labels(v: &Value) -> impl Iterator<Item = String> + '_ {
    ["language", "name", "alias"]
        .into_iter()
        .filter_map(|k| v[k].as_str().map(str::to_lowercase))
}
fn same_language(a: &Value, b: &Value) -> bool {
    a["version_id"] == b["version_id"] && a["language"] == b["language"]
}
fn current<'a>(rows: &'a [Value], v: &Value) -> Option<&'a Value> {
    rows.iter().rfind(|x| same_language(x, v))
}
pub(crate) fn active<'a>(rows: &'a [Value], version_id: &Value) -> Vec<&'a Value> {
    let mut versions = std::collections::BTreeMap::new();
    for item in rows.iter().filter(|x| x["version_id"] == *version_id) {
        versions.insert(item["language"].as_str().unwrap_or(""), item);
    }
    versions
        .into_values()
        .filter(|x| x["active"] == true)
        .collect()
}

async fn publish(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "version_id",
            "language",
            "name",
            "alias",
            "last_id",
            "content",
            "request_id",
            "confirm",
        ],
    )?;
    let tag = term(&v["language"], 7, "a language code")?;
    let (base, region) = tag
        .split_once('-')
        .map_or((tag, None), |(b, r)| (b, Some(r)));
    if !(2..=3).contains(&base.len())
        || !base.bytes().all(|c| c.is_ascii_lowercase())
        || region.is_some_and(|r| r.len() != 2 || !r.bytes().all(|c| c.is_ascii_uppercase()))
    {
        return Err(bad(
            "Use two or three lowercase language letters and an optional region, such as es or pt-BR.",
        ));
    }
    term(&v["name"], 60, "the name shown to patients")?;
    term(&v["alias"], 60, "the language name used by staff")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, repeat) = workflow::signed_attempt(&tx, KIND, &v)?;
    if let Some(saved) = repeat {
        return Ok(Json(saved));
    }
    let basis = record(&tx, "form_template_versions", integer(&v, "version_id")?)?;
    let template = record(&tx, "form_templates", integer(&basis, "template_id")?)?;
    if template["active"] != true || template["current_version_id"] != basis["id"] {
        return Err(conflict(
            "Publish wording against the latest active form template.",
        ));
    }
    validate_copy(&basis, &v["content"])?;
    let rows = list(&tx, KIND)?;
    let previous = current(&rows, &v);
    if previous.map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "This translation changed. Review its latest wording.",
        ));
    }
    let enabled = active(&rows, &basis["id"]);
    if enabled.len() >= 16 && previous.is_none_or(|o| o["active"] != true) {
        return Err(bad("Use up to 16 active translations per version."));
    }
    if enabled
        .iter()
        .any(|x| x["language"] != tag && labels(x).any(|label| labels(&v).any(|key| key == label)))
    {
        return Err(conflict(
            "That language name or code already selects other wording for this form.",
        ));
    }
    let revision = previous.and_then(|x| x["edition"].as_i64()).unwrap_or(0) + 1;
    let saved = create(
        &tx,
        KIND,
        json!({"request_id":v["request_id"],"fingerprint":fp,"template_id":template["id"],"version_id":basis["id"],
       "edition":revision,"active":true,"language":tag,"name":v["name"],"alias":v["alias"],"content":v["content"],"last_id":v["last_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}

async fn retire(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["reason", "confirm"])?;
    let reason = term(&v["reason"], 400, "a reason")?;
    if v["confirm"] != true {
        return Err(bad("Confirm retirement of this translation."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let prev = record(&tx, KIND, id)?;
    if prev["active"] != true || current(&list(&tx, KIND)?, &prev).is_none_or(|x| x["id"] != id) {
        return Err(conflict("Only the current translation can be retired."));
    }
    let result = create(
        &tx,
        KIND,
        json!({"template_id":prev["template_id"],"version_id":prev["version_id"],"language":prev["language"],"name":prev["name"],"alias":prev["alias"],"active":false,"edition":prev["edition"],"last_id":id,"reason":reason}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
pub(crate) fn snapshot(x: &Value) -> Value {
    json!({"id":x["id"],"version_id":x["version_id"],"language":x["language"],"name":x["name"],"edition":x["edition"],"content":x["content"]})
}

pub(crate) fn matching<'a>(rows: &'a [Value], version: &Value, choice: &str) -> Option<&'a Value> {
    let language = choice.trim().to_lowercase();
    if language.is_empty() {
        return None;
    }
    active(rows, version)
        .into_iter()
        .find(|x| labels(x).any(|label| label == language))
}
pub(crate) fn preferred(c: &Connection, patient: &Value, form: &mut Value) -> ApiResult<()> {
    let choice = patient["language"].as_str().unwrap_or("");
    if !choice.trim().is_empty()
        && let Some(item) = matching(&list(c, KIND)?, &form["template_snapshot"]["id"], choice)
    {
        form["translation"] = snapshot(item);
    }
    Ok(())
}
pub(crate) fn summary(item: &Value) -> Value {
    json!({"id":item["id"],"name":item["name"],"edition":item["edition"],"language":item["language"],"title":item["content"]["title"]})
}
pub(crate) fn live(rows: &[Value], t: &Value) -> bool {
    current(rows, t).is_some_and(|x| x["active"] == true && snapshot(x) == *t)
}
fn changed() -> ApiError {
    conflict(
        "This language version has changed. Choose current wording and review the answers again.",
    )
}
pub(crate) fn check(c: &Connection, form: &Value) -> ApiResult<()> {
    let Some(t) = form.get("translation") else {
        return Ok(());
    };
    if t["version_id"] != form["template_snapshot"]["id"] {
        return Err(changed());
    }
    if form.get("correction").is_some() {
        let old = on_patient(
            c,
            integer(form, "patient_id")?,
            "patient_forms",
            integer(&form["correction"], "source_id")?,
        )?;
        forms::verify(&old)?;
        if old.get("translation") != Some(t) {
            return Err(changed());
        }
        return Ok(());
    }
    if !live(&list(c, KIND)?, t) {
        return Err(changed());
    }
    Ok(())
}

async fn change(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "revision",
            "translation_id",
            "clear_answers",
            "confirm",
        ],
    )?;
    if v["confirm"] != true || v.get("translation_id").is_none() {
        return Err(bad("Choose and confirm the wording."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut form = on_patient(&tx, integer(&v, "patient_id")?, "patient_forms", id)?;
    workflow::check_revision(&form, &v)?;
    if form["status"] != "draft" || form.get("correction").is_some() {
        return Err(conflict(
            "Only an unsigned original draft can change language.",
        ));
    }
    consents::check(&tx, &form)?;
    if form["translation"]["id"] == v["translation_id"] {
        return Err(bad("Select a different language or newer wording."));
    }
    if (form["answers"] != json!({}) || form.get("prefill").is_some()) && v["clear_answers"] != true
    {
        return Err(bad(
            "Confirm that the draft answers should be cleared before changing the wording.",
        ));
    }
    if v["translation_id"].is_null() {
        form.as_object_mut().unwrap().remove("translation");
    } else {
        let t = record(&tx, KIND, integer(&v, "translation_id")?)?;
        if t["active"] != true || t["version_id"] != form["template_snapshot"]["id"] {
            return Err(changed());
        }
        form["translation"] = snapshot(&t);
        check(&tx, &form)?;
    }
    form["answers"] = json!({});
    form.as_object_mut().unwrap().remove("prefill");
    form["revision"] = json!(integer(&form, "revision")? + 1);
    save(&tx, "patient_forms", id, &form)?;
    audit(&tx, "change_form_language", "patient_forms", id)?;
    tx.commit()?;
    Ok(Json(form))
}
/// Present the wording of a signed answer alongside the value that remains
/// comparable across languages. Never replace the original data for routing.
pub(crate) fn wording(form: &Value, field: &Value) -> Option<Value> {
    let t = form.get("translation")?;
    let key = field["key"].as_str()?;
    let q = t["content"]["fields"]
        .as_array()?
        .iter()
        .find(|q| q["key"] == key)?;
    let mut detail = json!({"label":q["label"]});
    let answer = &form["answers"][key];
    if let Some(i) = field["options"]
        .as_array()
        .and_then(|choices| choices.iter().position(|x| x == answer))
    {
        detail["choice"] = q["options"][i].clone();
    }
    Some(detail)
}
