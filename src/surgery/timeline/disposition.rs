//! The clinician records a departure that already occurred. Entries never
//! authorize care, update attendance or automatically share instructions.
use super::*;
pub(in crate::surgery) mod questions;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(questions::routes())
        .route("/api/surgery/disposition", post(sign))
        .route(
            "/surgery-disposition.js",
            asset(
                "text/javascript",
                include_str!("../../../static/surgery-disposition.js"),
            ),
        )
}
pub(in crate::surgery) fn handout(c: &Connection, case: &Value, v: &Value) -> ApiResult<Value> {
    if v["handout_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "handout_id")?;
    let letter = on_patient(c, integer(case, "patient_id")?, aftercare::LETTER, id)?;
    if letter["status"] != "signed"
        || letter["patient_name"] != v["identity"]["name"]
        || letter["service_date"] != case["visit_date"]
    {
        return Err(conflict(
            "Choose current signed instructions for this patient and visit date.",
        ));
    }
    Ok(
        json!({"id":id,"title":letter["title"],"language":letter["language"],"service_date":letter["service_date"],"created_at":letter["created_at"]}),
    )
}
fn departure(c: &Connection, case: &Value, v: &Value) -> ApiResult<Value> {
    let at = text(v, "at")?;
    let when = checked_time(case, at)?;
    let label = match v["outcome"].as_str() {
        Some("discharged") => "Discharged",
        Some("transferred") => "Transferred to another provider",
        Some("left") => "Left before planned departure",
        Some("other") => "Other disposition",
        _ => return Err(bad("Record the clinician's disposition.")),
    };
    let answers = questions::replies(c, v)?;
    let letter = handout(c, case, v)?;
    let mut entry = json!({"action":"disposition","title":label,"at":at,"service_date":when.date(),"outcome":v["outcome"],"questionnaire":answers,"handout":letter,"handout_id":v["handout_id"],"review_id":v["review_id"]});
    let mut lines = vec![format!("{} · {label}", at.replace('T', " "))];
    if let Some(review) = v["review_id"].as_i64() {
        lines.push(format!("Recovery review #{review}"));
    }
    for (key, title, max, required) in [
        ("clinician", "Responsible clinician", 150, true),
        ("condition", "Condition at departure", 1500, true),
        ("decision", "Decision and basis", 2000, true),
        ("destination", "Destination", 300, true),
        ("escort", "Escort or transport", 500, true),
        (
            "handoff",
            "Handoff and recipient",
            1000,
            v["outcome"] == "transferred",
        ),
        ("instructions", "Instructions and recipient", 1500, true),
        ("follow_up", "Follow-up plan", 1000, true),
        ("exception", "Documentation gaps", 1500, false),
    ] {
        let value = input(v, key, max, required)?;
        if !value.is_empty() {
            lines.push(format!("{title} · {value}"));
        }
        entry[key] = json!(value);
    }
    if !letter.is_null() {
        lines.push(format!(
            "Instructions #{} · {} · {}",
            letter["id"],
            text(&letter, "title")?,
            text(&letter, "language")?
        ));
    }
    if let Some(answers) = answers["answers"].as_array().filter(|a| !a.is_empty()) {
        lines.push(format!(
            "Practice questions · v{}",
            entry["questionnaire"]["version"]
        ));
        for r in answers {
            lines.push(format!(
                "{} · {}",
                text(r, "question")?,
                text(r, "response")?
            ));
        }
    }
    let date = optional(v, "follow_up_date")?;
    if !date.is_empty() {
        if canonical_day(date)? < when.date() {
            return Err(bad("Choose a follow-up on or after the disposition date."));
        }
        lines.push(format!("Follow-up date · {date}"));
    }
    entry["follow_up_date"] = json!(date);
    entry["surgery_summary"] = json!(lines.join("\n"));
    Ok(entry)
}
/// The latest signed review and any unclosed intervals must still match the
/// account given at departure, even after a late entry or a correction.
pub(super) fn validate(items: &BTreeMap<i64, Value>, marks: &Value) -> ApiResult<Value> {
    let mut departures = items.values().filter(|v| v["action"] == "disposition");
    let Some(d) = departures.next() else {
        return Ok(Value::Null);
    };
    if departures.next().is_some() {
        return Err(conflict(
            "A disposition is already recorded. Correct it before adding another.",
        ));
    }
    let to = text(d, "at")?;
    for r in items.values() {
        let last = r["until"].as_str().unwrap_or(text(r, "at")?);
        if last > to {
            return Err(conflict(
                "The departure cannot precede an entry or interval on the timeline.",
            ));
        }
    }
    let review = items
        .values()
        .filter(|r| r["action"] == "recovery_review")
        .max_by_key(|r| (r["at"].as_str(), r["id"].as_i64().unwrap_or(i64::MAX)));
    if review.map_or(&Value::Null, |r| &r["id"]) != &d["review_id"]
        || review.is_some() && !d["review_id"].is_i64()
    {
        return Err(conflict(
            "The most recent recovery review changed. Retract the disposition first or select the latest review.",
        ));
    }
    let open = marks["agents"]["open_gases"].as_i64().unwrap_or(0) > 0
        || [
            ("surgery_start", "surgery_end"),
            ("anesthesia_start", "anesthesia_end"),
        ]
        .iter()
        .any(|(start, end)| !marks[*start].is_null() && marks[*end].is_null());
    if (review.is_none() || open) && optional(d, "exception")?.is_empty() {
        return Err(bad(
            "Explain missing recovery reviews or unfinished intervals, or complete the record first.",
        ));
    }
    Ok(
        json!({"at":to,"outcome":d["outcome"],"follow_up_date":d["follow_up_date"],"review_id":d["review_id"],"open_intervals":open}),
    )
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    record_observation(
        &db,
        &v,
        "disposition",
        &[
            "question_id",
            "answers",
            "handout_id",
            "review_id",
            "outcome",
            "clinician",
            "condition",
            "decision",
            "destination",
            "escort",
            "handoff",
            "instructions",
            "follow_up",
            "follow_up_date",
            "exception",
        ],
        |c, case, _, _| departure(c, case, &v),
    )
}
