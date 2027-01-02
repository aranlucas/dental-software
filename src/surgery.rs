//! Fictional surgical records. Document a clinician's own evaluation and
//! decisions without automating clinical clearance, monitoring or billing.
use super::*;
use std::collections::BTreeSet;
use workflow::{
    check_revision, create, linked, object, on_patient, optional, past_day, signed_attempt,
};
mod evidence;
mod postop;
pub(super) const FOLLOW: &str = postop::FOLLOW;
pub(crate) mod timeline;
pub(crate) const CASE: &str = "surgery_cases";
pub(crate) const EVENT: &str = "surgery_events";
pub(super) const QUESTIONS: &str = timeline::disposition::questions::QUESTIONS;
pub(super) const PANEL: &str = timeline::administration::panels::PANEL;
pub(super) const RECORDS: &[&str] = &[
    CASE,
    EVENT,
    timeline::monitor::BATCH,
    PANEL,
    QUESTIONS,
    FOLLOW,
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(timeline::routes())
        .merge(postop::routes())
        .route("/api/surgery/evaluation", post(evaluate))
        .route(
            "/surgery.js",
            asset("text/javascript", include_str!("../static/surgery.js")),
        )
        .route(
            "/surgery.css",
            asset("text/css", include_str!("../static/surgery.css")),
        )
}
fn input<'a>(v: &'a Value, key: &str, max: usize, required: bool) -> ApiResult<&'a str> {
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
            "Check {key}. Use plain text up to {max} characters."
        )));
    }
    Ok(s)
}
fn active_case(c: &Connection, v: &Value) -> ApiResult<Value> {
    let item = on_patient(c, integer(v, "patient_id")?, CASE, integer(v, "case_id")?)?;
    check_revision(&item, v)?;
    if matches!(item["stage"].as_str(), Some("cancelled" | "signed")) {
        return Err(conflict("This case is closed. Review its signed history."));
    }
    Ok(item)
}
fn save_case(c: &Connection, case: &Value) -> ApiResult<()> {
    let id = integer(case, "id")?;
    save(c, CASE, id, case)?;
    audit(c, "surgery_case_updated", CASE, id)
}
fn evaluation(v: &Value) -> ApiResult<String> {
    object(
        v,
        &[
            "procedure",
            "site",
            "teeth",
            "surgeon",
            "anesthesia_lead",
            "method",
            "consult",
            "history",
            "medication_review",
            "prior_reactions",
            "baseline",
            "airway",
            "classification",
            "last_intake",
            "instructions",
            "assessment",
            "consent",
            "notes",
        ],
    )?;
    if v["method"] != text(v, "method")? {
        return Err(bad("Choose a listed anesthesia method."));
    }
    choice(
        v,
        "method",
        &[
            "none", "local", "minimal", "moderate", "deep", "general", "other", "pending",
        ],
    )?;
    let teeth = v["teeth"]
        .as_array()
        .filter(|rows| rows.len() <= 64)
        .ok_or_else(|| bad("Select up to 64 teeth."))?;
    let mut ids = BTreeSet::new();
    let mut sites = vec![];
    for tooth in teeth {
        let site = tooth
            .as_str()
            .filter(|s| teeth::universal(s) && ids.insert(*s))
            .ok_or_else(|| bad("Choose each valid tooth once."))?;
        sites.push(site);
    }
    let mut lines = vec![];
    for (k, label, required, max) in [
        ("procedure", "Proposed care", true, 1000),
        ("site", "Site and laterality", true, 500),
        ("surgeon", "Surgeon", true, 150),
        ("anesthesia_lead", "Anesthesia provider", false, 150),
        ("method", "Planned anesthesia", true, 150),
        ("consult", "Consultation", false, 1500),
        ("history", "History and examination", true, 3000),
        (
            "medication_review",
            "Allergy and medication review",
            false,
            2000,
        ),
        (
            "prior_reactions",
            "Prior anesthetics and reactions",
            false,
            1500,
        ),
        ("baseline", "Baseline observations", false, 1500),
        ("airway", "Airway evaluation", false, 1500),
        ("classification", "Recorded physical status", false, 200),
        ("last_intake", "Reported last intake", false, 500),
        ("instructions", "Instructions given", false, 2000),
        ("consent", "Consent documentation", true, 1500),
        ("assessment", "Clinician assessment and plan", true, 3000),
        ("notes", "Additional notes", false, 3000),
    ] {
        let value = input(v, k, max, required)?;
        if !value.is_empty() {
            lines.push(format!("{label} · {value}"));
        }
        if k == "site" && !sites.is_empty() {
            lines.push(format!("Teeth · {}", sites.join(", ")));
        }
    }
    Ok(lines.join("\n"))
}
fn init(c: &Connection, v: &Value, pid: i64) -> ApiResult<Value> {
    if v["revision"] != 0 || !v["previous_id"].is_null() || !optional(v, "reason")?.is_empty() {
        return Err(bad("Start with a new evaluation."));
    }
    let aid = integer(v, "appointment_id")?;
    if list(c, CASE)?
        .iter()
        .any(|r| r["appointment_id"] == aid && r["stage"] != "cancelled")
    {
        return Err(conflict(
            "This appointment already has a surgery case. Open the existing record.",
        ));
    }
    create(
        c,
        CASE,
        json!({"patient_id":pid,"appointment_id":aid,"stage":"evaluation"}),
    )
}
async fn evaluate(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let cancel = v["action"] == "cancel";
    let mut keys = vec![
        "patient_id",
        "revision",
        "case_id",
        "previous_id",
        "action",
        "reason",
        "request_id",
        "confirm",
    ];
    if !cancel {
        keys.extend([
            "identity",
            "appointment_id",
            "visit",
            "health_review_id",
            "medical_snapshot",
            "vital_id",
            "procedure_ids",
            "selected_services",
            "form_ids",
            "referral_id",
            "service_date",
            "evaluation",
            "stage",
        ]);
    }
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, retry) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = retry {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let new = v["case_id"].is_null();
    let reason = input(&v, "reason", 1000, !new)?;
    let mut case = if new {
        if cancel {
            return Err(bad("Choose a case to cancel."));
        }
        init(&tx, &v, pid)?
    } else {
        let mut item = active_case(&tx, &v)?;
        if !matches!(item["stage"].as_str(), Some("evaluation" | "hold"))
            || item["evaluation_id"] != v["previous_id"]
            || (!cancel && item["appointment_id"] != v["appointment_id"])
        {
            return Err(conflict(
                "Return to the current preoperative evaluation for this appointment.",
            ));
        }
        item["revision"] = json!(integer(&item, "revision")? + 1);
        item
    };
    let mut entry = if cancel {
        case["stage"] = json!("cancelled");
        json!({"title":"Surgical case cancelled","service_date":Local::now().date_naive(),"appointment_id":case["appointment_id"],"provider":case["surgeon"],"void":true})
    } else {
        if v["action"] != "evaluate" {
            return Err(bad("Choose a preoperative evaluation."));
        }
        if !matches!(v["stage"].as_str(), Some("evaluation" | "hold")) {
            return Err(bad("Choose a preoperative status."));
        }
        let mut data = evidence::capture(&tx, &v)?;
        let visit_day = timestamp(&data["visit"], "start")?.date();
        let evaluation_day = past_day(&v, "service_date")?;
        if evaluation_day > visit_day {
            return Err(bad(
                "The preoperative evaluation must be dated on or before the procedure visit.",
            ));
        }
        let assessment = &v["evaluation"];
        data["surgery_summary"] = json!(evaluation(assessment)?);
        data["evaluation"] = assessment.clone();
        data["service_date"] = json!(evaluation_day);
        data["provider"] = assessment["surgeon"].clone();
        data["appointment_start"] = data["visit"]["start"].clone();
        data["title"] = json!(format!(
            "Preoperative evaluation · {}",
            text(assessment, "procedure")?
        ));
        data["description"] = assessment["assessment"].clone();
        case["visit_date"] = json!(visit_day);
        case["stage"] = v["stage"].clone();
        for key in ["procedure", "site", "surgeon", "method"] {
            case[key] = assessment[key].clone();
        }
        data
    };
    entry["patient_id"] = json!(pid);
    entry["case_id"] = case["id"].clone();
    entry["action"] = v["action"].clone();
    entry["stage"] = case["stage"].clone();
    entry["reason"] = json!(reason);
    entry["supersedes_id"] = v["previous_id"].clone();
    entry["request_id"] = v["request_id"].clone();
    entry["fingerprint"] = json!(fp);
    let saved = create(&tx, EVENT, entry)?;
    if cancel {
        case["cancel_id"] = saved["id"].clone();
    } else {
        case["evaluation_id"] = saved["id"].clone();
    }
    save_case(&tx, &case)?;
    tx.commit()?;
    Ok(Json(saved))
}
