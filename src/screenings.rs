//! Clinician-entered sextant screening records. The app neither derives a
//! screening code from probing values nor interprets a recorded result.
use super::*;
use workflow::{create, linked, object, optional, past_day, signed_attempt};

pub(super) const EXAM: &str = "sextant_screenings";
pub(super) const RECORDS: &[&str] = &[EXAM];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/screenings/sign", post(sign))
        .route(
            "/screenings.js",
            asset("text/javascript", include_str!("../static/screenings.js")),
        )
        .route(
            "/screenings.css",
            asset("text/css", include_str!("../static/screenings.css")),
        )
}
const AREAS: [(&str, &str); 6] = [
    ("ur", "Upper right"),
    ("ua", "Upper anterior"),
    ("ul", "Upper left"),
    ("lr", "Lower right"),
    ("la", "Lower anterior"),
    ("ll", "Lower left"),
];
fn input<'a>(v: &'a Value, key: &str, limit: usize, required: bool) -> ApiResult<&'a str> {
    let value = if required {
        text(v, key)?
    } else {
        optional(v, key)?
    };
    if value.chars().count() > limit
        || value
            .chars()
            .any(|c| c.is_control() && (limit < 200 || !matches!(c, '\t' | '\r' | '\n')))
    {
        return Err(bad(&format!(
            "Check {key} and use up to {limit} characters."
        )));
    }
    Ok(value)
}
fn measurements(v: &Value, lines: &mut Vec<String>) -> ApiResult<Value> {
    let wear = v["scheme"] == "BEWE";
    let scores = v["scores"]
        .as_array()
        .filter(|s| s.len() == 6)
        .ok_or_else(|| bad("Include each of the six sextants."))?;
    let mut count = 0;
    let mut marked = 0;
    let mut excluded = 0;
    let mut sum = 0;
    let mut highest = None;
    let mut missing = 0;
    for (row, (code, name)) in scores.iter().zip(AREAS) {
        object(row, &["area", "score", "star", "bleeding"])?;
        if row["area"] != code
            || !row["star"].is_boolean()
            || !matches!(row.get("bleeding"), Some(Value::Null | Value::Bool(_)))
            || row.get("score").is_none()
        {
            return Err(bad("Check the sextant order, score and flags."));
        }
        let star = row["star"] == true;
        if (star || !row["bleeding"].is_null()) && (wear || !row["score"].is_i64()) {
            return Err(bad(
                "Markers and bleeding apply only to a scored periodontal sextant.",
            ));
        }
        let value = if row["score"].is_null() {
            missing += 1;
            "Unrecorded".to_owned()
        } else if row["score"] == "X" && !wear {
            excluded += 1;
            "X".to_owned()
        } else {
            let n = integer(row, "score")?;
            let max = if wear { 3 } else { 4 };
            if !(0..=max).contains(&n) {
                return Err(bad(&format!("Choose a whole score from 0 to {max}.")));
            }
            count += 1;
            sum += n;
            highest = Some(highest.unwrap_or(0_i64).max(n));
            if star {
                marked += 1;
            }
            let bleeding = match row["bleeding"].as_bool() {
                Some(true) => " · Bleeding yes",
                Some(false) => " · Bleeding no",
                None => "",
            };
            format!("{n}{}{bleeding}", if star { "*" } else { "" })
        };
        lines.push(format!("{name} · {value}"));
    }
    if count == 0 && excluded != 6 {
        return Err(bad(
            "Record at least one score or explicitly exclude all six periodontal sextants.",
        ));
    }
    if (missing > 0 || excluded == 6) && optional(v, "notes")?.is_empty() {
        return Err(bad(
            "Explain the missing scores or exclusions in the screening notes.",
        ));
    }
    let mut summary = json!({"recorded":count,"unrecorded":missing,"excluded":excluded,"marked":marked,"highest":highest});
    let label = if wear {
        summary["sum"] = json!(sum);
        summary["maximum"] = json!(count * 3);
        format!("Total {sum}/{} · {count} scored", count * 3)
    } else if let Some(n) = highest {
        format!("Highest {n} · {count} scored · {marked} marked")
    } else {
        "All sextants excluded".into()
    };
    summary["label"] = json!(label);
    Ok(summary)
}
fn visit(c: &Connection, v: &Value, date: NaiveDate) -> ApiResult<Value> {
    let Some(a) = linked(c, v, "appointment_id", "appointments")? else {
        if !v["visit"].is_null() {
            return Err(bad("Clear the unlinked visit."));
        }
        return Ok(Value::Null);
    };
    let expected =
        json!({"id":a["id"],"provider":a["provider"],"start":a["start"],"status":a["status"]});
    if expected != v["visit"]
        || !surgery::timeline::attended(&a)
        || timestamp(&a, "start")?.date() != date
    {
        return Err(conflict(
            "Review the attended visit and screening date together.",
        ));
    }
    Ok(expected)
}
fn chart(c: &Connection, v: &Value, lines: &mut Vec<String>) -> ApiResult<Value> {
    let entry = &v["chart"];
    if entry.is_null() {
        return Ok(Value::Null);
    }
    object(entry, &["id", "revision"])?;
    let pid = integer(v, "patient_id")?;
    let e = workflow::on_patient(c, pid, "perio_exams", integer(entry, "id")?)?;
    workflow::check_revision(&e, entry)?;
    if e["status"] != "final"
        || e["exam_date"] != v["service_date"]
        || patient_records(c, "perio_exams", pid)?
            .iter()
            .any(|a| a["corrects_id"] == e["id"])
    {
        return Err(conflict(
            "Select a current final periodontal chart for this screening date.",
        ));
    }
    lines.push(format!(
        "Periodontal exam #{} · {}",
        e["id"],
        text(&e, "provider")?
    ));
    Ok(json!({"id":e["id"],"revision":e["revision"],"provider":e["provider"]}))
}
fn examination(c: &Connection, v: &Value, date: NaiveDate) -> ApiResult<Value> {
    let mut lines = vec![];
    let scheme = text(v, "scheme")?;
    let provider = input(v, "provider", 150, true)?;
    let notes = input(v, "notes", 3000, false)?;
    let plan = input(v, "plan", 2000, false)?;
    let next = optional(v, "next_date")?;
    let visit = visit(c, v, date)?;
    let summary = measurements(v, &mut lines)?;
    let chart = chart(c, v, &mut lines)?;
    let owner = if !next.is_empty() {
        if canonical_day(next)? < date || plan.is_empty() {
            return Err(bad(
                "Set a review date on or after the screening and enter a plan.",
            ));
        }
        let owner = clinical_links::owner(c, integer(v, "owner_id")?)?;
        lines.push(format!("Review {next} · {}", text(&owner, "name")?));
        owner
    } else {
        if !v["owner_id"].is_null() {
            return Err(bad("Select a date for this review owner."));
        }
        Value::Null
    };
    if !notes.is_empty() {
        lines.push(format!("Notes · {notes}"))
    }
    if !plan.is_empty() {
        lines.push(format!("Plan · {plan}"))
    }
    let health = care::current_review(c, v)?;
    let snapshot = medical::checked(c, integer(v, "patient_id")?, v)?;
    Ok(
        json!({"provider":provider,"appointment_id":v["appointment_id"],"visit":visit,"health_review_id":health.map(|r|r["id"].clone()),"medical_snapshot":snapshot,
 "title":format!("{scheme} · {}",text(&summary,"label")?),"description":lines.join("\n"),"summary":summary,"scores":v["scores"],"notes":notes,"plan":plan,"owner":owner,"next_date":next,"chart":chart,"void":false}),
    )
}
fn current<'a>(records: &'a [Value], scheme: &Value) -> Vec<&'a Value> {
    let replaced = records
        .iter()
        .filter_map(|e| e["supersedes_id"].as_i64())
        .collect::<std::collections::HashSet<_>>();
    let mut result = records
        .iter()
        .filter(|e| {
            e["scheme"] == *scheme
                && e["void"] != true
                && !replaced.contains(&e["id"].as_i64().unwrap_or_default())
        })
        .collect::<Vec<_>>();
    result.sort_by(|a, b| a["service_date"].as_str().cmp(&b["service_date"].as_str()));
    result
}
pub(super) fn open_reviews(records: &[Value]) -> usize {
    ["PSR", "BPE", "BEWE"]
        .iter()
        .filter(|s| {
            current(records, &json!(s))
                .last()
                .is_some_and(|v| v["next_date"].as_str().is_some_and(|d| !d.is_empty()))
        })
        .count()
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let void = match v["action"].as_str() {
        Some("screen") => false,
        Some("retract") => true,
        _ => return Err(bad("Choose a screening or retraction.")),
    };
    let mut keys = vec![
        "action",
        "patient_id",
        "identity",
        "service_date",
        "scheme",
        "supersedes_id",
        "reason",
        "latest_id",
        "confirm",
        "request_id",
    ];
    if !void {
        keys.extend([
            "provider",
            "appointment_id",
            "visit",
            "health_review_id",
            "medical_snapshot",
            "chart",
            "scores",
            "plan",
            "owner_id",
            "next_date",
            "notes",
        ])
    }
    object(&v, &keys)?;
    if !matches!(v["scheme"].as_str(), Some("PSR" | "BPE" | "BEWE")) {
        return Err(bad("Choose PSR, BPE or BEWE."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EXAM, None, &v)?;
    let (fingerprint, replay) = signed_attempt(&tx, EXAM, &v)?;
    if let Some(prior) = replay {
        return Ok(Json(prior));
    }
    clinical_links::identity(&tx, &v)?;
    let pid = integer(&v, "patient_id")?;
    let day = past_day(&v, "service_date")?;
    if v["service_date"] != day.to_string() {
        return Err(bad("Choose a screening date."));
    }
    let records = patient_records(&tx, EXAM, pid)?;
    let current = current(&records, &v["scheme"]);
    let newest = current.last().map(|e| e["id"].clone()).unwrap_or_default();
    if v.get("latest_id") != Some(&newest) {
        return Err(conflict(
            "The latest screening changed. Review the patient’s history again.",
        ));
    }
    let previous = current
        .into_iter()
        .find(|e| e["service_date"] == v["service_date"]);
    if previous.map(|e| &e["id"]) != v.get("supersedes_id").filter(|value| !value.is_null()) {
        return Err(conflict(
            "Check the signed screening for that date before correcting it.",
        ));
    }
    let reason = input(&v, "reason", 1000, previous.is_some())?;
    if previous.is_none() && (void || !reason.is_empty()) {
        return Err(bad("Select a current screening to correct or retract."));
    }
    let mut item = if void {
        let e = previous.ok_or_else(|| bad("Choose a screening to retract."))?;
        json!({"title":format!("{} screening retracted",text(&v,"scheme")?),"appointment_id":e["appointment_id"],"provider":e["provider"],"description":format!("Retraction of #{} · {reason}",e["id"]),"void":true})
    } else {
        examination(&tx, &v, day)?
    };
    for key in [
        "patient_id",
        "identity",
        "service_date",
        "scheme",
        "action",
        "request_id",
        "supersedes_id",
    ] {
        item[key] = v[key].clone();
    }
    item["original_id"] = previous
        .map(|p| {
            if p["original_id"].is_i64() {
                p["original_id"].clone()
            } else {
                p["id"].clone()
            }
        })
        .unwrap_or_default();
    item["reason"] = json!(reason);
    item["fingerprint"] = json!(fingerprint);
    let entry = create(&tx, EXAM, item)?;
    tx.commit()?;
    Ok(Json(entry))
}
