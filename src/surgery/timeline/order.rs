//! Derive elapsed times from complete pairs. Accept late documentation
//! without guessing missing times or letting edits contradict other entries.
use super::*;
fn pair(rows: &Value, start: &str, end: &str) -> ApiResult<Value> {
    if rows[end].is_null() {
        return Ok(Value::Null);
    }
    if rows[start].is_null() {
        return Err(conflict("Enter the start before documenting the end."));
    }
    let minutes = (timestamp(rows, end)? - timestamp(rows, start)?).num_minutes();
    if minutes < 0 {
        return Err(conflict("The recorded end time precedes the start."));
    }
    Ok(json!(minutes))
}
pub(super) fn build(items: &BTreeMap<i64, Value>) -> ApiResult<Value> {
    if items.is_empty() {
        return Ok(Value::Null);
    }
    let mut marks = json!({});
    let mut measurements = BTreeSet::new();
    let mut pauses = vec![];
    for (id, v) in items {
        let action = text(v, "action")?;
        if action == "observation" && !measurements.insert(text(v, "at")?) {
            return Err(conflict(
                "A measurement set already exists for this minute. Correct that set to add values.",
            ));
        }
        if action == "pause" {
            pauses.push((text(v, "at")?, text(v, "until")?, integer(v, "minutes")?));
        } else if MILESTONES.iter().any(|(k, _)| *k == action && *k != "note") {
            if !marks[action].is_null() {
                return Err(conflict(
                    "This milestone is already recorded. Correct the existing entry.",
                ));
            }
            marks[action] = v["at"].clone();
            if action == "timeout" {
                marks["team"] = v["team"].clone();
                marks["source_id"] = json!(id);
            }
        }
    }
    let Some(first) = marks["timeout"].as_str() else {
        return Err(conflict(
            "Document the team time out before recording the timeline.",
        ));
    };
    let last = timestamp(&marks, "timeout")? + chrono::Duration::hours(24);
    let recovery = marks["recovery"].as_str();
    for v in items.values() {
        let at = text(v, "at")?;
        let through = v["until"].as_str().unwrap_or(at);
        if at < first
            || timestamp(v, "at")? > last
            || (!v["until"].is_null() && timestamp(v, "until")? > last)
        {
            return Err(conflict(
                "Keep the timeline within 24 hours of the team time out.",
            ));
        }
        if matches!(
            v["action"].as_str(),
            Some("pause" | "surgery_start" | "surgery_end" | "anesthesia_start" | "anesthesia_end")
        ) && recovery.is_some_and(|t| through > t)
        {
            return Err(conflict(
                "Check times against the recorded transfer to recovery.",
            ));
        }
    }
    if recovery.is_some()
        && [
            ("surgery_start", "surgery_end"),
            ("anesthesia_start", "anesthesia_end"),
        ]
        .iter()
        .any(|(start, end)| !marks[*start].is_null() && marks[*end].is_null())
    {
        return Err(conflict(
            "Complete any open surgery and anesthesia times before recording the transfer.",
        ));
    }
    pauses.sort_unstable();
    if pauses.windows(2).any(|ab| ab[0].1 > ab[1].0) {
        return Err(conflict("Recorded breaks cannot overlap."));
    }
    marks["break_count"] = json!(pauses.len());
    marks["break_minutes"] = json!(pauses.iter().map(|p| p.2).sum::<i64>());
    marks["surgery_minutes"] = pair(&marks, "surgery_start", "surgery_end")?;
    marks["anesthesia_minutes"] = pair(&marks, "anesthesia_start", "anesthesia_end")?;
    marks["agents"] = administration::totals(items)?;
    recovery::validate(items, marks["recovery"].as_str())?;
    marks["departure"] = disposition::validate(items, &marks)?;
    Ok(marks)
}
