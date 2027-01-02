//! Optional excerpts in the existing professional packet. Rebuild on
//! every print, download or access. Only the selected clinical fields
//! enter the recipient's message, never staff notes or internal identifiers.
use super::*;
fn stale() -> ApiError {
    conflict(
        "The linked case or its selected findings changed. Review the current record and prepare the letter again.",
    )
}
fn canal_lines(c: &Connection, case: &Value) -> ApiResult<String> {
    let mut parts = vec![];
    for edge in case["canals"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(stale)?
    {
        if edge["source_corrected"] == true {
            return Err(conflict(
                "Review changed measurement sources before including canal details.",
            ));
        }
        let e = on_patient(
            c,
            integer(case, "patient_id")?,
            EVENT,
            integer(edge, "event_id")?,
        )?;
        let entry = e["treatment"]["canals"]
            .as_array()
            .and_then(|rs| rs.iter().find(|r| r["name"] == edge["name"]))
            .ok_or_else(stale)?;
        let mut line = vec![format!(
            "{} · {} · {}",
            text(&e, "service_date")?,
            text(entry, "name")?,
            text(entry, "status")?
        )];
        for (k, label, unit) in [
            ("working_length", "Working length", " mm"),
            ("reference", "Reference", ""),
            ("size", "Final size", ""),
            ("fill_length", "Obturation length", " mm"),
            ("material", "Material", ""),
            ("sealer", "Sealer", ""),
            ("technique", "Technique", ""),
        ] {
            let value = optional(entry, k)?;
            if !value.is_empty() {
                line.push(format!("{label} {value}{unit}"));
            }
        }
        parts.push(line.join(" · "));
    }
    Ok(parts.join("\n"))
}
pub(crate) fn message(c: &Connection, r: &Value, q: &Value) -> ApiResult<String> {
    let body = text(q, "message")?;
    let Some(option) = q.get("endodontics") else {
        return Ok(body.into());
    };
    object(option, &["case_id", "revision", "sections"])?;
    let pid = integer(q, "patient_id")?;
    let id = integer(option, "case_id")?;
    let case = on_patient(c, pid, CASE, id)?;
    check_revision(&case, option)?;
    let tooth = text(&case, "tooth")?;
    let all = events(c, id)?;
    let visible = all.values().filter(|e| e["void"] != true);
    if case["stage"] == "void"
        || !visible.clone().any(|e| e["referral_id"] == r["id"])
        || r["tooth"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s != tooth)
    {
        return Err(stale());
    }
    let mut sections = BTreeSet::new();
    for name in option["sections"]
        .as_array()
        .filter(|s| !s.is_empty() && s.len() <= 6)
        .ok_or_else(|| bad("Select which case findings to share."))?
    {
        let key = name.as_str().ok_or_else(stale)?;
        if !matches!(
            key,
            "assessment" | "treatment" | "canals" | "outcome" | "report_note" | "plan"
        ) || !sections.insert(key)
        {
            return Err(bad("Select each supported section once."));
        }
    }
    let latest = |key: &str| {
        visible
            .clone()
            .rev()
            .find(|e| e["action"] == key)
            .ok_or_else(stale)
    };
    let mut lines = vec![
        body.to_string(),
        format!("Endodontic care · Tooth #{tooth}"),
    ];
    if sections.contains("assessment") {
        let e = latest("assessment")?;
        lines.push(format!(
            "Assessment · {}\n{}",
            text(e, "service_date")?,
            text(e, "description")?
        ));
    }
    if sections.contains("treatment") {
        let e = latest("treatment")?;
        lines.push(format!(
            "Latest treatment · {}\n{}",
            text(e, "service_date")?,
            text(&e["treatment"], "procedure")?
        ));
    }
    if sections.contains("canals") {
        lines.push(format!(
            "Latest measurements and materials by canal\n{}",
            canal_lines(c, &case)?
        ));
    }
    if sections.contains("outcome") {
        let e = latest("review")?;
        lines.push(format!(
            "Review · {}\n{}",
            text(e, "service_date")?,
            text(e, "description")?
        ));
    }
    if sections.contains("report_note") {
        let e = latest("review")?;
        if e["referral_id"] != r["id"] {
            return Err(bad("The latest office note must name this referral."));
        }
        lines.push(format!(
            "Note for the referring office · {}\n{}",
            text(e, "service_date")?,
            text(&e["review"], "report_note")?
        ));
    }
    if sections.contains("plan") {
        let mut plan = format!(
            "Plan · {}\n{}",
            text(&case, "service_date")?,
            text(&case, "plan")?
        );
        if let Some(date) = case["next_date"].as_str().filter(|s| !s.is_empty()) {
            plan.push_str(&format!("\nReview date · {date}"));
        }
        lines.push(plan);
    }
    let result = lines.join("\n\n");
    if result.len() > 20_000 {
        return Err(bad("Shorten the letter or select fewer case sections."));
    }
    Ok(result)
}
