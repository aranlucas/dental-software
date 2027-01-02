//! A practice maintains its own prompts. Answers are free text, never
//! inferred or interpreted as clearance. An empty version turns prompts off.
use super::*;
pub(in crate::surgery) const QUESTIONS: &str = "surgery_question_versions";
pub(super) fn routes() -> Router<Db> {
    Router::new().route("/api/surgery/questions", post(publish))
}
fn current(c: &Connection) -> ApiResult<Option<Value>> {
    Ok(list(c, QUESTIONS)?.pop())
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
            "questions",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, QUESTIONS, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let old = current(&tx)?;
    if old.as_ref().map_or(&Value::Null, |r| &r["id"]) != &v["previous_id"] {
        return Err(conflict(
            "The practice questions changed. Review the latest version.",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut prompts = vec![];
    for row in v["questions"]
        .as_array()
        .filter(|a| a.len() <= 15)
        .ok_or_else(|| bad("Enter up to 15 questions."))?
    {
        let prompt = row
            .as_str()
            .map(str::trim)
            .filter(|s| {
                !s.is_empty() && s.chars().count() <= 200 && !s.chars().any(char::is_control)
            })
            .ok_or_else(|| bad("Use one line of up to 200 characters per question."))?;
        if !seen.insert(prompt.to_lowercase()) {
            return Err(bad("Remove repeated questions."));
        }
        prompts.push(prompt);
    }
    if old.as_ref().map_or(json!([]), |p| p["questions"].clone()) == json!(prompts) {
        return Err(bad(
            "Change the list of questions before publishing a version.",
        ));
    }
    let version = old.map_or(0, |r| r["version"].as_i64().unwrap_or_default()) + 1;
    let saved = create(
        &tx,
        QUESTIONS,
        json!({"version":version,"questions":prompts,"previous_id":v["previous_id"],"reason":input(&v,"reason",600,version>1)?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(super) fn replies(c: &Connection, v: &Value) -> ApiResult<Value> {
    let latest = current(c)?;
    let id = latest.as_ref().map_or(&Value::Null, |r| &r["id"]);
    if id != &v["question_id"] {
        return Err(conflict(
            "Practice questions changed. Review and respond to the latest version.",
        ));
    }
    let Some(version) = latest else {
        if !v["answers"].is_null() && v["answers"] != json!([]) {
            return Err(bad("No practice questions are active."));
        }
        return Ok(Value::Null);
    };
    let prompts = version["questions"]
        .as_array()
        .ok_or_else(|| conflict("Review the practice questions."))?;
    let replies = v["answers"]
        .as_array()
        .filter(|a| a.len() == prompts.len())
        .ok_or_else(|| bad("Respond to each practice question."))?;
    let mut answers = vec![];
    for (q, r) in prompts.iter().zip(replies) {
        object(r, &["question", "response"])?;
        if q != &r["question"] {
            return Err(conflict("Review the wording of the practice questions."));
        }
        answers.push(json!({"question":q,"response":input(r,"response",500,true)?}));
    }
    Ok(json!({"version_id":version["id"],"version":version["version"],"answers":answers}))
}
