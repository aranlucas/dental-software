//! Each signed visit records just the canals addressed that day. A named
//! canal points to its prior signed visit. The sequence survives a correction
//! while the immutable source id identifies what the clinician actually saw.
use super::*;
const DETAILS: &[(&str, &str)] = &[
    ("anesthesia", "Anesthesia"),
    ("isolation", "Isolation"),
    ("access", "Access"),
    ("irrigation", "Irrigation"),
    ("medication", "Medicament"),
    ("restoration", "Coronal restoration"),
    ("complications", "Complications"),
    ("procedure", "Treatment"),
];
const LENGTH_SOURCE: &[&str] = &[
    "working_length",
    "reference",
    "working_method",
    "length_file",
];
fn millimetres(row: &Value, key: &str) -> ApiResult<bool> {
    let s = optional(row, key)?;
    if s.is_empty() {
        return Ok(false);
    }
    let (whole, fraction) = s.split_once('.').map_or((s, None), |(w, f)| (w, Some(f)));
    if whole.is_empty()
        || whole.len() > 3
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || fraction
            .is_some_and(|f| f.is_empty() || f.len() > 2 || !f.bytes().all(|b| b.is_ascii_digit()))
        || !s.bytes().any(|b| matches!(b, b'1'..=b'9'))
        || row[key] != s
    {
        return Err(bad(
            "Use positive lengths in millimetres with up to three digits and two decimal places.",
        ));
    }
    Ok(true)
}
fn name(row: &Value) -> ApiResult<String> {
    let s = bounded(row, "name", 32, true)?;
    if row["name"] != s
        || !s.as_bytes()[0].is_ascii_alphanumeric()
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" -/_+.#".contains(&b))
        || s.contains("  ")
    {
        return Err(bad(
            "Use a short, distinct canal name beginning with a letter or number.",
        ));
    }
    Ok(s.to_ascii_uppercase())
}
fn row_summary(row: &Value) -> ApiResult<String> {
    let mut parts = vec![format!("{} · {}", text(row, "name")?, text(row, "status")?)];
    for (field, label) in [
        ("pulp", "Pulp"),
        ("reference", "Reference"),
        ("working_length", "Working length"),
        ("working_method", "Method"),
        ("length_file", "Measuring file"),
        ("instrument", "Instrument"),
        ("size", "Final size"),
        ("taper", "Taper"),
        ("preparation", "Preparation"),
        ("fill_length", "Obturation length"),
        ("material", "Material"),
        ("sealer", "Sealer"),
        ("technique", "Technique"),
        ("notes", "Notes"),
    ] {
        let value = bounded(
            row,
            field,
            if matches!(field, "preparation" | "notes") {
                1000
            } else {
                150
            },
            false,
        )?;
        if !value.is_empty() {
            parts.push(format!(
                "{label} {value}{}",
                if field.ends_with("_length") {
                    " mm"
                } else {
                    ""
                }
            ));
        }
    }
    if let Some(id) = row["previous_id"].as_i64() {
        parts.push(format!(
            "{} #{id}",
            if row["carried"] == true {
                "Lengths carried from"
            } else {
                "Prior entry"
            }
        ));
    }
    Ok(parts.join(" · "))
}
fn validate_row(c: &Connection, event: &Value, row: &mut Value) -> ApiResult<String> {
    object(
        row,
        &[
            "name",
            "status",
            "pulp",
            "reference",
            "working_length",
            "working_method",
            "length_file",
            "instrument",
            "size",
            "taper",
            "preparation",
            "fill_length",
            "material",
            "sealer",
            "technique",
            "notes",
            "previous_id",
            "carried",
        ],
    )?;
    let key = name(row)?;
    choice(
        row,
        "status",
        &["located", "measured", "prepared", "filled", "deferred"],
    )?;
    let status = text(row, "status")?;
    let measured = millimetres(row, "working_length")?;
    let filled = millimetres(row, "fill_length")?;
    if measured {
        text(row, "reference")?;
        text(row, "working_method")?;
    } else if matches!(status, "measured" | "prepared" | "filled")
        || ["reference", "working_method", "length_file"]
            .iter()
            .any(|k| row[*k].as_str().is_some_and(|s| !s.trim().is_empty()))
    {
        return Err(bad(
            "Enter a working length together with its reference and method.",
        ));
    }
    if status == "prepared"
        && ["size", "instrument", "preparation"]
            .iter()
            .all(|k| row[*k].as_str().is_none_or(|s| s.trim().is_empty()))
    {
        return Err(bad("Describe the preparation, instrument or final size."));
    }
    if status == "filled" {
        text(row, "technique")?;
        text(row, "material")?;
        text(row, "sealer")?;
    } else if filled
        || ["technique", "material", "sealer"]
            .iter()
            .any(|k| row[*k].as_str().is_some_and(|s| !s.trim().is_empty()))
    {
        return Err(bad("Choose filled to record obturation details."));
    }
    if status == "deferred" {
        text(row, "notes")?;
    }
    if row.get("carried").is_some_and(|v| !v.is_boolean()) {
        return Err(bad(
            "Indicate whether the length was carried from a prior visit.",
        ));
    }
    if !row["previous_id"].is_null() {
        let prior = on_patient(
            c,
            integer(event, "patient_id")?,
            EVENT,
            integer(row, "previous_id")?,
        )?;
        if prior["case_id"] != event["case_id"]
            || prior["void"] == true
            || prior["action"] != "treatment"
            || integer(&prior, "sequence")? >= integer(event, "sequence")?
        {
            return Err(bad("Choose an earlier treatment from this case."));
        }
        let original = prior["treatment"]["canals"]
            .as_array()
            .and_then(|a| {
                a.iter().find(|r| {
                    r["name"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&key))
                })
            })
            .ok_or_else(|| bad("Choose the same canal in the previous visit."))?;
        if row["carried"] == true
            && (!measured
                || LENGTH_SOURCE.iter().any(|k| {
                    original[*k].as_str().unwrap_or_default()
                        != row[*k].as_str().unwrap_or_default()
                }))
        {
            return Err(bad(
                "The carried measurements must match the signed source. Record a new measurement for a changed value.",
            ));
        }
        row["previous_sequence"] = prior["sequence"].clone();
    } else if row["carried"] == true {
        return Err(bad("Choose a source visit to reuse measurements."));
    }
    row_summary(row)
}
pub(super) fn capture(c: &Connection, raw: &Value, event: &mut Value) -> ApiResult<()> {
    object(
        raw,
        &[
            "approach",
            "procedure",
            "anesthesia",
            "isolation",
            "access",
            "irrigation",
            "medication",
            "restoration",
            "complications",
            "canals",
            "no_canals_reason",
        ],
    )?;
    choice(raw, "approach", &["initial", "retreatment", "other"])?;
    let mut details = vec![];
    for &(k, label) in DETAILS {
        let value = bounded(
            raw,
            k,
            if k == "procedure" { 3000 } else { 1000 },
            k == "procedure",
        )?;
        if !value.is_empty() {
            details.push(format!("{label} · {value}"));
        }
    }
    let mut treatment = raw.clone();
    let why = bounded(raw, "no_canals_reason", 500, false)?;
    let rows = treatment["canals"]
        .as_array_mut()
        .filter(|a| a.len() <= 16)
        .ok_or_else(|| bad("Use up to sixteen canal records in a visit."))?;
    if rows.is_empty() == why.is_empty() {
        return Err(bad(
            "Choose a canal or explain why there are no canal entries.",
        ));
    }
    let mut summaries = vec![];
    let mut names = BTreeSet::new();
    for row in rows.iter_mut() {
        if !names.insert(name(row)?) {
            return Err(bad("Use one entry for each canal at a visit."));
        }
        summaries.push(validate_row(c, event, row)?);
    }
    event["description"] = json!(format!(
        "{} · {} canal entries",
        text(raw, "approach")?,
        rows.len()
    ));
    event["endo_details"] = json!(details.join("\n"));
    event["canal_summary"] = if summaries.is_empty() {
        json!(format!("No canal entries · {why}"))
    } else {
        json!(summaries.join("\n"))
    };
    event["treatment"] = treatment;
    Ok(())
}
pub(super) fn apply(
    event: &Value,
    latest: &mut BTreeMap<String, Value>,
    pending: i64,
) -> ApiResult<()> {
    for row in event["treatment"]["canals"]
        .as_array()
        .ok_or_else(|| bad("Invalid canal history."))?
    {
        let key = name(row)?;
        let prior = latest.get(&key);
        let sequence = prior.and_then(|p| p["sequence"].as_i64());
        let id = prior.and_then(|p| p["event_id"].as_i64());
        if row["previous_sequence"].as_i64() != sequence
            || event["id"] == pending && row["previous_id"].as_i64() != id
        {
            return Err(conflict(
                "This canal has linked measurements. Keep its name and visit history, and start from the latest earlier entry.",
            ));
        }
        let carried_issue = prior
            .and_then(|p| p["review_event_id"].as_i64())
            .filter(|_| row["carried"] == true);
        if carried_issue.is_some() && event["id"] == pending {
            return Err(conflict(
                "The source of this carried measurement changed. Review the flagged visit or enter a new measurement.",
            ));
        }
        let review = carried_issue.or_else(|| {
            if row["previous_id"].as_i64() != id {
                event["id"].as_i64()
            } else {
                None
            }
        });
        latest.insert(key,json!({"name":row["name"],"status":row["status"],"sequence":event["sequence"],"event_id":event["id"],
          "service_date":event["service_date"],"source_corrected":review.is_some(),"review_event_id":review}));
    }
    Ok(())
}
