//! Practice-authored handouts for completed services. A matching code can
//! queue review, but only a signed patient copy can leave the chart.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, create, object, on_patient, optional, transition};
pub(super) const TEMPLATE: &str = "aftercare_templates";
pub(super) const PROMPT: &str = "aftercare_prompts";
pub(super) const LETTER: &str = "aftercare_letters";
pub(super) const RECORDS: &[&str] = &[TEMPLATE, PROMPT, LETTER];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/aftercare.js",
            asset("text/javascript", include_str!("../static/aftercare.js")),
        )
        .route(
            "/aftercare.css",
            asset("text/css", include_str!("../static/aftercare.css")),
        )
        .route("/api/aftercare/templates", post(publish))
        .route("/api/aftercare/dismiss/{id}", post(dismiss))
        .route("/api/aftercare/sign", post(sign))
        .route("/api/aftercare/letters/{id}", post(record_action))
        .route("/api/aftercare/copy/{id}", post(handout))
}
fn latest(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut versions = BTreeMap::new();
    for t in list(c, TEMPLATE)? {
        versions.insert(t["root_id"].as_i64().unwrap_or(integer(&t, "id")?), t);
    }
    Ok(versions)
}
fn checked<'a>(v: &'a Value, key: &str, limit: usize) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.chars().count() > limit
        || s.chars()
            .any(|x| x.is_control() && !(key == "body" && matches!(x, '\r' | '\n' | '\t')))
    {
        return Err(bad(&format!(
            "Review {key} and use up to {limit} characters."
        )));
    }
    Ok(s)
}
fn words(v: &Value) -> ApiResult<Value> {
    Ok(
        json!({"title":checked(v,"title",120)?,"language":checked(v,"language",48)?,"body":checked(v,"body",12000)?}),
    )
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "root_id",
            "prior_id",
            "active",
            "title",
            "language",
            "body",
            "codes",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, TEMPLATE, &v)?;
    if let Some(t) = replay {
        return Ok(Json(t));
    }
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Check template status."))?;
    let catalogue = latest(&tx)?;
    let mut t = words(&v)?;
    let root = if v["root_id"].is_null() {
        None
    } else {
        Some(integer(&v, "root_id")?)
    };
    let revision = if let Some(id) = root {
        let previous = catalogue
            .get(&id)
            .ok_or_else(|| bad("Unknown instruction template."))?;
        if previous["id"] != v["prior_id"] {
            return Err(conflict(
                "This template was updated. Review its newest wording.",
            ));
        }
        integer(previous, "version")? + 1
    } else {
        if !v["prior_id"].is_null() || !active {
            return Err(bad("Start with an active template."));
        }
        1
    };
    let name = text(&t, "title")?.to_lowercase();
    let language = text(&t, "language")?.to_lowercase();
    for (id, other) in &catalogue {
        if active
            && Some(*id) != root
            && other["active"] == true
            && text(other, "title")?.to_lowercase() == name
            && text(other, "language")?.to_lowercase() == language
        {
            return Err(conflict(
                "A current template already uses this title and language.",
            ));
        }
    }
    let mut codes = BTreeSet::new();
    for value in v["codes"]
        .as_array()
        .filter(|a| a.len() <= 75)
        .ok_or_else(|| bad("Map up to 75 procedure codes."))?
    {
        let k = value.as_str().unwrap_or("").trim().to_uppercase();
        if k.is_empty()
            || k.len() > 40
            || k.chars().any(|x| x.is_control() || x == ',')
            || !codes.insert(k)
        {
            return Err(bad("Use unique procedure codes of up to 40 characters."));
        }
    }
    t["codes"] = json!(codes);
    t["active"] = json!(active);
    t["version"] = json!(revision);
    t["root_id"] = json!(root);
    t["prior_id"] = v["prior_id"].clone();
    t["request_id"] = v["request_id"].clone();
    t["fingerprint"] = json!(fingerprint);
    let saved = create(&tx, TEMPLATE, t)?;
    tx.commit()?;
    Ok(Json(saved))
}

