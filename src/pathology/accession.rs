//! Signed handoffs. A submitted accession is reserved for this one order
//! at the named lab, including when a prior receipt needs correction.
use super::*;
fn status(case: &Value, expected: &str) -> ApiResult<()> {
    if case["stage"] != expected {
        return Err(conflict(
            "The order is at a different stage. Check the existing handoffs.",
        ));
    }
    Ok(())
}
fn undo(c: &Connection, case: &mut Value, entry: &mut Value) -> ApiResult<&'static str> {
    let (field, stage, label) = match case["stage"].as_str() {
        Some("received") => ("receipt_id", "sent", "Lab receipt retracted"),
        Some("sent") => ("dispatch_id", "registered", "Dispatch retracted"),
        _ => {
            return Err(conflict(
                "Retract only a dispatch or receipt before a report is recorded.",
            ));
        }
    };
    let prior = on_patient(
        c,
        integer(case, "patient_id")?,
        EVENT,
        integer(case, field)?,
    )?;
    for k in ["stage_at", "due_date"] {
        case[k] = prior["before"][k].clone();
    }
    case[field] = Value::Null;
    case["accession"] = Value::Null;
    case["stage"] = json!(stage);
    entry["supersedes_id"] = prior["id"].clone();
    entry["void"] = json!(true);
    entry["reason"] = entry["notes"].clone();
    Ok(label)
}
pub(super) fn apply(
    c: &Connection,
    case: &mut Value,
    v: &Value,
    entry: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    let op = text(v, "action")?;
    let data = &v["data"];
    let day = date(entry, "service_date")?;
    let frozen = case["issue_id"].is_i64();
    if case["stage"] == "closed" && !matches!(op, "result" | "withdraw" | "reopen" | "link") {
        return Err(conflict("Review the closed case."));
    }
    if frozen && !matches!(op, "resolve" | "assign") {
        return Err(conflict(
            "Resolve the outstanding tracking issue before continuing.",
        ));
    }
    let label = match op {
        "send" | "receive" => {
            let dispatch = op == "send";
            status(case, if dispatch { "registered" } else { "sent" })?;
            entry["before"] = json!({"stage_at":case["stage_at"],"due_date":case["due_date"]});
            if dispatch {
                object(data, &["carrier", "tracking", "due_date"])?;
                let via = value(data, "carrier", 180, true)?;
                let tracking = value(data, "tracking", 160, true)?;
                entry["carrier"] = json!(via);
                entry["tracking"] = json!(tracking);
                lines.push(format!("Handoff · {via} · {tracking}"));
                case["dispatch_id"] = json!(-1);
                case["stage"] = json!("sent");
            } else {
                object(data, &["accession", "confirmed_by", "due_date"])?;
                let id = reference_no(data, "accession")?.to_uppercase();
                if list(c, EVENT)?.iter().any(|r| {
                    r["lab_id"] == case["lab_id"]
                        && r["accession"] == id
                        && r["case_id"] != case["id"]
                }) {
                    return Err(conflict(
                        "This lab accession is already recorded on another request.",
                    ));
                }
                let who = value(data, "confirmed_by", 160, true)?;
                entry["lab_id"] = case["lab_id"].clone();
                entry["confirmed_by"] = json!(who);
                entry["accession"] = json!(id);
                lines.push(format!("Accession · {id} · Confirmed by {who}"));
                case["accession"] = json!(id);
                case["receipt_id"] = json!(-1);
                case["stage"] = json!("received");
            }
            case["stage_at"] = entry["at"].clone();
            case["due_date"] = json!(date_after(data, "due_date", day)?);
            lines.push(format!("Expected by · {}", text(case, "due_date")?));
            if dispatch {
                "Pathology dispatch"
            } else {
                "Lab receipt confirmed"
            }
        }
        "issue" => {
            object(data, &["due_date"])?;
            case["issue_id"] = json!(-1);
            case["issue_at"] = entry["at"].clone();
            case["due_date"] = json!(date_after(data, "due_date", day)?);
            "Tracking issue opened"
        }
        "resolve" => {
            object(data, &["due_date"])?;
            if !frozen || timestamp(case, "issue_at")? > timestamp(entry, "at")? {
                return Err(conflict("Choose the current issue and check the time."));
            }
            entry["issue_id"] = case["issue_id"].clone();
            case["issue_id"] = Value::Null;
            case["issue_at"] = Value::Null;
            case["due_date"] = json!(date_after(data, "due_date", day)?);
            "Tracking issue resolved"
        }
        "assign" => {
            object(data, &["owner_id", "priority", "due_date"])?;
            responsible(c, case, data)?;
            case["due_date"] = json!(date_after(data, "due_date", day)?);
            lines.push(format!(
                "Owner · {} · {} · Due {}",
                text(&case["owner"], "name")?,
                text(case, "priority")?,
                text(case, "due_date")?
            ));
            "Tracking assignment"
        }
        "cancel" => {
            object(data, &[])?;
            if !matches!(
                case["stage"].as_str(),
                Some("registered" | "sent" | "received")
            ) {
                return Err(conflict("A request with a report cannot be cancelled."));
            }
            case["stage"] = json!("cancelled");
            case["due_date"] = Value::Null;
            "Request cancelled"
        }
        "undo" => {
            object(data, &[])?;
            undo(c, case, entry)?
        }
        _ => return results::apply(c, case, v, entry, lines),
    };
    Ok(label)
}
