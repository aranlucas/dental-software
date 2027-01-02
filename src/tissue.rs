//! Staff-authored soft-tissue records. Locations are on a schematic.
//! A region is unassessed unless explicitly marked or given a finding.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, linked, object, optional, past_day, signed_attempt};
pub(crate) mod areas;
mod findings;
mod terms;
mod track;
pub(super) const TRACK: &str = "tissue_followups";
pub(super) const EXAM: &str = "tissue_exams";
pub(super) const TERM: &str = "tissue_term_versions";
pub(super) const RECORDS: &[&str] = &[EXAM, TERM, TRACK];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/tissue/sign", post(sign))
        .route("/api/tissue/follow", post(track::sign))
        .route(
            "/tissue-review.js",
            asset(
                "text/javascript",
                include_str!("../static/tissue-review.js"),
            ),
        )
        .route("/api/tissue/terms", post(terms::publish))
        .route(
            "/tissue.js",
            asset("text/javascript", include_str!("../static/tissue.js")),
        )
        .route(
            "/tissue-map.js",
            asset("text/javascript", include_str!("../static/tissue-map.js")),
        )
        .route(
            "/tissue-terms.js",
            asset("text/javascript", include_str!("../static/tissue-terms.js")),
        )
        .route(
            "/tissue.css",
            asset("text/css", include_str!("../static/tissue.css")),
        )
}
fn input<'a>(v: &'a Value, key: &str, max: usize, required: bool) -> ApiResult<&'a str> {
    let val = if required {
        text(v, key)?
    } else {
        optional(v, key)?
    };
    if val.chars().count() > max
        || val
            .chars()
            .any(|c| c.is_control() && (max <= 250 || !matches!(c, '\t' | '\n' | '\r')))
    {
        return Err(bad(&format!("Use up to {max} characters for {key}.")));
    }
    Ok(val)
}
fn live(c: &Connection, pid: i64) -> ApiResult<Vec<Value>> {
    let all = list(c, EXAM)?;
    let superseded: BTreeSet<i64> = all
        .iter()
        .filter_map(|e| e["supersedes_id"].as_i64())
        .collect();
    Ok(all
        .into_iter()
        .filter(|e| {
            e["patient_id"] == pid
                && e["void"] != true
                && !superseded.contains(&e["id"].as_i64().unwrap_or_default())
        })
        .collect())
}
fn reviewed(v: &Value, lines: &mut Vec<String>) -> ApiResult<BTreeSet<String>> {
    let mut keys = BTreeSet::new();
    let mut names = vec![];
    for x in v["reviewed"]
        .as_array()
        .filter(|r| r.len() <= areas::catalog().as_array().unwrap().len())
        .ok_or_else(|| bad("Check the list of reviewed areas."))?
    {
        let region = areas::find(x.as_str().unwrap_or_default())?;
        if !keys.insert(region.id.clone()) {
            return Err(bad("Select a region only once."));
        }
        names.push(region.name.as_str());
    }
    if !names.is_empty() {
        lines.push(format!(
            "Examined without a recorded finding · {}",
            names.join(", ")
        ));
    }
    Ok(keys)
}
fn photos(c: &Connection, pid: i64, v: &Value, lines: &mut Vec<String>) -> ApiResult<Vec<Value>> {
    let mut photos = vec![];
    let mut seen = BTreeSet::new();
    for q in v["photos"]
        .as_array()
        .filter(|a| a.len() <= 8)
        .ok_or_else(|| bad("Select up to eight chart photos."))?
    {
        let attachment = consults::attachment(c, pid, q)?;
        if !matches!(
            attachment["media_type"].as_str(),
            Some("image/jpeg" | "image/png")
        ) || !seen.insert(integer(&attachment, "document_id")?)
        {
            return Err(bad("Use unique PNG or JPEG chart images."));
        }
        lines.push(format!(
            "Image #{} · {} · v{}",
            attachment["document_id"],
            text(&attachment, "name")?,
            attachment["revision"]
        ));
        photos.push(attachment);
    }
    Ok(photos)
}
fn examination(
    c: &Connection,
    v: &Value,
    day: NaiveDate,
    prev: Option<&Value>,
) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    let mut lines = vec![];
    let visit = if let Some(a) = linked(c, v, "appointment_id", "appointments")? {
        let visit =
            json!({"id":a["id"],"provider":a["provider"],"start":a["start"],"status":a["status"]});
        if visit != v["visit"]
            || !surgery::timeline::attended(&a)
            || timestamp(&a, "start")?.date() != day
        {
            return Err(conflict(
                "Review the attended visit and examination date together.",
            ));
        }
        lines.push(format!(
            "Visit #{} · {} · {}",
            a["id"],
            text(&a, "start")?.replace('T', " "),
            text(&a, "provider")?
        ));
        visit
    } else {
        if !v["visit"].is_null() {
            return Err(bad("Choose the original visit or clear the link."));
        }
        Value::Null
    };
    let provider = input(v, "provider", 150, true)?;
    let notes = input(v, "notes", 4000, true)?;
    let plan = input(v, "plan", 2500, false)?;
    let next = optional(v, "next_date")?;
    if !next.is_empty() && (canonical_day(next)? < day || plan.is_empty()) {
        return Err(bad(
            "Include a follow-up plan and a date on or after this examination.",
        ));
    }
    let health = care::current_review(c, v)?;
    let medical = medical::checked(c, pid, v)?;
    let images = photos(c, pid, v, &mut lines)?;
    let clear = reviewed(v, &mut lines)?;
    let recorded = findings::build(c, v, &clear, &images, &mut lines, prev)?;
    if clear.is_empty() && recorded.is_empty() {
        return Err(bad("Record at least one examined area or finding."));
    }
    lines.push(format!("Examination · {notes}"));
    if !plan.is_empty() {
        lines.push(format!("Plan · {plan}"));
    }
    if !next.is_empty() {
        lines.push(format!("Review due · {next}"));
    }
    let label = format!(
        "Soft tissue exam · {} finding{}",
        recorded.len(),
        if recorded.len() == 1 { "" } else { "s" }
    );
    Ok(
        json!({"title":label,"description":lines.join("\n"),"provider":provider,"appointment_id":v["appointment_id"],"visit":visit,"health_review_id":health.map(|h|h["id"].clone()),"medical_snapshot":medical,"reviewed":clear,"findings":recorded,"photos":images,"notes":notes,"plan":plan,"next_date":next}),
    )
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let retract = v["action"] == "retract";
    if !retract && v["action"] != "exam" {
        return Err(bad("Choose an exam or a retraction."));
    }
    let mut keys = vec![
        "action",
        "patient_id",
        "identity",
        "service_date",
        "supersedes_id",
        "reason",
        "request_id",
        "confirm",
    ];
    if !retract {
        keys.extend([
            "appointment_id",
            "visit",
            "provider",
            "health_review_id",
            "medical_snapshot",
            "reviewed",
            "photos",
            "findings",
            "notes",
            "plan",
            "next_date",
        ]);
    }
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EXAM, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, EXAM, &v)?;
    if let Some(e) = prior {
        return Ok(Json(e));
    }
    clinical_links::identity(&tx, &v)?;
    let pid = integer(&v, "patient_id")?;
    let day = past_day(&v, "service_date")?;
    if v["service_date"] != day.to_string() {
        return Err(bad("Check the exam date."));
    }
    let current = live(&tx, pid)?;
    let previous = if v["supersedes_id"].is_null() {
        if retract || !optional(&v, "reason")?.is_empty() {
            return Err(bad("Choose a current examination to revise."));
        }
        None
    } else {
        Some(
            current
                .iter()
                .find(|e| e["id"] == v["supersedes_id"] && e["service_date"] == v["service_date"])
                .ok_or_else(|| {
                    conflict("The current exam changed. Reopen it before correcting or retracting.")
                })?,
        )
    };
    let reason = input(&v, "reason", 1000, previous.is_some())?;
    if current
        .iter()
        .any(|e| e["service_date"] == v["service_date"] && e["id"] != v["supersedes_id"])
    {
        return Err(conflict(
            "There is a signed examination for this day. Correct that record to include more findings.",
        ));
    }
    let mut item = if let Some(e) = previous.filter(|_| retract) {
        json!({"title":"Soft tissue exam retracted","provider":e["provider"],"appointment_id":e["appointment_id"],"void":true,"description":format!("Retraction of exam #{} · {reason}",e["id"])})
    } else {
        examination(&tx, &v, day, previous)?
    };
    item["reason"] = json!(reason);
    item["patient_id"] = json!(pid);
    item["identity"] = v["identity"].clone();
    item["service_date"] = json!(day);
    item["action"] = v["action"].clone();
    item["supersedes_id"] = v["supersedes_id"].clone();
    item["original_id"] = previous
        .map(|p| {
            if p["original_id"].is_i64() {
                p["original_id"].clone()
            } else {
                p["id"].clone()
            }
        })
        .unwrap_or_default();
    item["request_id"] = v["request_id"].clone();
    item["fingerprint"] = json!(fp);
    let saved = create(&tx, EXAM, item)?;
    tx.commit()?;
    Ok(Json(saved))
}
