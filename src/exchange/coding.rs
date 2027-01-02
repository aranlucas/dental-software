//! Optional claim-level coding. Clinical text never enters the file model.
//! The claim list determines numeric references. Service-level order comes
//! from the signed procedure record and can differ across procedures.
use super::*;
pub(super) fn attach(reviews: &[Value], packet: &mut Value) -> ApiResult<()> {
    let pid = integer(packet, "patient_id")?;
    for line in packet["lines"]
        .as_array_mut()
        .ok_or_else(|| bad("Missing claim lines"))?
    {
        if let Some((r, service)) = diagnosis::current(reviews, pid, integer(line, "procedure_id")?)
            && r["action"] == "record"
        {
            if !diagnosis::matches_service(line, service) {
                line["coding"] = json!({"review_id":r["id"],"stale":true});
                continue;
            }
            let codes = r["codes"]
                .as_array()
                .ok_or_else(|| bad("Check signed coding"))?
                .iter()
                .map(|v| &v["code"])
                .collect::<Vec<_>>();
            line["coding"] = json!({"review_id":r["id"],"codes":codes});
        }
    }
    Ok(())
}
pub(super) fn validate(p: &Value, values: &Value) -> ApiResult<()> {
    let lines = p["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing services"))?;
    if values.get("diagnoses").is_none() && lines.iter().all(|l| l.get("coding").is_none()) {
        return Ok(());
    }
    let max = if p["professional"] == true { 12 } else { 4 };
    let codes = values["diagnoses"]
        .as_array()
        .filter(|a| a.len() <= max)
        .ok_or_else(|| {
            bad(&format!(
                "Review up to {max} signed diagnoses for this test claim"
            ))
        })?;
    if codes.is_empty() {
        return Ok(());
    }
    let mut reported = BTreeSet::new();
    for code in codes {
        let number = code
            .as_str()
            .ok_or_else(|| bad("Select a signed diagnosis code"))?;
        if diagnosis::canonical(number)? != number
            || !reported.insert(number)
            || !lines.iter().any(|l| {
                l["coding"]["codes"]
                    .as_array()
                    .is_some_and(|a| a.contains(code))
            })
        {
            return Err(bad("Choose distinct codes from current signed entries"));
        }
    }
    if lines
        .iter()
        .any(|l| !codes.contains(&l["coding"]["codes"][0]))
    {
        return Err(bad(
            "When reporting diagnoses, include the signed primary code for every service. Check any changed services with the clinician.",
        ));
    }
    Ok(())
}
pub(super) fn limit(p: &mut Value, values: &Value) {
    for line in p["lines"].as_array_mut().into_iter().flatten() {
        if line.get("coding").is_none() {
            continue;
        }
        if let Some(codes) = line["coding"]["codes"].as_array_mut() {
            codes.retain(|code| {
                values["diagnoses"]
                    .as_array()
                    .is_some_and(|a| a.contains(code))
            });
            if !codes.is_empty() {
                continue;
            }
        }
        line.as_object_mut().unwrap().remove("coding");
    }
}
pub(super) fn header(s: &mut Vec<String>, values: &Value) -> ApiResult<()> {
    let Some(codes) = values["diagnoses"].as_array().filter(|a| !a.is_empty()) else {
        return Ok(());
    };
    let mut segment = "HI".to_string();
    for (i, code) in codes.iter().enumerate() {
        let qualifier = if i == 0 { "ABK" } else { "ABF" };
        let number = diagnosis::canonical(code.as_str().unwrap_or(""))?.replace('.', "");
        segment.push_str(&format!("*{qualifier}:{number}"));
    }
    s.push(segment);
    Ok(())
}
pub(super) fn pointers(line: &Value, values: &Value) -> ApiResult<String> {
    let Some(codes) = values["diagnoses"].as_array().filter(|a| !a.is_empty()) else {
        return Ok(String::new());
    };
    let values = line["coding"]["codes"]
        .as_array()
        .ok_or_else(|| bad("Check signed service coding"))?;
    values
        .iter()
        .map(|v| {
            codes
                .iter()
                .position(|entry| entry == v)
                .map(|i| (i + 1).to_string())
                .ok_or_else(|| bad("Review the service diagnosis references"))
        })
        .collect::<ApiResult<Vec<_>>>()
        .map(|a| a.join(":"))
}
