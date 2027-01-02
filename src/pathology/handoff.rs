//! Explicit referral link for one signed version. A packet can take only
//! checked specimen texts. Review plans, staff and contact logs stay internal.
use super::*;
fn stale() -> ApiError {
    conflict(
        "Review this referral, pathology request and signed result together before preparing a letter.",
    )
}
fn review(c: &Connection, case: &Value) -> ApiResult<Value> {
    if !case["review_id"].is_i64() || !case["result_id"].is_i64() || case["issue_id"].is_i64() {
        return Err(stale());
    }
    results::same_report(c, case)
}
fn target(r: &Value) -> Value {
    json!({"id":r["id"],"revision":r["revision"],"contact":r["contact"],"direction":r["direction"],"specialty":r["specialty"]})
}
pub(super) fn link(
    c: &Connection,
    case: &mut Value,
    d: &Value,
    entry: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    object(d, &["result_id", "review_id", "referral", "checked"])?;
    if d["checked"] != true {
        return Err(bad("Confirm the current result and intended office."));
    }
    entry["result_id"] = case["result_id"].clone();
    entry["review_id"] = case["review_id"].clone();
    if d["referral"].is_null() {
        if case["handoff"].is_null() {
            return Err(stale());
        }
        entry["previous_referral"] = case["handoff"].clone();
        case["handoff"] = Value::Null;
        return Ok("Report referral removed");
    }
    review(c, case)?;
    let r = on_patient(
        c,
        integer(case, "patient_id")?,
        "referrals",
        integer(&d["referral"], "id")?,
    )?;
    let snapshot = target(&r);
    if snapshot != d["referral"]
        || snapshot == case["handoff"]
        || matches!(
            r["status"].as_str(),
            Some("closed" | "cancelled" | "declined")
        )
    {
        return Err(stale());
    }
    lines.push(format!(
        "Report #{} · Referral #{} · {} · {}",
        case["result_id"],
        r["id"],
        text(&r, "contact")?,
        text(&r, "specialty")?
    ));
    entry["previous_referral"] = case["handoff"].clone();
    entry["referral"] = snapshot.clone();
    case["handoff"] = snapshot;
    Ok("Report referral linked")
}
pub(crate) fn message(c: &Connection, r: &Value, q: &Value) -> ApiResult<String> {
    let mut body = endo::handoff::message(c, r, q)?;
    let Some(option) = q.get("pathology") else {
        return Ok(body);
    };
    object(
        option,
        &["case_id", "revision", "result_id", "review_id", "labels"],
    )?;
    let case = on_patient(
        c,
        integer(q, "patient_id")?,
        CASE,
        integer(option, "case_id")?,
    )?;
    check_revision(&case, option)?;
    if case["handoff"] != target(r)
        || case["result_id"] != option["result_id"]
        || case["review_id"] != option["review_id"]
    {
        return Err(stale());
    }
    let report = review(c, &case)?;
    let mut labels = BTreeSet::new();
    for label in option["labels"]
        .as_array()
        .filter(|rows| (1..=20).contains(&rows.len()))
        .ok_or_else(|| bad("Choose one or more specimens to include."))?
    {
        if !labels.insert(label.as_str().ok_or_else(stale)?) {
            return Err(bad("Choose each specimen just once."));
        }
    }
    let heading = if case["amended"] == true {
        "Amended pathology report"
    } else {
        "Pathology report"
    };
    body.push_str(&format!(
        "\n\n{heading} · selected excerpts\n{} · {} · {}",
        text(&case, "lab_name")?,
        text(&report, "author")?,
        text(&report, "reported_at")?.replace('T', " ")
    ));
    for item in report["items"].as_array().ok_or_else(stale)? {
        let label = text(item, "label")?;
        if !labels.remove(label) {
            continue;
        }
        let tooth = optional(item, "tooth")?;
        if !tooth.is_empty()
            && r["tooth"]
                .as_str()
                .is_some_and(|t| !t.is_empty() && t != tooth)
        {
            return Err(stale());
        }
        body.push_str(&format!("\n\n{label} · {}", text(item, "site")?));
        if !tooth.is_empty() {
            body.push_str(&format!(" · Tooth #{tooth}"));
        }
        body.push('\n');
        body.push_str(text(item, "report")?);
    }
    if !labels.is_empty() {
        return Err(stale());
    }
    if body.len() > 20000 {
        return Err(bad("Shorten the letter or select fewer specimen excerpts."));
    }
    Ok(body)
}
