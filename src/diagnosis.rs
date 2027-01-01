//! Signed procedure coding and an optional, practice-maintained list.
//! No diagnostic advice, lookup service or licensed code descriptions are bundled.
use super::*;
use std::collections::BTreeSet;
use workflow::{create, linked, object, on_patient, optional, past_day, signed_attempt};
const TERM: &str = "diagnosis_terms";
pub(super) const REVIEW: &str = "diagnosis_reviews";
pub(super) const RECORDS: &[&str] = &[TERM, REVIEW];
pub(super) const GLOBAL: &[&str] = &[TERM];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/diagnosis.js",
            asset("text/javascript", include_str!("../static/diagnosis.js")),
        )
        .route(
            "/diagnosis.css",
            asset("text/css", include_str!("../static/diagnosis.css")),
        )
        .route("/api/diagnosis/term", post(term))
        .route("/api/diagnosis/review", post(review))
}
/// Test only the representation supplied by the user. Accept either display
/// form or interchange form. Do not try to infer a code from clinical content.
pub(super) fn canonical(s: &str) -> ApiResult<String> {
    let error = || bad("Enter 3–7 ICD-10-CM characters, with an optional decimal after the third");
    if !s.is_ascii() || s.trim() != s {
        return Err(error());
    }
    let upper = s.to_ascii_uppercase();
    let raw = upper.replace('.', "");
    let b = raw.as_bytes();
    if !(3..=7).contains(&b.len())
        || !b[0].is_ascii_uppercase()
        || !b[1].is_ascii_digit()
        || !b.iter().all(u8::is_ascii_alphanumeric)
    {
        return Err(error());
    }
    let mut display = raw.clone();
    if raw.len() > 3 {
        display.insert(3, '.');
    }
    if upper != display && upper != raw {
        return Err(error());
    }
    Ok(display)
}
fn short(value: &str, limit: usize) -> ApiResult<()> {
    if value.len() > limit || value.chars().any(char::is_control) {
        return Err(bad("Use a short, single line of text"));
    }
    Ok(())
}
async fn term(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    object(
        &v,
        &[
            "code",
            "label",
            "active",
            "last_id",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, TERM, &v)?;
    if let Some(existing) = prior {
        return Ok(Json(existing));
    }
    let code = canonical(text(&v, "code")?)?;
    let label = text(&v, "label")?;
    short(label, 180)?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose a pick list status"))?;
    let all = list(&tx, TERM)?;
    let old = all.iter().rfind(|r| r["code"] == code);
    if old.map(|r| &r["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "The pick list entry changed. Reload and review it.",
        ));
    }
    if old.is_none() && !active || old.is_some_and(|r| r["active"] == active && r["label"] == label)
    {
        return Err(bad(
            "Publish a new active code or change its label or availability",
        ));
    }
    let saved = create(
        &tx,
        TERM,
        json!({"code":code,"label":label,"active":active,"previous_id":v["last_id"],"fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
fn codes(c: &Connection, v: &Value, withdraw: bool) -> ApiResult<Vec<Value>> {
    let items = v["codes"]
        .as_array()
        .filter(|a| {
            if withdraw {
                a.is_empty()
            } else {
                (1..=4).contains(&a.len())
            }
        })
        .ok_or_else(|| bad("Use up to four diagnosis codes, or none on a withdrawal"))?;
    let terms = list(c, TERM)?;
    let mut seen = BTreeSet::new();
    let mut snapshot = vec![];
    for raw in items {
        object(raw, &["code", "term_id"])?;
        let code = canonical(text(raw, "code")?)?;
        if !seen.insert(code.clone()) {
            return Err(bad("Use each code once, with the principal code first"));
        }
        let label = if raw["term_id"].is_null() {
            ""
        } else {
            let r = terms
                .iter()
                .rfind(|x| x["code"] == code)
                .filter(|x| x["id"] == raw["term_id"] && x["active"] == true)
                .ok_or_else(|| {
                    conflict("A selected diagnosis term changed. Review the current list.")
                })?;
            text(r, "label")?
        };
        snapshot.push(json!({"code":code,"term_id":raw["term_id"],"label":label}));
    }
    Ok(snapshot)
}
pub(super) fn current(reviews: &[Value], pid: i64, procedure_id: i64) -> Option<(&Value, &Value)> {
    reviews
        .iter()
        .rev()
        .filter(|r| r["patient_id"] == pid)
        .find_map(|r| {
            r["services"]
                .as_array()?
                .iter()
                .find(|s| s["procedure_id"] == procedure_id)
                .map(|s| (r, s))
        })
}
pub(super) fn matches_service(p: &Value, prior: &Value) -> bool {
    ["code", "description", "tooth", "surfaces"]
        .iter()
        .all(|k| p[*k].as_str().unwrap_or("") == prior[*k].as_str().unwrap_or(""))
}
fn services(c: &Connection, v: &Value, withdraw: bool) -> ApiResult<Vec<Value>> {
    let pid = integer(v, "patient_id")?;
    let reviews = list(c, REVIEW)?;
    let items = v["services"]
        .as_array()
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or_else(|| bad("Select one to fifty procedures to review together"))?;
    let mut seen = BTreeSet::new();
    let mut snapshot = vec![];
    for s in items {
        object(
            s,
            &[
                "procedure_id",
                "code",
                "description",
                "surfaces",
                "tooth",
                "status",
                "previous_id",
            ],
        )?;
        let id = integer(s, "procedure_id")?;
        if !seen.insert(id) {
            return Err(bad("Choose each procedure only once"));
        }
        let p = on_patient(c, pid, "procedures", id)?;
        let prior = current(&reviews, pid, id).map(|(r, _)| r);
        if prior.map(|r| &r["id"]).unwrap_or(&Value::Null) != &s["previous_id"]
            || !matches_service(&p, s)
            || s["status"] != p["status"]
        {
            return Err(conflict(
                "Treatment or diagnosis coding changed. Refresh the chart before signing.",
            ));
        }
        if withdraw {
            if !prior.is_some_and(|r| r["action"] == "record") {
                return Err(bad("Choose a currently coded procedure to withdraw"));
            }
        } else if !matches!(
            p["status"].as_str(),
            Some("planned" | "accepted" | "completed" | "referred")
        ) {
            return Err(bad("Choose planned, accepted, referred or completed care"));
        }
        if let Some(previous) = prior {
            text(v, "reason")?;
            if date(previous, "service_date")? > date(v, "service_date")? {
                return Err(bad("Keep diagnosis reviews in chronological order"));
            }
        }
        snapshot.push(json!({"procedure_id":id,"code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"status":p["status"],"previous_id":s["previous_id"]}));
    }
    Ok(snapshot)
}
async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    object(
        &v,
        &[
            "patient_id",
            "provider",
            "service_date",
            "codes",
            "action",
            "services",
            "reason",
            "notes",
            "exam_id",
            "note_id",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(existing) = prior {
        return Ok(Json(existing));
    }
    let pid = integer(&v, "patient_id")?;
    let day = past_day(&v, "service_date")?;
    if date(&record(&tx, "patients", pid)?, "dob").is_ok_and(|dob| day < dob) {
        return Err(bad("The coding date precedes the date of birth"));
    }
    choice(&v, "action", &["record", "withdraw"])?;
    let withdraw = v["action"] == "withdraw";
    let provider = text(&v, "provider")?;
    short(provider, 140)?;
    short(optional(&v, "reason")?, 400)?;
    if optional(&v, "notes")?.len() > 4000 {
        return Err(bad("Keep the supporting note within 4,000 characters"));
    }
    for (key, kind, field) in [
        ("note_id", "signed_notes", "service_date"),
        ("exam_id", "examinations", "exam_date"),
    ] {
        if let Some(item) = linked(&tx, &v, key, kind)?
            && date(&item, field)? > day
        {
            return Err(bad("The referenced clinical entry has a later date"));
        }
    }
    let codes = codes(&tx, &v, withdraw)?;
    let services = services(&tx, &v, withdraw)?;
    let description = if withdraw {
        "Coding withdrawn".into()
    } else {
        codes
            .iter()
            .map(|r| r["code"].as_str().unwrap_or(""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let out = create(
        &tx,
        REVIEW,
        json!({"patient_id":pid,"provider":provider,"service_date":day,"codes":codes,
        "description":description,"action":v["action"],"services":services,"reason":optional(&v,"reason")?,"notes":optional(&v,"notes")?,
        "note_id":v["note_id"],"exam_id":v["exam_id"],"fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
