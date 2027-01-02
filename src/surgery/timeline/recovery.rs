//! Sign each clinician observation separately during recovery. Optional
//! component scores are entered explicitly. Their sum never sets disposition.
use super::*;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/surgery/review", post(review))
        .route(
            "/surgery-review.js",
            asset(
                "text/javascript",
                include_str!("../../../static/surgery-review.js"),
            ),
        )
}
pub(super) const DOMAINS: [(&str, &str); 5] = [
    ("activity", "Activity"),
    ("respiration", "Respiration"),
    ("circulation", "Circulation"),
    ("consciousness", "Consciousness"),
    ("oxygenation", "Oxygenation"),
];
fn score(values: &Value) -> ApiResult<Value> {
    if values.is_null() {
        return Ok(Value::Null);
    }
    object(values, &DOMAINS.map(|(k, _)| k))?;
    let mut total = 0;
    for (k, _) in DOMAINS {
        total += values[k]
            .as_i64()
            .filter(|p| (0..=2).contains(p))
            .ok_or_else(|| {
                bad("Enter all five component scores, each from 0 to 2, or leave scoring off.")
            })?;
    }
    Ok(json!({"total":total,"components":values}))
}
fn assessment(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "provider",
            "status",
            "observation",
            "pain",
            "nausea",
            "bleeding",
            "hydration",
            "airway",
            "interventions",
            "response",
            "plan",
        ],
    )?;
    if !matches!(
        v["status"].as_str(),
        Some("observing" | "review" | "handoff" | "other")
    ) {
        return Err(bad("Choose a review status."));
    }
    let mut data = json!({"status":v["status"]});
    for (k, required, max) in [
        ("provider", true, 150),
        ("observation", true, 2000),
        ("pain", false, 500),
        ("nausea", false, 500),
        ("bleeding", false, 500),
        ("hydration", false, 500),
        ("airway", false, 1000),
        ("interventions", false, 1000),
        ("response", false, 1000),
        ("plan", true, 2000),
    ] {
        data[k] = json!(input(v, k, max, required)?);
    }
    if data["interventions"] != "" && data["response"] == "" {
        return Err(bad("Document the response or what remains unknown."));
    }
    Ok(data)
}
fn summary(entry: &Value) -> ApiResult<String> {
    let a = &entry["assessment"];
    let mut lines = vec![format!(
        "{} · Recovery review · {}",
        text(entry, "at")?.replace('T', " "),
        text(a, "status")?
    )];
    for (k, label) in [
        ("provider", "Observer"),
        ("observation", "Observations"),
        ("airway", "Airway"),
        ("pain", "Pain"),
        ("nausea", "Nausea"),
        ("bleeding", "Bleeding"),
        ("hydration", "Hydration"),
        ("interventions", "Interventions"),
        ("response", "Response"),
        ("plan", "Next steps"),
    ] {
        let s = optional(a, k)?;
        if !s.is_empty() {
            lines.push(format!("{label} · {s}"));
        }
    }
    if let Some(total) = entry["score"]["total"].as_i64() {
        let scores =
            DOMAINS.map(|(k, label)| format!("{label} {}", entry["score"]["components"][k]));
        lines.push(format!(
            "Modified Aldrete · {total} / 10 · {}",
            scores.join(" · ")
        ));
    }
    if let Some(m) = entry["measurement"]["measurements"].as_str() {
        lines.push(format!(
            "Readings #{} · {} · {m}",
            entry["measurement"]["id"],
            text(&entry["measurement"], "at")?.replace('T', " ")
        ));
    }
    Ok(lines.join("\n"))
}
fn detail(case: &Value, v: &Value, items: &BTreeMap<i64, Value>) -> ApiResult<Value> {
    let at = text(v, "at")?;
    let t = checked_time(case, at)?;
    let Some(transfer) = case["timing"]["recovery"].as_str() else {
        return Err(conflict(
            "Record the transfer to recovery before signing a review.",
        ));
    };
    if at < transfer {
        return Err(conflict("The assessment precedes the recorded transfer."));
    }
    let a = assessment(&v["assessment"])?;
    let mut entry = json!({"action":"recovery_review","title":"Recovery review","at":at,"service_date":t.date(),"score":score(&v["components"])?, "assessment":a});
    if !v["measurement_id"].is_null() {
        let id = integer(v, "measurement_id")?;
        let m = items
            .get(&id)
            .filter(|r| r["action"] == "observation")
            .ok_or_else(|| {
                conflict("The linked reading changed. Select a current set from recovery.")
            })?;
        let when = text(m, "at")?;
        if when < transfer || when > at {
            return Err(bad(
                "Use measurements from recovery taken no later than this assessment.",
            ));
        }
        entry["measurement"] = json!({"id":id,"at":when,"measurements":m["measurements"]});
    }
    entry["surgery_summary"] = json!(summary(&entry)?);
    Ok(entry)
}
// Re-validate existing signed reviews when other timeline entries change too.
pub(super) fn validate(items: &BTreeMap<i64, Value>, transfer: Option<&str>) -> ApiResult<()> {
    let mut seen = BTreeSet::new();
    for review in items.values().filter(|r| r["action"] == "recovery_review") {
        let at = text(review, "at")?;
        if transfer.is_none_or(|t| t > at) {
            return Err(conflict(
                "Keep the transfer at or before the first recovery review.",
            ));
        }
        if !seen.insert((at, text(&review["assessment"], "provider")?.to_lowercase())) {
            return Err(conflict(
                "A review by this observer already exists at this time. Correct the signed entry.",
            ));
        }
        if let Some(id) = review["measurement"]["id"].as_i64() {
            let source = items.get(&id).ok_or_else(|| {
                conflict(
                    "Correct the recovery review to unlink this measurement before changing it.",
                )
            })?;
            let time = text(source, "at")?;
            if source["action"] != "observation" || transfer.is_some_and(|t| time < t) || time > at
            {
                return Err(conflict(
                    "A linked measurement falls outside the recovery review period.",
                ));
            }
        }
    }
    Ok(())
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    record_observation(
        &db,
        &v,
        "recovery_review",
        &["assessment", "measurement_id", "components"],
        |_, case, items, _| detail(case, &v, items),
    )
}
