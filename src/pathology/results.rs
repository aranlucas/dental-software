//! The outside report, review and patient notification are separate signed
//! actions. A replacement report invalidates every downstream disposition.
use super::*;
fn clear_after(case: &mut Value, keys: &[&str]) {
    for k in keys {
        case[*k] = Value::Null;
    }
}
fn clear_review(case: &mut Value) {
    clear_after(
        case,
        &[
            "review_id",
            "plan",
            "contact_id",
            "attempt_id",
            "closure_id",
            "followup",
            "handoff",
        ],
    );
}
fn current(case: &Value, d: &Value) -> ApiResult<()> {
    if d["result_id"] != case["result_id"] || d["review_id"] != case["review_id"] {
        return Err(conflict(
            "Review the latest report and acknowledgment before signing.",
        ));
    }
    Ok(())
}
pub(crate) fn same_report(c: &Connection, case: &Value) -> ApiResult<Value> {
    let pid = integer(case, "patient_id")?;
    let r = on_patient(c, pid, EVENT, integer(case, "result_id")?)?;
    if r["order_id"] != case["order_id"]
        || r["receipt_id"] != case["receipt_id"]
        || r["accession"] != case["accession"]
    {
        return Err(conflict("The accession or original request changed."));
    }
    let doc = &r["document"];
    if !doc.is_null() {
        let file = on_patient(c, pid, "documents", integer(doc, "document_id")?)?;
        if file["revision"] != doc["revision"] || file["name"] != doc["name"] {
            return Err(conflict(
                "The linked document changed. Compare the original with the current file and record an updated report.",
            ));
        }
    }
    Ok(r)
}
pub(super) fn owner(case: &Value) -> ApiResult<()> {
    if !auth::current_actor().is_some_and(|a| case["owner"]["id"] == a.id) {
        return Err(conflict(
            "The responsible clinician must sign this review. Change the assignment first if needed.",
        ));
    }
    Ok(())
}
fn matches_order(c: &Connection, case: &Value, d: &Value) -> ApiResult<Vec<Value>> {
    let order = on_patient(
        c,
        integer(case, "patient_id")?,
        EVENT,
        integer(case, "order_id")?,
    )?;
    let items = order["items"]
        .as_array()
        .ok_or_else(|| bad("Review the original labels."))?;
    let data = d["items"]
        .as_array()
        .filter(|r| r.len() == items.len())
        .ok_or_else(|| bad("Match each label to its reported site and text."))?;
    items.iter().zip(data).map(|(original,row)|{
   object(row,&["label","site","report"])?;
   if row["label"]!=original["label"]||row["site"]!=original["site"]{return Err(conflict("A label or site differs from the signed request."));}
   Ok(json!({"label":original["label"],"site":original["site"],"tooth":original["tooth"],"report":value(row,"report",2500,true)?}))
 }).collect()
}
fn report(
    c: &Connection,
    case: &mut Value,
    d: &Value,
    r: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    object(
        d,
        &[
            "accession",
            "receipt_id",
            "result_id",
            "review_id",
            "reported_at",
            "author",
            "document",
            "items",
            "amendment",
            "due_date",
            "priority",
            "owner_id",
            "matched",
        ],
    )?;
    let previous = case["result_id"].is_i64();
    if !(case["stage"] == "received" || previous)
        || d["accession"] != case["accession"]
        || d["receipt_id"] != case["receipt_id"]
        || d["matched"] != true
    {
        return Err(conflict(
            "Confirm the patient, accession and each specimen against a confirmed lab receipt.",
        ));
    }
    let receipt = on_patient(
        c,
        integer(case, "patient_id")?,
        EVENT,
        integer(case, "receipt_id")?,
    )?;
    let issued = checked_time(d, "reported_at")?;
    if issued < timestamp(&receipt, "at")? || issued > timestamp(r, "at")? {
        return Err(bad(
            "Use the outside report time between the lab receipt and the time it reached the practice.",
        ));
    }
    let author = value(d, "author", 180, true)?;
    let doc = consults::attachment(c, integer(case, "patient_id")?, &d["document"])?;
    let findings = matches_order(c, case, d)?;
    let amendment = value(d, "amendment", 1000, previous)?;
    if previous {
        let old = on_patient(
            c,
            integer(case, "patient_id")?,
            EVENT,
            integer(case, "result_id")?,
        )?;
        if issued < timestamp(&old, "reported_at")? {
            return Err(conflict(
                "An earlier report cannot replace a newer outside version.",
            ));
        }
        r["supersedes_id"] = old["id"].clone();
        r["reason"] = json!(amendment);
        r["previous_review_id"] = case["review_id"].clone();
        r["previous_contact_id"] = case["contact_id"].clone();
        r["previous_closure_id"] = case["closure_id"].clone();
    } else if !amendment.is_empty() {
        return Err(bad("Identify a preceding report for an amendment."));
    }
    let accession = text(d, "accession")?;
    lines.push(format!(
        "Outside report · {accession} · {author} · {}",
        issued.format("%Y-%m-%d %H:%M")
    ));
    for row in &findings {
        lines.push(format!(
            "{} · {} · {}",
            text(row, "label")?,
            text(row, "site")?,
            text(row, "report")?
        ));
    }
    if !doc.is_null() {
        lines.push(format!(
            "Document · {} · revision {}",
            text(&doc, "name")?,
            doc["revision"]
        ));
    }
    r["reported_at"] = d["reported_at"].clone();
    r["author"] = json!(author);
    r["accession"] = case["accession"].clone();
    r["receipt_id"] = case["receipt_id"].clone();
    r["items"] = json!(findings);
    r["document"] = doc;
    responsible(c, case, d)?;
    case["due_date"] = json!(date_after(d, "due_date", date(r, "service_date")?)?);
    clear_review(case);
    case["stage"] = json!("reported");
    case["result_id"] = json!(-1);
    case["amended"] = json!(previous);
    case["received_at"] = r["at"].clone();
    Ok(if previous {
        "Pathology report amended"
    } else {
        "Pathology report received"
    })
}
fn acknowledge(
    c: &Connection,
    case: &mut Value,
    d: &Value,
    r: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    object(
        d,
        &[
            "result_id",
            "review_id",
            "acknowledged",
            "plan",
            "due_date",
            "amendment",
        ],
    )?;
    let revised = case["review_id"].is_i64();
    if !(case["stage"] == "reported" || revised && case["stage"] != "closed")
        || d["acknowledged"] != true
    {
        return Err(conflict("Acknowledge an open, unblocked report."));
    }
    owner(case)?;
    same_report(c, case)?;
    let plan = value(d, "plan", 2500, true)?;
    let reason = value(d, "amendment", 1000, revised)?;
    if revised {
        r["supersedes_id"] = case["review_id"].clone();
        r["reason"] = json!(reason);
    } else if !reason.is_empty() {
        return Err(bad(
            "Use a correction reason only for a previous acknowledgment.",
        ));
    }
    r["result_id"] = case["result_id"].clone();
    r["plan"] = json!(plan);
    lines.push(format!("Report #{} · {plan}", case["result_id"]));
    clear_review(case);
    case["due_date"] = json!(date_after(d, "due_date", date(r, "service_date")?)?);
    case["review_id"] = json!(-1);
    case["stage"] = json!("reviewed");
    Ok(if revised {
        "Review corrected"
    } else {
        "Report acknowledged"
    })
}
fn withdraw(case: &mut Value, d: &Value, r: &mut Value) -> ApiResult<&'static str> {
    object(d, &["result_id", "review_id", "due_date"])?;
    if !case["result_id"].is_i64() {
        return Err(conflict("There is no current report to withdraw."));
    }
    owner(case)?;
    r["supersedes_id"] = case["result_id"].clone();
    r["reason"] = r["notes"].clone();
    r["void"] = json!(true);
    r["previous_review_id"] = case["review_id"].clone();
    clear_review(case);
    clear_after(case, &["result_id", "amended", "received_at"]);
    case["stage"] = json!("received");
    case["due_date"] = json!(date_after(d, "due_date", date(r, "service_date")?)?);
    Ok("Report withdrawn")
}
pub(super) fn apply(
    c: &Connection,
    case: &mut Value,
    v: &Value,
    entry: &mut Value,
    lines: &mut Vec<String>,
) -> ApiResult<&'static str> {
    let d = &v["data"];
    current(case, d)?;
    let name = match text(v, "action")? {
        "link" => return handoff::link(c, case, d, entry, lines),
        "result" => report(c, case, d, entry, lines)?,
        "acknowledge" => acknowledge(c, case, d, entry, lines)?,
        "withdraw" => withdraw(case, d, entry)?,
        _ => followup::apply(c, case, d, entry, lines)?,
    };
    case["stage_at"] = entry["at"].clone();
    Ok(name)
}
