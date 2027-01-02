use super::*;
fn coded(v: &Value) -> ApiResult<(&str, &str, &str)> {
    let text = optional(v, "text")?;
    if v.get("coding").is_none() {
        return Ok((simple(text, 200)?, "", ""));
    }
    let first = one(v, "coding")?;
    let system = short(first, "system")?;
    let code = short(first, "code")?;
    let display = optional(first, "display")?;
    if !display.is_empty() && !text.is_empty() && normal(display) != normal(text) {
        return Err(invalid());
    }
    let label = if text.is_empty() { display } else { text };
    Ok((simple(label, 200)?, system, code))
}
fn status<'a>(v: &'a Value, system: &str) -> ApiResult<&'a str> {
    let code = one(v, "coding")?;
    if code["system"] != system {
        return Err(invalid());
    }
    let value = short(code, "code")?;
    if matches!(value, "active" | "confirmed") {
        for label in [optional(v, "text")?, optional(code, "display")?] {
            if !label.is_empty() && normal(label) != value {
                return Err(invalid());
            }
        }
    }
    Ok(value)
}
fn finding(v: &Value, allergy: bool) -> ApiResult<(&str, &str)> {
    let base = if allergy {
        "allergyintolerance"
    } else {
        "condition"
    };
    let name = |suffix: &str| format!("http://terminology.hl7.org/CodeSystem/{base}-{suffix}");
    let active = status(&v["clinicalStatus"], &name("clinical"))?;
    let verifier = if v.get("verificationStatus").is_some() {
        status(
            &v["verificationStatus"],
            &name(if allergy {
                "verification"
            } else {
                "ver-status"
            }),
        )?
    } else {
        ""
    };
    Ok((active, verifier))
}
fn allergy(row: &mut Value, r: &Value) -> ApiResult<()> {
    if r.get("reaction").is_none() {
        row["blocked"] = json!("Reaction not supplied. Review the original separately.");
        return Ok(());
    }
    let event = one(r, "reaction")?;
    let (manifestation, _, _) = coded(one(event, "manifestation")?)?;
    let severity = match optional(event, "severity")? {
        "mild" => "Mild",
        "moderate" => "Moderate",
        "severe" => "Severe",
        "" => "Unknown",
        _ => return Err(invalid()),
    };
    row["reaction"] = json!(manifestation);
    row["severity"] = json!(severity);
    Ok(())
}
fn medication(row: &mut Value, r: &Value) -> ApiResult<()> {
    if r.get("medicationReference").is_some() {
        return Err(invalid());
    }
    if r.get("dosage").is_some() {
        let dosage = one(r, "dosage")?;
        if dosage.as_object().is_some_and(|o| o.len() == 1) && dosage.get("text").is_some() {
            row["directions"] = json!(simple(text(dosage, "text")?, 600)?);
        } else {
            row["blocked"] = json!(
                "Structured instructions require separate review. No directions were imported."
            );
        }
    }
    if let Some(period) = r.get("effectivePeriod") {
        object(period, &["start", "end"])?;
    }
    if r["effectivePeriod"].get("end").is_some() {
        row["blocked"] =
            json!("A stop date was supplied. Confirm the current medicine separately.");
    }
    Ok(())
}
pub(super) fn fact(kind: &str, r: &Value) -> ApiResult<Value> {
    let (category, code, when, (state, verification)) = match kind {
        "Condition" => (
            "condition",
            &r["code"],
            &r["onsetDateTime"],
            finding(r, false)?,
        ),
        "AllergyIntolerance" => (
            "allergy",
            &r["code"],
            &r["onsetDateTime"],
            finding(r, true)?,
        ),
        "MedicationStatement" => (
            "medication",
            &r["medicationCodeableConcept"],
            &r["effectivePeriod"]["start"],
            (short(r, "status")?, ""),
        ),
        _ => return Err(invalid()),
    };
    let (title, system, code) = coded(code)?;
    let mut row = json!({"category":category,"title":title,"system":system,"code":code,"state":state,"verification":verification,"blocked":""});
    if category == "allergy" {
        allergy(&mut row, r)?
    }
    if category == "medication" {
        medication(&mut row, r)?
    }
    if let Some(date) = when.as_str() {
        if date.len() == 10 && canonical_day(date)? <= Local::now().date_naive() {
            row["started_on"] = json!(date);
        } else {
            row["blocked"] = json!("Start date requires separate review.");
        }
    } else if !when.is_null() {
        return Err(invalid());
    }
    if [
        "abatementDateTime",
        "abatementPeriod",
        "abatementString",
        "abatementAge",
        "abatementRange",
        "onsetAge",
        "onsetPeriod",
        "onsetRange",
        "onsetString",
        "effectiveDateTime",
    ]
    .iter()
    .any(|k| r.get(*k).is_some())
    {
        row["blocked"] = json!("Onset or end information needs separate review.");
    }
    if state != "active" || !matches!(verification, "" | "confirmed") {
        row["blocked"] =
            json!("Only active entries without a conflicting verification status can be added.");
    }
    Ok(row)
}
