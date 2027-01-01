use super::*;
fn status<'a>(n: Node<'a, '_>) -> ApiResult<&'a str> {
    attribute(only(n, "statusCode")?, "code")
}
fn tag<'a, 'i>(n: Node<'a, 'i>, name: &'static str, t: &str) -> ApiResult<Node<'a, 'i>> {
    let node = only(n, name)?;
    if !template(node, t)
        || node.attribute("moodCode") != Some("EVN")
        || node.has_attribute("nullFlavor")
    {
        return Err(invalid());
    }
    Ok(node)
}
fn data(row: &mut Value, code: Node<'_, '_>) -> ApiResult<()> {
    row["code"] = json!(attribute(code, "code")?);
    row["system"] = json!(attribute(code, "codeSystem")?);
    row["title"] = json!(attribute(code, "displayName")?);
    Ok(())
}
fn dates(row: &mut Value, n: Node<'_, '_>, start: bool) -> ApiResult<()> {
    let periods: Vec<_> = children(n, "effectiveTime").collect();
    if periods.len() != 1 {
        row["blocked"] = json!("Check missing or multiple timing statements in the original.");
        return Ok(());
    }
    let interval = periods[0];
    if interval.has_attribute("nullFlavor")
        || interval.has_attribute("value")
        || interval
            .children()
            .any(|v| v.is_element() && !v.has_tag_name((CDA, "low")))
    {
        row["blocked"] =
            json!("End time or incomplete date range. Check whether this item still applies.");
    }
    if let Some(low) = optional_child(interval, "low")? {
        if start {
            if low.attribute("nullFlavor") == Some("UNK") && !low.has_attribute("value") {
                return Ok(());
            }
            let recorded = day(attribute(low, "value")?)?;
            if recorded > Local::now().date_naive() {
                row["blocked"] = json!("The reported start is in the future.");
            } else {
                row["started_on"] = json!(recorded);
            }
        }
    } else {
        row["blocked"] =
            json!("No start supplied. Review the original and enter details separately.");
    }
    Ok(())
}
fn one_relationship<'a, 'i>(
    parent: Node<'a, 'i>,
    kind: &str,
    key: &str,
) -> ApiResult<Option<Node<'a, 'i>>> {
    let mut found = None;
    for link in children(parent, "entryRelationship") {
        if !children(link, "observation").any(|o| template(o, key)) {
            continue;
        }
        if found.is_some() || attribute(link, "typeCode")? != kind {
            return Err(invalid());
        }
        let o = tag(link, "observation", key)?;
        if status(o)? != "completed" {
            return Err(invalid());
        }
        found = Some(o);
    }
    Ok(found)
}
fn allergy(row: &mut Value, obs: Node<'_, '_>) -> ApiResult<()> {
    let p = only(obs, "participant")?;
    if attribute(p, "typeCode")? != "CSM" {
        return Err(invalid());
    }
    let substance = only(only(p, "participantRole")?, "playingEntity")?;
    data(row, only(substance, "code")?)?;
    let Some(reaction) = one_relationship(obs, "MFST", "4.9")? else {
        row["blocked"] =
            json!("No single structured reaction. Compare with the source separately.");
        return Ok(());
    };
    row["reaction"] = json!(attribute(only(reaction, "value")?, "displayName")?);
    let severity = if let Some(severity) = one_relationship(reaction, "SUBJ", "4.8")? {
        match attribute(only(severity, "value")?, "displayName")?
            .to_ascii_lowercase()
            .as_str()
        {
            "mild" => "Mild",
            "moderate" => "Moderate",
            "severe" => "Severe",
            _ => {
                row["blocked"] = json!("The reported severity requires separate review.");
                "Unknown"
            }
        }
    } else {
        "Unknown"
    };
    row["severity"] = json!(severity);
    Ok(())
}
fn problem(row: &mut Value, entry: Node<'_, '_>, is_allergy: bool) -> ApiResult<()> {
    let (outer, inner) = if is_allergy {
        ("4.30", "4.7")
    } else {
        ("4.3", "4.4")
    };
    let act = tag(entry, "act", outer)?;
    let link = only(act, "entryRelationship")?;
    if attribute(link, "typeCode")? != "SUBJ" {
        return Err(invalid());
    }
    let obs = tag(link, "observation", inner)?;
    if status(obs)? != "completed" {
        return Err(invalid());
    }
    let state = status(act)?;
    row["state"] = json!(format!("Concern · {state}"));
    if state != "active" {
        row["blocked"] = json!("This concern is not active. Review separately.")
    }
    dates(row, act, false)?;
    dates(row, obs, true)?;
    if is_allergy {
        allergy(row, obs)?
    } else {
        data(row, only(obs, "value")?)?
    }
    // A separately asserted clinical status needs its own interpretation.
    // Never use the concern status to override a resolved finding.
    if children(obs, "entryRelationship").any(|x| x.attribute("typeCode") != Some("MFST")) {
        row["blocked"] = json!("Related observations need separate review against the original.");
    }
    Ok(())
}
fn drug(row: &mut Value, entry: Node<'_, '_>) -> ApiResult<()> {
    let med = tag(entry, "substanceAdministration", "4.16")?;
    let state = status(med)?;
    row["state"] = json!(state);
    if state != "active" {
        row["blocked"] = json!("This medication activity is not active. Check the original.")
    }
    let product = only(only(med, "consumable")?, "manufacturedProduct")?;
    if !template(product, "4.23") {
        return Err(invalid());
    }
    data(row, only(only(product, "manufacturedMaterial")?, "code")?)?;
    dates(row, med, true)?;
    row["directions"] =
        json!("Review the original separately. Medication instructions are omitted.");
    Ok(())
}
fn line(entry: Node<'_, '_>, category: &str, number: usize) -> ApiResult<Value> {
    let mut row = json!({"line":number,"category":category,"blocked":"","verification":""});
    let mut negative = false;
    for n in entry.descendants().filter(|n| n.is_element()) {
        if n.tag_name().namespace() != Some(CDA) {
            return Err(invalid());
        }
        match n.attribute("negationInd") {
            Some("true" | "1") => negative = true,
            None | Some("false" | "0") => {}
            _ => return Err(invalid()),
        }
        if n.attribute("inversionInd")
            .is_some_and(|v| !matches!(v, "0" | "1" | "true" | "false"))
        {
            return Err(invalid());
        }
    }
    if category == "medication" {
        drug(&mut row, entry)?
    } else {
        problem(&mut row, entry, category == "allergy")?
    }
    if negative {
        row["blocked"] = json!("Negated statement. Check the original during the list review.");
    }
    Ok(row)
}
pub(super) fn sections(body: Node<'_, '_>) -> ApiResult<(Vec<Value>, usize)> {
    let mut seen = BTreeSet::new();
    let mut rows = vec![];
    let mut omitted = 0;
    for component in children(body, "component") {
        let section = only(component, "section")?;
        let tag = only(section, "code")?;
        let entries: Vec<_> = children(section, "entry").collect();
        let (category, required, optional) = match tag.attribute("code") {
            Some("48765-2") => ("allergy", "2.6.1", "2.6"),
            Some("11450-4") => ("condition", "2.5.1", "2.5"),
            Some("10160-0") => ("medication", "2.1.1", "2.1"),
            _ => {
                omitted += entries.len();
                continue;
            }
        };
        if attribute(tag, "codeSystem")? != LOINC
            || !seen.insert(category)
            || !(template(section, required) || template(section, optional))
            || children(section, "component").next().is_some()
            || (section.has_attribute("nullFlavor") && !entries.is_empty())
        {
            return Err(invalid());
        }
        for entry in entries {
            if rows.len() >= 100 {
                return Err(bad("Review up to 100 structured items at one time."));
            }
            rows.push(line(entry, category, rows.len() + 1)?);
        }
    }
    Ok((rows, omitted))
}
