//! Retain who actually received the reviewed version. An attempted contact,
//! or contact for an earlier version, never qualifies as a completed handoff.
use super::*;

fn require_review(c: &Connection, case: &Value, d: &Value) -> ApiResult<()> {
    if !case["review_id"].is_i64()
        || !case["result_id"].is_i64()
        || d["contact_id"] != case["contact_id"]
    {
        return Err(conflict(
            "Review the latest report, acknowledgment and contact.",
        ));
    }
    results::same_report(c, case)?;
    Ok(())
}
fn referral(c: &Connection, pid: i64, d: &Value) -> ApiResult<Value> {
    if d.is_null() {
        return Ok(Value::Null);
    }
    object(d, &["id", "revision", "contact"])?;
    let a = on_patient(c, pid, "referrals", integer(d, "id")?)?;
    check_revision(&a, d)?;
    if a["direction"] != "outgoing"
        || a["contact"] != d["contact"]
        || matches!(a["status"].as_str(), Some("cancelled" | "declined"))
    {
        return Err(conflict(
            "Choose the current outgoing referral for this chart.",
        ));
    }
    Ok(d.clone())
}
fn linked(c: &Connection, case: &Value, d: &Value, at: &str) -> ApiResult<Value> {
    let pid = integer(case, "patient_id")?;
    let appointment = clinical_links::visit(c, pid, &d["visit"], at, &case["appointment_id"])?;
    let referral = referral(c, pid, &d["referral"])?;
    Ok(json!({"visit":appointment,"referral":referral}))
}
fn details(r: &Value, lines: &mut Vec<String>) -> ApiResult<()> {
    let visit = &r["visit"];
    if !visit.is_null() {
        lines.push(format!(
            "Visit #{} · {} · {}",
            visit["id"],
            text(visit, "start")?.replace('T', " "),
            text(visit, "provider")?
        ));
    }
    let referral = &r["referral"];
    if !referral.is_null() {
        lines.push(format!(
            "Outgoing referral #{} · {}",
            referral["id"],
            text(referral, "contact")?
        ));
    }
    Ok(())
}
fn log(
    c: &Connection,
    case: &mut Value,
    entry: &mut Value,
    d: &Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    object(
        d,
        &[
            "result_id",
            "review_id",
            "contact_id",
            "verified",
            "channel",
            "contact",
            "due_date",
            "visit",
            "referral",
            "plan",
        ],
    )?;
    if case["stage"] == "closed" {
        return Err(conflict("Reopen this case before recording contact."));
    }
    require_review(c, case, d)?;
    let attempt = entry["action"] == "attempt";
    if attempt && case["contact_id"].is_i64() {
        return Err(conflict("A successful contact is already on file."));
    }
    if d["verified"] != true
        || !matches!(
            d["channel"].as_str(),
            Some("phone" | "in_person" | "letter" | "portal" | "other")
        )
    {
        return Err(bad("Confirm the recipient and the method recorded."));
    }
    let day = date(entry, "service_date")?;
    let person = clinical_links::recipient(c, integer(case, "patient_id")?, &d["contact"], day)?;
    if attempt && (!d["visit"].is_null() || !d["referral"].is_null()) {
        return Err(bad(
            "Link the next visit or referral after communicating the report.",
        ));
    }
    let followup = linked(c, case, d, text(entry, "at")?)?;
    let plan = value(d, "plan", 1500, true)?;
    lines.push(format!(
        "Report #{} · Review #{} · {} · {}",
        case["result_id"],
        case["review_id"],
        text(d, "channel")?.replace('_', " "),
        person["name"].as_str().unwrap_or("Patient")
    ));
    lines.push(format!("Next step · {plan}"));
    details(&followup, lines)?;
    entry["contact"] = person;
    entry["previous_contact_id"] = case["contact_id"].clone();
    entry["channel"] = d["channel"].clone();
    entry["plan"] = json!(plan);
    entry["followup"] = followup.clone();
    case["followup"] = followup;
    case["stage_at"] = entry["at"].clone();
    case["due_date"] = json!(date_after(d, "due_date", day)?);
    if attempt {
        case["attempt_id"] = json!(-1);
        case["stage"] = json!("attempted");
        Ok("Result contact attempted")
    } else {
        case["contact_id"] = json!(-1);
        case["stage"] = json!("contacted");
        Ok("Report communicated")
    }
}
fn finish(
    c: &Connection,
    case: &mut Value,
    d: &Value,
    entry: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    object(
        d,
        &[
            "result_id",
            "review_id",
            "contact_id",
            "complete",
            "followup",
        ],
    )?;
    if case["stage"] != "contacted"
        || !case["contact_id"].is_i64()
        || d["complete"] != true
        || case["followup"] != d["followup"]
    {
        return Err(conflict(
            "Confirm completed contact and review the current follow-up first.",
        ));
    }
    require_review(c, case, d)?;
    results::owner(case)?;
    let contact = on_patient(
        c,
        integer(case, "patient_id")?,
        EVENT,
        integer(case, "contact_id")?,
    )?;
    if contact["action"] != "communicate"
        || contact["result_id"] != case["result_id"]
        || contact["review_id"] != case["review_id"]
    {
        return Err(conflict(
            "Communicate the reviewed version to the patient first.",
        ));
    }
    let links = linked(c, case, &case["followup"], text(&contact, "at")?)?;
    details(&links, lines)?;
    lines.push(format!(
        "Report #{} · Review #{} · Contact #{}",
        case["result_id"], case["review_id"], contact["id"]
    ));
    entry["contact_id"] = contact["id"].clone();
    entry["followup"] = links;
    case["stage"] = json!("closed");
    case["closure_id"] = json!(-1);
    case["due_date"] = Value::Null;
    Ok("Pathology follow-up completed")
}
fn resume(
    c: &Connection,
    case: &mut Value,
    d: &Value,
    entry: &mut Value,
) -> ApiResult<&'static str> {
    object(
        d,
        &[
            "result_id",
            "review_id",
            "closure_id",
            "owner_id",
            "priority",
            "due_date",
        ],
    )?;
    if case["stage"] != "closed"
        || !case["closure_id"].is_i64()
        || d["closure_id"] != case["closure_id"]
    {
        return Err(conflict("Choose the current closed case."));
    }
    responsible(c, case, d)?;
    entry["closure_id"] = case["closure_id"].clone();
    entry["previous_contact_id"] = case["contact_id"].clone();
    for k in ["closure_id", "contact_id", "attempt_id", "followup"] {
        case[k] = Value::Null;
    }
    case["due_date"] = json!(date_after(d, "due_date", date(entry, "service_date")?)?);
    case["stage"] = json!("reviewed");
    Ok("Patient follow-up reopened")
}
fn retract(case: &mut Value, d: &Value, r: &mut Value) -> ApiResult<&'static str> {
    object(d, &["result_id", "review_id", "contact_id", "due_date"])?;
    if case["stage"] != "contacted"
        || !case["contact_id"].is_i64()
        || d["contact_id"] != case["contact_id"]
    {
        return Err(conflict(
            "Only the latest active completed contact can be retracted.",
        ));
    }
    r["supersedes_id"] = case["contact_id"].clone();
    r["reason"] = r["notes"].clone();
    r["void"] = json!(true);
    case["stage"] = json!("reviewed");
    case["due_date"] = json!(date_after(d, "due_date", date(r, "service_date")?)?);
    case["contact_id"] = Value::Null;
    case["followup"] = Value::Null;
    Ok("Result contact retracted")
}
pub(super) fn apply(
    c: &Connection,
    case: &mut Value,
    d: &Value,
    entry: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    entry["result_id"] = case["result_id"].clone();
    entry["review_id"] = case["review_id"].clone();
    match text(entry, "action")? {
        "attempt" | "communicate" => log(c, case, entry, d, lines),
        "close" => finish(c, case, d, entry, lines),
        "plan" => revise(c, case, d, entry, lines),
        "reopen" => resume(c, case, d, entry),
        "retract_contact" => retract(case, d, entry),
        _ => Err(bad("Choose a pathology tracking action.")),
    }
}
fn revise(
    c: &Connection,
    case: &mut Value,
    d: &Value,
    entry: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    object(
        d,
        &[
            "result_id",
            "review_id",
            "contact_id",
            "visit",
            "referral",
            "plan",
            "due_date",
        ],
    )?;
    require_review(c, case, d)?;
    if case["stage"] != "contacted" || !case["contact_id"].is_i64() {
        return Err(conflict(
            "Review completed communication before revising follow-up.",
        ));
    }
    let original = on_patient(
        c,
        integer(case, "patient_id")?,
        EVENT,
        integer(case, "contact_id")?,
    )?;
    let updated = linked(c, case, d, text(&original, "at")?)?;
    let plan = value(d, "plan", 1500, true)?;
    details(&updated, lines)?;
    lines.push(format!("Updated next step · {plan}"));
    entry["contact_id"] = original["id"].clone();
    entry["plan"] = json!(plan);
    entry["followup"] = updated.clone();
    case["followup"] = updated;
    case["due_date"] = json!(date_after(d, "due_date", date(entry, "service_date")?)?);
    Ok("Result follow-up revised")
}
