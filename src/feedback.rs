//! Voluntary feedback stays separate from clinical records. A survey pass
//! cannot open the patient portal or any other visit.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, optional, signed_attempt};
pub(crate) mod access;
mod answer;
pub(crate) mod invitations;
mod review;
pub(crate) const EDITION: &str = "survey_versions";
pub(crate) const RESPONSE: &str = "visit_feedback";
pub(crate) const SUMMARY: &str = "unlinked_feedback";
pub(crate) const RECORDS: &[&str] = &[
    EDITION,
    RESPONSE,
    SUMMARY,
    invitations::POLICY,
    invitations::OFFER,
    invitations::CHOICE,
    invitations::DECISION,
    review::EVENT,
    review::RELEASE,
];
pub(crate) const GLOBAL: &[&str] = &[EDITION, SUMMARY, invitations::POLICY, review::RELEASE];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(review::routes())
        .merge(invitations::routes())
        .route(
            "/feedback.js",
            asset("text/javascript", include_str!("../static/feedback.js")),
        )
        .route(
            "/feedback.css",
            asset("text/css", include_str!("../static/feedback.css")),
        )
        .route(
            "/survey.html",
            get(|| async { Html(include_str!("../static/survey.html")) }),
        )
        .route(
            "/survey.js",
            asset("text/javascript", include_str!("../static/survey.js")),
        )
        .route(
            "/survey-model.js",
            asset("text/javascript", include_str!("../static/survey-model.js")),
        )
        .route("/api/feedback/edition", post(edition))
        .route("/api/feedback/work", get(access::work))
        .route("/api/feedback/issue", post(access::issue))
        .route("/api/feedback/end", post(access::end))
        .route(access::PUBLIC[0], post(access::enter))
        .route(access::PUBLIC[1], post(access::respond))
}

fn root(r: &Value) -> i64 {
    r["survey_id"]
        .as_i64()
        .unwrap_or_else(|| r["id"].as_i64().unwrap_or_default())
}
fn latest(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    Ok(list(c, EDITION)?
        .into_iter()
        .map(|r| (root(&r), r))
        .collect())
}
fn line(s: &str, max: usize) -> ApiResult<&str> {
    if s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(bad(&format!("Enter one line up to {max} characters.")));
    }
    Ok(s)
}
fn labels(v: &Value) -> ApiResult<Vec<&str>> {
    let options = v
        .as_array()
        .filter(|a| (2..=8).contains(&a.len()))
        .ok_or_else(|| bad("Offer two to eight distinct choices."))?;
    let mut distinct = BTreeSet::new();
    let mut choices = vec![];
    for item in options {
        let s = line(item.as_str().unwrap_or_default().trim(), 100)?;
        if s.is_empty() || !distinct.insert(s.to_lowercase()) {
            return Err(bad("Enter distinct nonempty choices."));
        }
        choices.push(s);
    }
    Ok(choices)
}
fn questions(v: &Value, unlinked: bool) -> ApiResult<Vec<Value>> {
    let items = v
        .as_array()
        .filter(|a| (1..=15).contains(&a.len()))
        .ok_or_else(|| bad("Use 1 to 15 questions."))?;
    let mut prompts = BTreeSet::new();
    let mut score = false;
    let mut rows = vec![];
    for item in items {
        object(item, &["prompt", "kind", "required", "options"])?;
        let label = line(text(item, "prompt")?, 300)?;
        if !prompts.insert(label.to_lowercase()) {
            return Err(bad("Give each question its own wording."));
        }
        let required = item["required"]
            .as_bool()
            .ok_or_else(|| bad("Specify whether each question is required."))?;
        let kind = text(item, "kind")?;
        let mut entry = json!({"prompt":label,"required":required,"kind":kind});
        if kind == "choice" || kind == "multiple" {
            entry["options"] = json!(labels(&item["options"])?);
        } else if !item["options"].is_null() {
            return Err(bad("Only selection questions can have options."));
        }
        match kind {
            "choice" | "multiple" | "yes_no" | "rating" => (),
            "recommend" if !score => score = true,
            "recommend" => return Err(bad("Use one recommendation score per survey.")),
            "comment" if !unlinked => (),
            "comment" => return Err(bad("Unlinked forms cannot accept identifying free text.")),
            _ => return Err(bad("Choose a supported question type.")),
        }
        rows.push(entry);
    }
    Ok(rows)
}

async fn edition(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "last_id",
            "name",
            "intro",
            "mode",
            "questions",
            "status",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, EDITION, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let current = latest(&tx)?;
    let parent = if v["last_id"].is_null() {
        None
    } else {
        Some(
            current
                .values()
                .find(|r| r["id"] == v["last_id"])
                .ok_or_else(|| conflict("This survey has a newer version."))?,
        )
    };
    choice(&v, "mode", &["visit", "unlinked"])?;
    choice(&v, "status", &["draft", "published", "retired"])?;
    let name = line(text(&v, "name")?, 100)?;
    let intro = optional(&v, "intro")?;
    if intro.chars().count() > 1200 {
        return Err(bad("Keep the introduction under 1,200 characters."));
    }
    let entries = questions(&v["questions"], v["mode"] == "unlinked")?;
    let key = parent.map(root);
    if current.iter().any(|(id, other)| {
        Some(*id) != key
            && other["name"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
    }) {
        return Err(conflict("Another survey already has this name."));
    }
    if parent.is_some_and(|old| old["mode"] != v["mode"]) {
        return Err(bad(
            "Make a separate survey to change how responses are stored.",
        ));
    }
    if v["status"] == "draft" && parent.is_some_and(|r| r["status"] != "draft") {
        return Err(bad("Duplicate the survey to start a separate draft."));
    }
    if v["status"] == "retired"
        && !parent.is_some_and(|r| {
            r["status"] != "retired"
                && r["name"] == name
                && r["intro"] == intro
                && r["questions"] == json!(entries)
        })
    {
        return Err(bad("Retire the current edition without editing it."));
    }
    let result = create(
        &tx,
        EDITION,
        json!({"survey_id":key,"number":parent.and_then(|r|r["number"].as_i64()).unwrap_or_default()+1,
  "name":name,"mode":v["mode"],"intro":intro,"questions":entries,"status":v["status"],"supersedes":v["last_id"],
  "note":text(&v,"note")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    access::retire(&tx, &v["last_id"])?;
    tx.commit()?;
    Ok(Json(result))
}
