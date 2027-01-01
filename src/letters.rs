//! Reviewed practice correspondence for fictional patients. A saved copy is
//! immutable and separate from the later staff-recorded act of delivery.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, signed_attempt};
mod delivery;
mod merge;
pub(crate) use merge::campaign_text;
mod word;
pub(crate) const TEMPLATE: &str = "letter_templates";
pub(crate) const LETTER: &str = "patient_letters";
pub(crate) const RELEASE: &str = "letter_releases";
pub(crate) const RUN: &str = "letter_batches";
pub(crate) const EVENT: &str = "letter_actions";
pub(super) const RECORDS: &[&str] = &[TEMPLATE, LETTER, RUN, EVENT, RELEASE];
pub(super) const GLOBAL: &[&str] = &[TEMPLATE, RUN, RELEASE];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/letters.js",
            asset("text/javascript", include_str!("../static/letters.js")),
        )
        .route(
            "/letters.css",
            asset("text/css", include_str!("../static/letters.css")),
        )
        .route("/api/letters/templates", post(publish))
        .route("/api/letters/preview", post(preview))
        .route("/api/letters/prepare", post(prepare))
        .merge(delivery::routes())
        .merge(word::routes())
}
fn value<'a>(v: &'a Value, key: &str, max: usize, multiline: bool) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.chars().count() > max
        || s.chars()
            .any(|ch| ch.is_control() && (!multiline || !matches!(ch, '\r' | '\n' | '\t')))
    {
        return Err(bad(&format!(
            "Use up to {max} printable characters in {key}."
        )));
    }
    Ok(s)
}
fn text_fields(v: &Value) -> ApiResult<()> {
    let subject = value(v, "subject", 160, false)?;
    let body = value(v, "body", 6400, true)?;
    merge::expand(subject, &Value::Null)?;
    merge::expand(body, &Value::Null)?;
    Ok(())
}
fn family(v: &Value) -> &Value {
    if v["family_id"].is_i64() {
        &v["family_id"]
    } else {
        &v["id"]
    }
}
fn catalog(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut latest = BTreeMap::new();
    for row in list(c, TEMPLATE)? {
        let key = family(&row)
            .as_i64()
            .ok_or_else(|| bad("Missing template identifier."))?;
        latest.insert(key, row);
    }
    Ok(latest)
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
            "previous_id",
            "name",
            "subject",
            "body",
            "purpose",
            "active",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, TEMPLATE, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let latest = catalog(&tx)?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose published or archived."))?;
    let next = if v["previous_id"].is_null() {
        if !active {
            return Err(bad("Publish the template before archiving it."));
        }
        (Value::Null, 1)
    } else {
        let id = integer(&v, "previous_id")?;
        let old = latest
            .values()
            .find(|t| t["id"] == id)
            .ok_or_else(|| conflict("This letter template has changed. Refresh before editing."))?;
        if !active
            && (old["active"] != true
                || ["name", "subject", "body", "purpose"]
                    .iter()
                    .any(|k| old[*k] != v[*k]))
        {
            return Err(bad("Archive the unchanged, current version."));
        }
        (family(old).clone(), integer(old, "version")? + 1)
    };
    let name = value(&v, "name", 100, false)?;
    if active
        && latest.values().any(|row| {
            row["active"] == true
                && family(row) != &next.0
                && row["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase() == name.to_lowercase())
        })
    {
        return Err(conflict(
            "An active letter template already uses this name.",
        ));
    }
    choice(
        &v,
        "purpose",
        &["general", "appointment", "recall", "treatment"],
    )?;
    text_fields(&v)?;
    let row = create(
        &tx,
        TEMPLATE,
        json!({"name":name,"subject":text(&v,"subject")?,"body":text(&v,"body")?,"purpose":v["purpose"],"previous_id":v["previous_id"],
    "family_id":next.0,"version":next.1,"active":active,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
fn input(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["template_id", "subject", "body", "method", "purpose"])?;
    choice(v, "method", &["hand", "mail"])?;
    choice(
        v,
        "purpose",
        &["general", "appointment", "recall", "treatment"],
    )?;
    text_fields(v)?;
    let template = if v["template_id"].is_null() {
        Value::Null
    } else {
        let id = integer(v, "template_id")?;
        let t = catalog(c)?
            .into_values()
            .find(|r| r["id"] == id && r["active"] == true)
            .ok_or_else(|| conflict("Refresh the current letter template."))?;
        if t["purpose"] != v["purpose"] {
            return Err(bad("Keep the purpose of the selected template."));
        }
        json!({"id":t["id"],"name":t["name"],"version":t["version"],"edited":v["subject"]!=t["subject"]||v["body"]!=t["body"]})
    };
    Ok(
        json!({"template":template,"purpose":v["purpose"],"method":v["method"],"subject":text(v,"subject")?,"body":text(v,"body")?}),
    )
}
fn recipients(v: &Value, method: &Value) -> ApiResult<Vec<i64>> {
    let rows = v["patient_ids"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 50)
        .ok_or_else(|| bad("Select 1–50 charts for the letter run."))?;
    if method == "hand" && rows.len() != 1 {
        return Err(bad(
            "Prepare a hand-delivered letter for one patient at a time.",
        ));
    }
    let mut seen = BTreeSet::new();
    rows.iter()
        .map(|entry| {
            entry
                .as_i64()
                .filter(|id| *id > 0 && seen.insert(*id))
                .ok_or_else(|| bad("Choose each chart once."))
        })
        .collect()
}
fn review(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["draft", "patient_ids"])?;
    let draft = input(c, &v["draft"])?;
    let ids = recipients(v, &draft["method"])?;
    let ctx = merge::Context::load(c)?;
    let author = auth::actor_snapshot().ok_or_else(|| bad("Staff sign-in is required."))?;
    let mut ready = Vec::new();
    let mut blocked = Vec::new();
    for id in ids {
        let patient = record(c, "patients", id)?;
        match ctx.copy(&patient, &draft, &author, Local::now().date_naive()) {
            Ok(mut copy) => {
                copy["digest"] = json!(sha256_hex(&json!([&draft, &copy]).to_string()));
                ready.push(copy);
            }
            Err(e) if e.0 == StatusCode::CONFLICT => {
                blocked.push(json!({"patient_id":id,"name":patient["name"],"reason":e.1}))
            }
            Err(e) => return Err(e),
        }
    }
    Ok(json!({"ready":ready,"blocked":blocked,"template":draft["template"]}))
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let r = review(&c, &v)?;
    audit(&c, "preview_letters", LETTER, 0)?;
    Ok(Json(r))
}
async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["query", "selected", "confirm", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, RUN, &v)?;
    if let Some(run) = prior {
        return Ok(Json(run));
    }
    let report = review(&tx, &v["query"])?;
    let checked = v["selected"]
        .as_array()
        .filter(|s| !s.is_empty() && s.len() <= 50)
        .ok_or_else(|| bad("Select at least one reviewed letter."))?;
    let mut seen = BTreeSet::new();
    let closed = delivery::finished(&tx)?;
    let open = list(&tx, LETTER)?
        .into_iter()
        .filter(|l| l["id"].as_i64().is_some_and(|i| !closed.contains(&i)))
        .collect::<Vec<_>>();
    let mut letters = Vec::new();
    for s in checked {
        object(s, &["patient_id", "digest"])?;
        if !seen.insert(integer(s, "patient_id")?) {
            return Err(bad("Review each patient only once."));
        }
        let copy=report["ready"].as_array().into_iter().flatten().find(|r|r["patient_id"]==s["patient_id"]&&r["digest"]==s["digest"]).ok_or_else(||conflict("The letter, contact permission, destination or appointment changed. Preview again."))?;
        if open.iter().any(|old| {
            ["patient_id", "method", "subject", "body", "address"]
                .iter()
                .all(|key| old["copy"][*key] == copy[*key])
        }) {
            return Err(conflict(
                "A matching copy is already prepared. Check the correspondence history.",
            ));
        }
        letters.push(copy);
    }
    let run = create(
        &tx,
        RUN,
        json!({"count":letters.len(),"method":v["query"]["draft"]["method"],"template":report["template"],"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    for copy in letters {
        create(
            &tx,
            LETTER,
            json!({"batch_id":run["id"],"patient_id":copy["patient_id"],"copy":copy,"draft":v["query"]["draft"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(run))
}
