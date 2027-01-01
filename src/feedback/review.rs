//! A response stays immutable. Follow-up events belong to the administrative
//! queue, never to the shared team task list or the patient's survey view.
use super::*;
pub(super) const EVENT: &str = "survey_reviews";
pub(super) const RELEASE: &str = "survey_extracts";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/survey-review.js",
            asset(
                "text/javascript",
                include_str!("../../static/survey-review.js"),
            ),
        )
        .route("/api/feedback/review", post(review))
        .route("/api/feedback/export", post(export))
}

fn assignee(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "owner_id")?;
    team::directory(c)?
        .into_iter()
        .find(|s| s["role"] == "admin" && s["id"] == id)
        .ok_or_else(|| bad("Choose an active administrator."))
}

fn due(v: &Value) -> ApiResult<Value> {
    let day = canonical_day(text(v, "due_date")?)?;
    if day < Local::now().date_naive() {
        return Err(bad("Choose today or a future review date."));
    }
    Ok(json!(day))
}
fn target(c: &Connection, pid: i64, v: &Value) -> ApiResult<()> {
    let p = record(c, "patients", pid)?;
    if p["name"] != text(v, "patient_name")? || v["publish"] != true {
        return Err(conflict(
            "Confirm the current patient before posting a reply.",
        ));
    }
    let setting = list(c, "reminder_settings")?
        .into_iter()
        .rev()
        .find(|r| r["patient_id"] == pid)
        .unwrap_or(Value::Null);
    reminders::permitted(
        &p,
        &setting,
        &json!({"event":"survey","channel":"portal"}),
        Local::now().date_naive(),
    )
}

async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "response_id")?;
    let r = workflow::on_patient(&tx, pid, RESPONSE, id)?;
    let (fingerprint, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let last = list(&tx, EVENT)?
        .into_iter()
        .rev()
        .find(|x| x["response_id"] == id)
        .unwrap_or(Value::Null);
    if last["id"] != v["last_id"] {
        return Err(conflict(
            "Another reviewer updated this response. Refresh first.",
        ));
    }
    let action = text(&v, "action")?;
    if (last["status"] == "closed") != (action == "reopen") {
        return Err(conflict("Check whether this review is already closed."));
    }
    let mut keys = vec![
        "action",
        "response_id",
        "patient_id",
        "last_id",
        "note",
        "request_id",
        "confirm",
    ];
    let mut out = json!({"response_id":id,"patient_id":pid,"last_id":last["id"],"action":action,
  "owner":last["owner"],"status":"open","note":text(&v,"note")?,"followup":r["followup"],"request_id":v["request_id"],"fingerprint":fingerprint});
    if action != "close" {
        keys.extend(["owner_id", "due_date"]);
        out["owner"] = assignee(&tx, &v)?;
        out["due_date"] = due(&v)?;
    }
    match action {
        "assign" | "reopen" | "note" => (),
        "contact" => {
            if r["followup"] != true {
                return Err(conflict("The patient did not request contact."));
            }
            keys.extend(["channel", "outcome", "contact_date"]);
            choice(
                &v,
                "channel",
                &["phone", "in_person", "email", "letter", "other"],
            )?;
            choice(
                &v,
                "outcome",
                &["contacted", "attempted", "declined", "returned"],
            )?;
            let when = workflow::past_day(&v, "contact_date")?;
            let received = chrono::DateTime::parse_from_rfc3339(text(&r, "created_at")?)
                .map_err(|_| conflict("Check the feedback date."))?
                .with_timezone(&Local)
                .date_naive();
            if when < received {
                return Err(bad("Choose a contact date on or after the response."));
            }
            out["channel"] = v["channel"].clone();
            out["outcome"] = v["outcome"].clone();
            out["contact_date"] = json!(when);
        }
        "reply" => {
            if r["followup"] != true {
                return Err(conflict("The patient did not request contact."));
            }
            keys.extend(["patient_name", "subject", "body", "publish"]);
            target(&tx, pid, &v)?;
            // Only the separately composed text goes to the shared conversation.
            let m = mailbox::send(
                &tx,
                pid,
                &json!({"patient_id":pid,"subject":v["subject"],"body":v["body"],"publish":true}),
                false,
            )?;
            out["message_id"] = m["id"].clone();
        }
        "close" => {
            keys.push("resolution");
            choice(
                &v,
                "resolution",
                &[
                    "reviewed",
                    "resolved",
                    "declined",
                    "unreachable",
                    "withdrawn",
                    "escalated",
                ],
            )?;
            if r["followup"] == true && v["resolution"] == "reviewed" {
                return Err(bad("Record the outcome of the follow-up request."));
            }
            out["resolution"] = v["resolution"].clone();
            out["status"] = json!("closed");
        }
        _ => return Err(bad("Choose a review action.")),
    }
    object(&v, &keys)?;
    let out = create(&tx, EVENT, out)?;
    tx.commit()?;
    Ok(Json(out))
}

async fn export(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "edition_id",
            "selection",
            "comments",
            "names",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, RELEASE, &v)?;
    let edition = record(&tx, EDITION, integer(&v, "edition_id")?)?;
    if edition["mode"] != "visit" || edition["status"] != "published" {
        return Err(bad("Select a published visit survey version."));
    }
    let selected = v["selection"]
        .as_array()
        .filter(|s| (1..=500).contains(&s.len()))
        .ok_or_else(|| bad("Select 1–500 linked responses."))?;
    let comments = v["comments"]
        .as_bool()
        .ok_or_else(|| bad("Review whether to include comments."))?;
    let names = v["names"]
        .as_bool()
        .ok_or_else(|| bad("Review whether to include patient names."))?;
    let all = edition["questions"]
        .as_array()
        .ok_or_else(|| bad("Check this version."))?;
    let mut questions = all.clone();
    if !comments {
        questions.retain(|q| q["kind"] != "comment")
    }
    if questions.is_empty() {
        return Err(bad("There are no non-comment questions on this survey."));
    }
    let mut rows = vec![];
    let mut ids = BTreeSet::new();
    for item in selected {
        object(item, &["patient_id", "response_id", "name"])?;
        let pid = integer(item, "patient_id")?;
        let id = integer(item, "response_id")?;
        let response = workflow::on_patient(&tx, pid, RESPONSE, id)?;
        if !ids.insert(id) || response["edition_id"] != edition["id"] {
            return Err(conflict("Check the selected survey responses."));
        }
        let p = record(&tx, "patients", pid)?;
        if p["name"] != item["name"] {
            return Err(conflict(
                "A patient name changed. Review this export again.",
            ));
        }
        let mut row = json!({"visit_date":response["visit_date"],"received":response["created_at"],"provider":response["provider"],"operatory":response["operatory"],"followup":response["followup"]});
        if names {
            row["name"] = p["name"].clone()
        }
        let answers = all
            .iter()
            .enumerate()
            .filter(|(_, q)| comments || q["kind"] != "comment")
            .map(|(i, _)| response["answers"][i].clone())
            .collect::<Vec<_>>();
        row["answers"] = json!(answers);
        rows.push(row);
    }
    let log = if let Some(saved) = prior {
        saved
    } else {
        create(
            &tx,
            RELEASE,
            json!({"edition_id":edition["id"],"response_ids":ids,"names":names,"comments":comments,"reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fingerprint}),
        )?
    };
    audit(&tx, "survey_download", RELEASE, integer(&log, "id")?)?;
    tx.commit()?;
    Ok(Json(
        json!({"log_id":log["id"],"questions":questions,"rows":rows}),
    ))
}
