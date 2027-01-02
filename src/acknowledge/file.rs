use super::*;
fn transaction(file: &Value, index: usize) -> ApiResult<i64> {
    let row = rows(file)?
        .get(index)
        .ok_or_else(|| bad("Unknown transaction set in response"))?;
    integer(packet(row), "claim_id")
}
pub(super) fn parse(file: &Value, input: &Packet) -> ApiResult<Vec<Reply>> {
    let parts = &input.rows;
    let n = rows(file)?.len();
    let Some(ak1) = parts.first() else {
        return Err(bad("Missing group response"));
    };
    let ak9 = parts.last().unwrap();
    let format = if file["profile"]["format"] == "837P" {
        "005010X222A1"
    } else {
        "005010X224A2"
    };
    let matches_file = |id: &str| id.is_empty() || id == format;
    if field(ak1, 0) != "AK1"
        || field(ak1, 1) != "HC"
        || number(ak1, 2)? as i64 != integer(file, "control")?
        || !matches_file(field(ak1, 3))
        || field(ak9, 0) != "AK9"
        || number(ak9, 2)? != n
        || number(ak9, 3)? != n
    {
        return Err(bad(
            "The 999 group and transaction totals must match the selected claim file",
        ));
    }
    let accepted = number(ak9, 4)?;
    let code = field(ak9, 1);
    if !matches!((code, accepted), ("R", 0))
        && !(matches!(code, "A" | "E") && accepted == n)
        && !(code == "P" && accepted > 0 && accepted < n)
    {
        return Err(bad(
            "Check the group disposition and accepted transaction count",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut current = None;
    let mut notes = vec![];
    let mut results = vec![];
    for s in &parts[1..parts.len() - 1] {
        match s[0] {
            "AK2" if current.is_none() && field(s, 1) == "837" && matches_file(field(s, 3)) => {
                let index = number(s, 2)?;
                if index == 0 || format!("{index:04}") != field(s, 2) || !seen.insert(index) {
                    return Err(bad("Invalid or repeated 837 transaction control"));
                }
                current = Some(transaction(file, index - 1)?);
            }
            "IK3" if current.is_some() => {
                notes.push(format!(
                    "Segment {} at {} · code {}",
                    required(s, 1)?,
                    number(s, 2)?,
                    required(s, 4)?
                ));
            }
            "IK4" if current.is_some() => {
                notes.push(format!(
                    "Element {} · code {}",
                    required(s, 1)?,
                    required(s, 3)?
                ));
            }
            "CTX" if current.is_some() => {
                let expected = format!("CLM01{}ENAMEL-{}", input.component, current.unwrap());
                if field(s, 1).starts_with("CLM01") && field(s, 1) != expected {
                    return Err(bad(
                        "The claim context does not match the transaction control",
                    ));
                }
            }
            "IK5" if current.is_some() => {
                let claim_id = current.take().unwrap();
                let result = match field(s, 1) {
                    "A" => "format accepted",
                    "E" => "format warning",
                    "R" => "rejected",
                    _ => return Err(bad("Unsupported transaction disposition")),
                };
                if result == "format accepted" && !notes.is_empty() {
                    return Err(bad(
                        "The accepted transaction has conflicting error details",
                    ));
                }
                notes.push(format!("IK5 {} · AK9 {code}", s[1..].join(" ")));
                results.push(Reply {
                    claim_id,
                    result,
                    reference: input.control.into(),
                    details: std::mem::take(&mut notes),
                    date: String::new(),
                });
            }
            _ => {
                return Err(bad(
                    "Unexpected 999 segment. Check the transaction and response loops.",
                ));
            }
        }
        if notes.len() > 32 {
            return Err(bad("Review detailed transaction errors manually"));
        }
    }
    if current.is_some() {
        return Err(bad("Missing transaction disposition"));
    }
    if results.is_empty() && code != "P" {
        let result = match code {
            "A" => "format accepted",
            "E" => "format warning",
            _ => "rejected",
        };
        for i in 0..n {
            results.push(Reply {
                claim_id: transaction(file, i)?,
                result,
                reference: input.control.into(),
                details: vec![format!("AK9 {code} · Whole group")],
                date: String::new(),
            });
        }
    }
    if results.len() != n || results.iter().filter(|r| r.result != "rejected").count() != accepted {
        return Err(bad(
            "Use a complete 999 or an unambiguous whole-group response",
        ));
    }
    Ok(results)
}
