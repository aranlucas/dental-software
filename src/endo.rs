//! Tooth-specific endodontic assessments. Signed events are immutable.
//! Amendments replace a single position in the effective history. Rebuild
//! and revalidate the current case before committing any new version.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{
    check_revision, create, linked, object, on_patient, optional, past_day, signed_attempt,
};
mod assessment;
mod canals;
pub(crate) mod handoff;
mod links;
mod review;
pub(crate) const CASE: &str = "endo_cases";
pub(crate) const EVENT: &str = "endo_events";
pub(super) const RECORDS: &[&str] = &[CASE, EVENT, review::TRACK];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(review::routes())
        .route(
            "/endo-handoff.js",
            asset("text/javascript", include_str!("../static/endo-handoff.js")),
        )
        .route("/api/endo/record", post(sign))
        .route(
            "/canals.js",
            asset("text/javascript", include_str!("../static/canals.js")),
        )
        .route(
            "/endo.js",
            asset("text/javascript", include_str!("../static/endo.js")),
        )
        .route(
            "/endo.css",
            asset("text/css", include_str!("../static/endo.css")),
        )
}
fn bounded<'a>(v: &'a Value, key: &str, max: usize, required: bool) -> ApiResult<&'a str> {
    let s = if required {
        text(v, key)?
    } else {
        optional(v, key)?
    };
    if s.chars().count() > max
        || s.chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(bad(&format!(
            "Use plain text up to {max} characters for {key}."
        )));
    }
    Ok(s)
}
fn events(c: &Connection, id: i64) -> ApiResult<BTreeMap<i64, Value>> {
    let mut effective = BTreeMap::new();
    for e in list(c, EVENT)?.into_iter().filter(|e| e["case_id"] == id) {
        effective.insert(integer(&e, "sequence")?, e);
    }
    Ok(effective)
}
fn closed(case: &Value) -> bool {
    matches!(case["stage"].as_str(), Some("closed" | "void"))
}
fn summarize(
    c: &Connection,
    case: &mut Value,
    all: &BTreeMap<i64, Value>,
    pending: i64,
) -> ApiResult<()> {
    let mut latest: Option<&Value> = None;
    let mut first = None;
    let mut seen = BTreeSet::new();
    let mut canals = BTreeMap::new();
    let mut priority = json!("routine");
    for e in all.values().filter(|e| e["void"] != true) {
        let day = date(e, "service_date")?;
        if let Some(prior) = latest {
            if day < date(prior, "service_date")? || closed(prior) {
                return Err(conflict(
                    "Check the service dates and case closure against the following visits.",
                ));
            }
        } else {
            if e["action"] != "assessment" {
                return Err(conflict("Retain an assessment before later treatment."));
            }
            first = Some(day);
        }
        if let Some(visit) = e["appointment_id"].as_i64()
            && !seen.insert((text(e, "action")?, visit))
        {
            return Err(conflict(
                "This visit has an entry of that type. Correct the current version instead.",
            ));
        }
        if e["action"] == "treatment" {
            canals::apply(e, &mut canals, pending)?;
        }
        if e["action"] == "review" {
            priority = e["review"]["priority"].clone();
        }
        latest = Some(e);
    }
    case["priority"] = priority;
    case["canals"] = json!(canals.into_values().collect::<Vec<_>>());
    case["started_on"] = json!(first);
    case["sequence"] = json!(all.keys().next_back().copied().unwrap_or(0));
    case["current_event_id"] = latest.map_or(Value::Null, |e| e["id"].clone());
    for k in ["service_date", "next_date", "provider", "stage", "plan"] {
        case[k] = latest.map_or(Value::Null, |e| e[k].clone());
    }
    if latest.is_none() {
        case["stage"] = json!("void")
    }
    if !closed(case)
        && list(c, CASE)?.iter().any(|r| {
            r["id"] != case["id"]
                && r["patient_id"] == case["patient_id"]
                && r["tooth"] == case["tooth"]
                && !closed(r)
        })
    {
        return Err(conflict(
            "There is another open case on this tooth. Open its history before recording further care.",
        ));
    }
    Ok(())
}
fn fields(c: &Connection, v: &Value, entry: &mut Value) -> ApiResult<()> {
    let day = past_day(v, "service_date")?;
    let stage = text(v, "stage")?;
    choice(
        v,
        "stage",
        &[
            "assessment",
            "planned",
            "treating",
            "monitor",
            "referred",
            "closed",
        ],
    )?;
    let next = optional(v, "next_date")?;
    if !next.is_empty() && (canonical_day(next)? <= day || stage == "closed") {
        return Err(bad(
            "Choose a later review date or clear it on a closed case.",
        ));
    }
    entry["service_date"] = json!(day);
    entry["next_date"] = json!(next);
    entry["stage"] = json!(stage);
    entry["provider"] = json!(bounded(v, "provider", 150, true)?);
    entry["plan"] = json!(bounded(v, "plan", 4000, true)?);
    entry["notes"] = json!(bounded(v, "notes", 4000, false)?);
    links::evidence(c, v, day, entry)?;
    let tooth = text(v, "tooth")?;
    let action = text(v, "action")?;
    if ["assessment", "treatment", "review"]
        .iter()
        .any(|k| *k != action && v.get(*k).is_some())
    {
        return Err(bad("Enter one clinical record type at a time."));
    }
    match action {
        "assessment" => {
            if stage == "treating" {
                return Err(bad(
                    "Use a treatment entry for canal details and the treating stage.",
                ));
            }
            assessment::capture(&v["assessment"], tooth, entry)?;
            entry["title"] = json!(format!("Endodontic assessment · Tooth #{tooth}"));
        }
        "treatment" => {
            if stage == "assessment" {
                return Err(bad("Use an assessment entry for diagnostic findings."));
            }
            canals::capture(c, &v["treatment"], entry)?;
            entry["title"] = json!(format!("Endodontic treatment · Tooth #{tooth}"));
        }
        "review" => {
            if matches!(stage, "treating" | "assessment") {
                return Err(bad("Choose a review disposition."));
            }
            review::capture(&v["review"], entry)?;
            entry["title"] = json!(format!("Endodontic review · Tooth #{tooth}"));
        }
        _ => return Err(bad("Choose a supported endodontic entry type.")),
    }
    Ok(())
}
async fn sign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let void = v["void"] == true;
    if void {
        object(
            &v,
            &[
                "patient_id",
                "case_id",
                "revision",
                "tooth",
                "supersedes_id",
                "void",
                "reason",
                "request_id",
                "confirm",
            ],
        )?;
    } else {
        object(
            &v,
            &[
                "patient_id",
                "case_id",
                "revision",
                "tooth",
                "supersedes_id",
                "reason",
                "request_id",
                "confirm",
                "service_date",
                "provider",
                "action",
                "stage",
                "next_date",
                "notes",
                "plan",
                "appointment_id",
                "procedure_id",
                "referral_id",
                "signed_note_id",
                "series_ids",
                "health_review_id",
                "medical_snapshot",
                "assessment",
                "treatment",
                "review",
            ],
        )?;
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, retry) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(record) = retry {
        return Ok(Json(record));
    }
    let pid = integer(&v, "patient_id")?;
    let tooth = text(&v, "tooth")?;
    if !teeth::universal(tooth) || v["tooth"] != tooth {
        return Err(bad("Use a valid Universal tooth identifier."));
    }
    if record(&tx, "patients", pid)?["status"] != "active" {
        return Err(conflict("Choose an active patient."));
    }
    let existing = linked(&tx, &v, "case_id", CASE)?;
    let mut case = if let Some(mut item) = existing {
        check_revision(&item, &v)?;
        if item["tooth"] != tooth || item["stage"] == "void" {
            return Err(conflict("Reopen the current tooth record."));
        }
        item["revision"] = json!(integer(&item, "revision")? + 1);
        item
    } else {
        if integer(&v, "revision")? != 0
            || !v["supersedes_id"].is_null()
            || void
            || v["action"] != "assessment"
        {
            return Err(bad("Begin the case with a new assessment."));
        }
        create(&tx, CASE, json!({"patient_id":pid,"tooth":tooth}))?
    };
    let id = integer(&case, "id")?;
    let mut current = events(&tx, id)?;
    let original = linked(&tx, &v, "supersedes_id", EVENT)?;
    let reason = bounded(&v, "reason", 1000, original.is_some())?;
    let sequence = if let Some(ref old) = original {
        let n = integer(old, "sequence")?;
        if old["case_id"] != id
            || old["void"] == true
            || current.get(&n).is_none_or(|r| r["id"] != old["id"])
            || (!void && old["action"] != v["action"])
        {
            return Err(conflict(
                "Correct the current entry in this case without changing its type.",
            ));
        }
        n
    } else {
        if void || !reason.is_empty() {
            return Err(bad("Choose the entry to correct."));
        }
        if closed(&case) {
            return Err(conflict(
                "This case has closed. Open a new assessment for further care.",
            ));
        }
        current.keys().next_back().copied().unwrap_or(0) + 1
    };
    let mut row = json!({"patient_id":pid,"case_id":id,"tooth":tooth,"sequence":sequence,"action":v["action"],"void":void,
        "supersedes_id":v["supersedes_id"],"reason":reason,"request_id":v["request_id"],"fingerprint":fp});
    if void {
        let original = original.as_ref().ok_or_else(|| bad("Select an entry."))?;
        row["action"] = original["action"].clone();
        row["service_date"] = original["service_date"].clone();
        row["title"] = json!(format!("Voided endodontic entry · Tooth #{tooth}"));
    } else {
        fields(&tx, &v, &mut row)?;
    }
    let saved = create(&tx, EVENT, row)?;
    current.insert(sequence, saved.clone());
    summarize(&tx, &mut case, &current, integer(&saved, "id")?)?;
    save(&tx, CASE, id, &case)?;
    audit(&tx, "endo_case_updated", CASE, id)?;
    tx.commit()?;
    Ok(Json(saved))
}
