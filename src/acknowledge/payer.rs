use super::*;

fn outcome(s: &[&str], component: char) -> ApiResult<&'static str> {
    let category = field(s, 1).split(component).next().unwrap_or("");
    match (category, field(s, 3)) {
        ("A1", "WQ") => Ok("received"),
        ("A2", "WQ") => Ok("accepted"),
        ("A3" | "A6" | "A7" | "A8", "U") => Ok("rejected"),
        _ => Err(bad(
            "Unsupported or inconsistent 277CA claim disposition. Review manually.",
        )),
    }
}
fn response(file: &Value, body: &[Vec<&str>], component: char, trace: &str) -> ApiResult<Reply> {
    let mut patient = None;
    let mut control = None;
    let mut stc = None;
    let mut date = None;
    let mut reference = None;
    for row in body {
        match (row[0], field(row, 1)) {
            ("NM1", "QC") if patient.is_none() => patient = Some(row),
            ("TRN", "2") if control.is_none() => control = Some(required(row, 2)?),
            ("STC", _) if stc.is_none() => stc = Some(row),
            ("DTP", "472") if date.is_none() && field(row, 2) == "D8" => {
                date = Some(day(required(row, 3)?)?)
            }
            ("REF", "1K") if reference.is_none() => reference = Some(required(row, 2)?),
            ("REF", "D9") if required(row, 2)? == trace => {}
            _ => {
                return Err(bad(
                    "Use one 277CA response per claim. Service-level edits and other loops require manual review.",
                ));
            }
        }
    }
    let id = control
        .and_then(|x| x.strip_prefix("ENAMEL-"))
        .and_then(|x| x.parse::<i64>().ok())
        .ok_or_else(|| bad("Missing local 277CA claim control"))?;
    let (set, row) = rows(file)?
        .iter()
        .enumerate()
        .find(|(_, x)| packet(x)["claim_id"] == id)
        .ok_or_else(|| bad("This response identifies a different test claim"))?;
    let p = packet(row);
    let values = &row["values"];
    if trace != format!("{:09}{:04}", integer(file, "control")?, set + 1) {
        return Err(bad(
            "The submitter trace does not match the original transaction",
        ));
    }
    let name = patient.ok_or_else(|| bad("Missing response patient"))?;
    if !required(name, 3)?.eq_ignore_ascii_case(text(values, "family")?)
        || !required(name, 4)?.eq_ignore_ascii_case(text(values, "given")?)
        || field(name, 8) == "MI" && field(name, 9) != p["subscriber_id"]
    {
        return Err(bad(
            "The response does not match the selected patient and member",
        ));
    }
    if date.as_deref() != p["service_date"].as_str() {
        return Err(bad(
            "The claim response service date differs from the claim",
        ));
    }
    let s = stc.ok_or_else(|| bad("Missing claim disposition"))?;
    let when = day(required(s, 2)?)?;
    if when.as_str() < text(p, "service_date")?
        || when > Local::now().date_naive().to_string()
        || money(required(s, 4)?)? != integer(p, "total_cents")?
    {
        return Err(bad(
            "Check the response date and billed amount against the submitted claim",
        ));
    }
    let result = outcome(s, component)?;
    let mut details = vec![];
    for index in [1, 10, 11] {
        let code = field(s, index);
        if code.is_empty() {
            continue;
        }
        let mut parts = code.split(component);
        let category = parts.next().unwrap_or_default();
        let reason = parts.next().unwrap_or_default();
        if !matches!(category, "A1" | "A2" | "A3" | "A6" | "A7" | "A8")
            || reason.is_empty()
            || !reason.bytes().all(|d| d.is_ascii_digit())
            || matches!(category, "A1" | "A2") == (result == "rejected")
        {
            return Err(bad("Check the claim response category and status codes"));
        }
        details.push(format!("STC {code}"));
    }
    Ok(Reply {
        claim_id: id,
        result,
        date: when,
        reference: reference.unwrap_or(trace).to_string(),
        details,
    })
}
pub(super) fn parse(file: &Value, input: &Packet) -> ApiResult<Vec<Reply>> {
    let profile = &file["profile"]["values"];
    let mut answers = vec![];
    let mut seen = BTreeSet::new();
    let mut hierarchy = "";
    let mut start = 0;
    let mut trace = "";
    let mut payer = false;
    let mut submitter = false;
    let mut header = false;
    for (i, s) in input.rows.iter().enumerate() {
        if s[0] == "HL" {
            if hierarchy == "PT" {
                let result = response(file, &input.rows[start..i], input.component, trace)?;
                if !seen.insert(result.claim_id) {
                    return Err(bad("Duplicate claim acknowledgment"));
                }
                answers.push(result);
            }
            hierarchy = required(s, 3)?;
            if !matches!(hierarchy, "20" | "21" | "19" | "PT") {
                return Err(bad("Unsupported 277CA level"));
            }
            if hierarchy == "21" {
                trace = "";
                submitter = false
            }
            if hierarchy == "PT" && (!payer || !submitter) {
                return Err(bad("Missing matching payer or submitter"));
            }
            start = i + 1;
            continue;
        }
        if hierarchy == "PT" {
            continue;
        }
        match (s[0], field(s, 1)) {
            ("BHT", "0085") if i == 0 && field(s, 2) == "08" => {
                header = true;
            }
            ("NM1", "PR")
                if hierarchy == "20"
                    && field(s, 8) == "PI"
                    && required(s, 9)? == profile["payer_id"] =>
            {
                payer = true
            }
            ("NM1", "41")
                if hierarchy == "21"
                    && field(s, 8) == "46"
                    && required(s, 9)? == profile["sender"] =>
            {
                submitter = true
            }
            ("NM1", "85") if hierarchy == "19" && matches!(field(s, 8), "XX" | "FI") => {
                let key = if field(s, 8) == "XX" {
                    "billing_npi"
                } else {
                    "tax_id"
                };
                if required(s, 9)? != profile[key] {
                    return Err(bad("Billing provider does not match this file"));
                }
            }
            ("TRN", "2") if hierarchy == "21" && trace.is_empty() => trace = required(s, 2)?,
            ("TRN", "1") if hierarchy == "20" => {}
            ("DTP", "050" | "009") if hierarchy == "20" => {
                day(required(s, 3)?)?;
            }
            ("STC", _) if field(s, 3) == "WQ" && matches!(hierarchy, "21" | "19") => {}
            ("QTY" | "AMT", _) if matches!(hierarchy, "21" | "19") => {}
            _ => {
                return Err(bad(
                    "Unexpected 277CA header or mismatched payer. Check the original file and trace.",
                ));
            }
        }
    }
    if !header || hierarchy != "PT" {
        return Err(bad("Incomplete 277CA. Use a claim-level acknowledgment."));
    }
    let result = response(file, &input.rows[start..], input.component, trace)?;
    if !seen.insert(result.claim_id) {
        return Err(bad("Duplicate claim acknowledgment"));
    }
    answers.push(result);
    Ok(answers)
}
