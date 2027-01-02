//! Patient problem, allergy and reported medication lists. Every change is
//! a separate signed version. List reviews and exams bind immutable item IDs.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, linked, object, optional, past_day, transition};
pub(super) const RECORDS: &[&str] = &["medical_terms", "medical_entries", "list_reviews"];
const TYPES: &[&str] = &["allergy", "condition", "medication"];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/medical.js",
            asset("text/javascript", include_str!("../static/medical.js")),
        )
        .route(
            "/medical.css",
            asset("text/css", include_str!("../static/medical.css")),
        )
        .route("/api/medical/terms", post(term))
        .route("/api/medical/terms/{id}", post(change_term))
        .route("/api/care/medical-items", post(item))
        .route("/api/care/list-reviews", post(review))
}
fn plain<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    let s = text(v, k)?;
    if s.len() > 200 || s.chars().any(char::is_control) {
        return Err(bad("Use a short, single-line name"));
    }
    Ok(s)
}
fn duplicate(a: &Value, b: &Value) -> bool {
    a["category"] == b["category"]
        && a["title"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase()
            == b["title"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_lowercase()
}
async fn term(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(&v, &["category", "title", "code"])?;
    choice(&v, "category", TYPES)?;
    let title = plain(&v, "title")?;
    let code = optional(&v, "code")?;
    if code.len() > 60 {
        return Err(bad("Shorten the reference code"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if list(&tx, "medical_terms")?.iter().any(|t| duplicate(t, &v)) {
        return Err(conflict("This term exists. Reactivate it if needed."));
    }
    let made = create(
        &tx,
        "medical_terms",
        json!({"category":v["category"],"title":title,"code":code,"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(made)))
}
async fn change_term(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "status", "reason"])?;
    choice(&v, "status", &["active", "inactive"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut term = record(&tx, "medical_terms", id)?;
    check_revision(&term, &v)?;
    if v["status"] == term["status"] {
        return Err(conflict("Term state is unchanged"));
    }
    transition(
        &tx,
        "medical_terms",
        &mut term,
        json!({"status":v["status"],"note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(term))
}
pub(super) fn latest(c: &Connection, pid: i64) -> ApiResult<Vec<Value>> {
    let forms = list(c, "medical_entries")?;
    let replaced = forms
        .iter()
        .filter(|e| e["patient_id"] == pid)
        .filter_map(|r| r["previous_id"].as_i64())
        .collect::<BTreeSet<_>>();
    Ok(forms
        .into_iter()
        .filter(|e| {
            e["patient_id"] == pid && !replaced.contains(&e["id"].as_i64().unwrap_or_default())
        })
        .collect())
}
fn previous_review(c: &Connection, pid: i64) -> ApiResult<Option<Value>> {
    Ok(list(c, "list_reviews")?
        .into_iter()
        .rev()
        .find(|r| r["patient_id"] == pid))
}
fn snapshot(entries: &[Value], review: Option<&Value>) -> Value {
    json!({"entry_ids":entries.iter().map(|e|&e["id"]).collect::<Vec<_>>(),"review_id":review.map(|r|&r["id"])})
}
pub(super) fn context(c: &Connection, pid: i64) -> ApiResult<Value> {
    Ok(snapshot(
        &latest(c, pid)?,
        previous_review(c, pid)?.as_ref(),
    ))
}
pub(super) fn checked(c: &Connection, pid: i64, request: &Value) -> ApiResult<Value> {
    let entries = latest(c, pid)?;
    let last = previous_review(c, pid)?;
    let now = snapshot(&entries, last.as_ref());
    if request["medical_snapshot"] != now
        && !(entries.is_empty() && last.is_none() && request["medical_snapshot"].is_null())
    {
        return Err(conflict(
            "The medical lists changed. Reload and review them before signing.",
        ));
    }
    Ok(now)
}
async fn item(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let value = record_item(&tx, v, None)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(value)))
}
// Reconciliation and direct entry share the same active-list, duplicate,
// source, signature and supersession rules. File provenance is server-only.
pub(super) fn record_item(
    tx: &Connection,
    mut v: Value,
    origin: Option<(i64, i64)>,
) -> ApiResult<Value> {
    object(
        &v,
        &[
            "patient_id",
            "category",
            "title",
            "term_id",
            "rx_history_id",
            "previous_id",
            "status",
            "source",
            "health_review_id",
            "started_on",
            "body",
            "reaction",
            "severity",
            "provider",
            "flag",
            "reason",
            "attest",
        ],
    )?;
    normalize(&mut v);
    choice(&v, "category", TYPES)?;
    choice(&v, "status", &["active", "inactive", "entered in error"])?;
    choice(
        &v,
        "source",
        &[
            "Patient",
            "Representative",
            "Referring office",
            "Prior chart",
            "Health review",
            "Other",
        ],
    )?;
    let category = text(&v, "category")?;
    let title = plain(&v, "title")?;
    let pid = integer(&v, "patient_id")?;
    let status = text(&v, "status")?;
    let active = status == "active";
    if v["attest"] != true || !v["flag"].is_boolean() {
        return Err(bad("Confirm the item and alert setting"));
    }
    let onset = if v["started_on"].is_null() {
        None
    } else {
        Some(past_day(&v, "started_on")?)
    };
    record(tx, "patients", pid)?;
    rx::check_report(tx, &v)?;
    let entries = latest(tx, pid)?;
    let previous = linked(tx, &v, "previous_id", "medical_entries")?;
    let reason = if let Some(prev) = previous.as_ref() {
        if prev["category"] != category
            || prev["status"] == "entered in error"
            || !entries.iter().any(|e| e["id"] == prev["id"])
        {
            return Err(conflict(
                "This entry is no longer current or belongs to another list",
            ));
        }
        text(&v, "reason")?
    } else {
        if !active {
            return Err(bad("New items must be active"));
        }
        ""
    };
    if active
        && entries
            .iter()
            .any(|e| e["id"] != v["previous_id"] && e["status"] == "active" && duplicate(e, &v))
    {
        return Err(conflict(
            "This item is already active. Review the existing entry first.",
        ));
    }
    if v["source"] == "Health review" {
        if linked(tx, &v, "health_review_id", "health_reviews")?.is_none() {
            return Err(bad("Select a health review as the source"));
        }
    } else if !v["health_review_id"].is_null() {
        return Err(bad("Use the health review source to link an item"));
    }
    let code = if !v["term_id"].is_null() {
        let t = record(tx, "medical_terms", integer(&v, "term_id")?)?;
        let kept = previous.as_ref().is_some_and(|e| e["term_id"] == t["id"]);
        if (t["status"] != "active" && !kept) || t["category"] != category || t["title"] != title {
            return Err(conflict("That term is no longer available for this list"));
        }
        t["code"].clone()
    } else {
        Value::Null
    };
    if category == "allergy" {
        choice(&v, "severity", &["Unknown", "Mild", "Moderate", "Severe"])?;
        text(&v, "reaction")?;
    } else if v.get("reaction").is_some() || v.get("severity").is_some() {
        return Err(bad("Reaction and severity apply only to allergies"));
    }
    let body = text(&v, "body")?;
    let label = format!("{title} · {category} · {status}");
    let mut value = json!({
        "patient_id":pid,"category":category,"status":status,"title":title,"rx_history_id":v["rx_history_id"],"term_id":v["term_id"],"code":code,
        "body":body,"description":label,"severity":v["severity"],"reaction":v["reaction"],"provider":optional(&v,"provider")?,
        "started_on":onset,"previous_id":v["previous_id"],"source":v["source"],"health_review_id":v["health_review_id"],
        "flag":active && v["flag"]==true,"reason":reason,"service_date":Local::now().date_naive()
    });
    if let Some((receipt, line)) = origin {
        value["summary_receipt_id"] = json!(receipt);
        value["summary_line"] = json!(line);
    }
    create(tx, "medical_entries", value)
}
async fn review(State(db): State<Db>, headers: HeaderMap, Json(mut v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "health_review_id",
            "appointment_id",
            "medical_snapshot",
            "findings",
            "next_date",
            "notes",
            "attest",
        ],
    )?;
    normalize(&mut v);
    let pid = integer(&v, "patient_id")?;
    let today = Local::now().date_naive();
    let next = if !v["next_date"].is_null() {
        let d = canonical_day(text(&v, "next_date")?)?;
        if d <= today {
            return Err(bad("Choose a future date for follow-up"));
        }
        Some(d)
    } else {
        None
    };
    if v["attest"] != true {
        return Err(bad("Confirm the reviewed items and sources"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    record(&tx, "patients", pid)?;
    if let Some(visit) = linked(&tx, &v, "appointment_id", "appointments")?
        && (!active(&visit) || timestamp(&visit, "start")?.date() != today)
    {
        return Err(bad("Choose a visit today that was not broken or cancelled"));
    }
    care::current_review(&tx, &v)?;
    let view = checked(&tx, pid, &v)?;
    let entries = latest(&tx, pid)?;
    let findings = &v["findings"];
    object(findings, TYPES)?;
    let mut summary = vec![];
    for &kind in TYPES {
        let count = entries
            .iter()
            .filter(|e| e["category"] == kind && e["status"] == "active")
            .count();
        let options = if count > 0 {
            &["reviewed", "needs follow-up"]
        } else {
            &["none reported", "unknown"]
        };
        if !options.contains(&text(findings, kind)?) {
            return Err(bad(
                "Use an explicit review result for each of the three current lists",
            ));
        }
        summary.push(format!("{kind} ({count}) · {}", text(findings, kind)?));
    }
    let out = create(
        &tx,
        "list_reviews",
        json!({"patient_id":pid,"health_review_id":v["health_review_id"],"appointment_id":v["appointment_id"],"service_date":today,
        "entry_ids":view["entry_ids"],"previous_id":view["review_id"],"findings":findings,"next_date":next,"description":summary.join(", "),"notes":text(&v,"notes")?}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