pub(super) fn completed(c: &Connection, p: &Value) -> ApiResult<()> {
    let Some(code) = p["code"].as_str().map(|s| s.trim().to_uppercase()) else {
        return Ok(());
    };
    for (root, t) in latest(c)? {
        if t["active"] != true
            || !t["codes"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == &code))
        {
            continue;
        }
        create(
            c,
            PROMPT,
            json!({"patient_id":p["patient_id"],"procedure_id":p["id"],"root_id":root,"template_id":t["id"],
          "service_date":service(p)?,"code":p["code"],"status":"pending","events":[]}),
        )?;
    }
    Ok(())
}
fn service(p: &Value) -> ApiResult<NaiveDate> {
    p["completed_at"]
        .as_str()
        .and_then(clinical_history::clinical_day)
        .filter(|_| p["status"] == "completed")
        .ok_or_else(|| bad("Choose a completed service."))
}
async fn dismiss(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision", "note", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the dismissal."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = on_patient(&tx, integer(&v, "patient_id")?, PROMPT, id)?;
    check_revision(&item, &v)?;
    if item["status"] != "pending" {
        return Err(conflict("This review is already closed."));
    }
    transition(
        &tx,
        PROMPT,
        &mut item,
        json!({"status":"dismissed","note":checked(&v,"note",500)?}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
fn current(c: &Connection, id: i64) -> ApiResult<Value> {
    latest(c)?
        .into_values()
        .find(|x| x["id"] == id && x["active"] == true)
        .ok_or_else(|| {
            conflict(
                "This instruction template changed or was retired. Review the current version.",
            )
        })
}

fn clinical_context(c: &Connection, v: &Value, pid: i64) -> ApiResult<Vec<Value>> {
    let entries = v["procedure_ids"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 50)
        .ok_or_else(|| bad("Choose 1 to 50 completed procedures."))?;
    let mut lines = Vec::new();
    let mut used = BTreeSet::new();
    let day = workflow::past_day(v, "service_date")?;
    for id in entries {
        let key = id
            .as_i64()
            .filter(|id| used.insert(*id))
            .ok_or_else(|| bad("Choose each procedure once."))?;
        let p = on_patient(c, pid, "procedures", key)?;
        if service(&p)? != day {
            return Err(bad("Select procedures completed on the same date."));
        }
        lines.push(json!({"procedure_id":key,"code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"]}));
    }
    Ok(lines)
}
fn reviews(c: &Connection, pid: i64, v: &Value, t: &Value) -> ApiResult<Vec<Value>> {
    let ids = v["prompt_ids"]
        .as_array()
        .filter(|a| a.len() <= 50)
        .ok_or_else(|| bad("Choose up to 50 review items."))?;
    let mut selected = vec![];
    let mut used = BTreeSet::new();
    for id in ids {
        let id = id
            .as_i64()
            .filter(|id| used.insert(*id))
            .ok_or_else(|| bad("Select each review once."))?;
        let q = on_patient(c, pid, PROMPT, id)?;
        if q["status"] != "pending"
            || t.is_null()
            || q["root_id"] != t["root_id"].as_i64().unwrap_or(integer(t, "id")?)
            || !v["procedure_ids"]
                .as_array()
                .is_some_and(|a| a.contains(&q["procedure_id"]))
        {
            return Err(conflict(
                "Review the pending procedures and selected template.",
            ));
        }
        selected.push(q);
    }
    Ok(selected)
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "patient_name",
            "service_date",
            "procedure_ids",
            "template_id",
            "prompt_ids",
            "title",
            "language",
            "body",
            "previous_id",
            "previous_revision",
            "reason",
            "follow_up",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, LETTER, &v)?;
    if let Some(saved) = replay {
        return Ok(Json(saved));
    }
    let pid = integer(&v, "patient_id")?;
    let patient = record(&tx, "patients", pid)?;
    if patient["name"] != v["patient_name"] {
        return Err(conflict("The patient name changed. Review this chart."));
    }
    let template = if v["template_id"].is_null() {
        Value::Null
    } else {
        current(&tx, integer(&v, "template_id")?)?
    };
    let services = clinical_context(&tx, &v, pid)?;
    let prompts = reviews(&tx, pid, &v, &template)?;
    let mut letter = words(&v)?;
    let follow_up = optional(&v, "follow_up")?;
    if !follow_up.is_empty() && canonical_day(follow_up)? < workflow::past_day(&v, "service_date")?
    {
        return Err(bad("Choose a follow-up on or after the visit."));
    }
    letter["follow_up"] = json!(follow_up);
    let mut prior = None;
    if !v["previous_id"].is_null() {
        let p = on_patient(&tx, pid, LETTER, integer(&v, "previous_id")?)?;
        if p["revision"] != v["previous_revision"]
            || p["status"] != "signed"
            || p["procedure_ids"] != v["procedure_ids"]
            || !prompts.is_empty()
            || !template.is_null()
        {
            return Err(conflict(
                "Correct only the current instructions for these services.",
            ));
        }
        letter["reason"] = json!(checked(&v, "reason", 500)?);
        prior = Some(p);
    } else if !v["previous_revision"].is_null() || !optional(&v, "reason")?.is_empty() {
        return Err(bad(
            "Choose the original instructions before correcting them.",
        ));
    }
    for k in [
        "patient_id",
        "patient_name",
        "service_date",
        "procedure_ids",
        "template_id",
        "prompt_ids",
        "previous_id",
        "request_id",
    ] {
        letter[k] = v[k].clone()
    }
    letter["services"] = json!(services);
    letter["status"] = json!("signed");
    letter["events"] = json!([]);
    letter["fingerprint"] = json!(fingerprint);
    letter["provider"] = auth::actor_snapshot()
        .ok_or_else(|| bad("Sign in before signing instructions."))?["name"]
        .clone();
    let saved = create(&tx, LETTER, letter)?;
    if let Some(mut old) = prior {
        old["replacement_id"] = saved["id"].clone();
        transition(
            &tx,
            LETTER,
            &mut old,
            json!({"status":"superseded","action":"corrected","note":saved["reason"],"replacement_id":saved["id"]}),
        )?;
    }
    for mut prompt in prompts {
        prompt["letter_id"] = saved["id"].clone();
        transition(
            &tx,
            PROMPT,
            &mut prompt,
            json!({"status":"completed","letter_id":saved["id"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(saved))
}
async fn record_action(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision", "action", "note", "confirm"])?;
    if !matches!(
        v["action"].as_str(),
        Some("handed" | "withdrawn" | "followed")
    ) {
        return Err(bad("Choose a valid instruction update."));
    }
    if v["confirm"] != true {
        return Err(bad("Confirm the selected handout."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut s = on_patient(&tx, integer(&v, "patient_id")?, LETTER, id)?;
    check_revision(&s, &v)?;
    if s["status"] != "signed" {
        return Err(conflict("These instructions are no longer current."));
    }
    if v["action"] == "followed" {
        if optional(&s, "follow_up")?.is_empty() || !s["followed_at"].is_null() {
            return Err(conflict("No open follow-up remains on this handout."));
        }
        s["followed_at"] = json!(Utc::now().to_rfc3339());
    }
    if v["action"] == "handed" {
        s["handed_at"] = json!(Utc::now().to_rfc3339());
    }
    let target = if v["action"] == "withdrawn" {
        "withdrawn"
    } else {
        "signed"
    };
    transition(
        &tx,
        LETTER,
        &mut s,
        json!({"status":target,"action":v["action"],"note":checked(&v,"note",500)?}),
    )?;
    tx.commit()?;
    Ok(Json(s))
}
/// Handouts are never implicitly disclosed by another invitation. Each pass binds
/// the selected signed versions. A replacement needs its own fresh release.
pub(super) fn release(c: &Connection, pid: i64, ids: &[Value]) -> ApiResult<Value> {
    let mut seen = BTreeSet::new();
    let mut copies = vec![];
    for value in ids {
        let id = value
            .as_i64()
            .filter(|id| seen.insert(*id))
            .ok_or_else(|| bad("Choose each handout once."))?;
        let item = on_patient(c, pid, LETTER, id)?;
        verify_copy(c, pid, &item)?;
        copies.push(json!({"id":id,"fingerprint":item["fingerprint"]}));
        audit(c, "aftercare_released", LETTER, id)?;
    }
    Ok(json!(copies))
}
fn verify_copy(c: &Connection, pid: i64, item: &Value) -> ApiResult<()> {
    if item["status"] != "signed" || item["patient_name"] != record(c, "patients", pid)?["name"] {
        return Err(conflict(
            "Check the current signature and patient name before sharing instructions.",
        ));
    }
    Ok(())
}
fn public(item: &Value) -> Value {
    json!({"id":item["id"],"service_date":item["service_date"],"language":item["language"],
        "title":item["title"],"body":item["body"],"provider":item["provider"],"acknowledged_at":item["acknowledged_at"]})
}
pub(super) fn view(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    let mut result = Vec::new();
    for release in scope.as_array().into_iter().flatten() {
        let item = on_patient(c, pid, LETTER, integer(release, "id")?)?;
        if item["fingerprint"] == release["fingerprint"] && verify_copy(c, pid, &item).is_ok() {
            result.push(public(&item));
        }
    }
    Ok(json!(result))
}
pub(super) fn acknowledge(c: &Connection, pid: i64, scope: &Value, v: &Value) -> ApiResult<()> {
    object(v, &["action", "id", "received"])?;
    let id = integer(v, "id")?;
    if v["received"] != true {
        return Err(bad("Confirm receipt of the instructions."));
    }
    if !view(c, pid, scope)?
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x["id"] == id))
    {
        return Err(conflict(
            "These instructions are unavailable. Request a current copy.",
        ));
    }
    let mut item = on_patient(c, pid, LETTER, id)?;
    if item["acknowledged_at"].is_null() {
        item["acknowledged_at"] = json!(Utc::now().to_rfc3339());
        transition(
            c,
            LETTER,
            &mut item,
            json!({"status":"signed","action":"acknowledged"}),
        )?;
    }
    Ok(())
}

async fn handout(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision"])?;
    let pid = integer(&v, "patient_id")?;
    let c = lock(&db)?;
    let s = on_patient(&c, pid, LETTER, id)?;
    check_revision(&s, &v)?;
    verify_copy(&c, pid, &s)?;
    auth::permissions::guard(&c, LETTER, Some(id), &s)?;
    audit(&c, "aftercare_copy", LETTER, id)?;
    let mut copy = public(&s);
    copy["patient_name"] = s["patient_name"].clone();
    copy["created_at"] = s["created_at"].clone();
    Ok(Json(copy))
}
