//! Record the clinician's findings verbatim. A missing response is
//! unrecorded, distinct from a test that produced no response.
use super::*;
const TESTS: &[(&str, &str)] = &[
    ("cold", "Cold"),
    ("heat", "Heat"),
    ("electric", "Electric pulp test"),
    ("percussion", "Percussion"),
    ("palpation", "Palpation"),
    ("bite", "Bite"),
    ("probing", "Probing"),
    ("mobility", "Mobility"),
    ("other", "Other findings"),
];
pub(super) fn capture(input: &Value, tooth: &str, entry: &mut Value) -> ApiResult<()> {
    object(
        input,
        &[
            "complaint",
            "course",
            "pain",
            "clinical",
            "radiographic",
            "pulpal",
            "apical",
            "tests",
            "no_tests_reason",
        ],
    )?;
    for key in ["complaint", "pulpal", "apical"] {
        bounded(
            input,
            key,
            if key == "complaint" { 1500 } else { 250 },
            true,
        )?;
    }
    for key in ["clinical", "course", "radiographic"] {
        bounded(input, key, 3000, false)?;
    }
    if !input["pain"].is_null() && !(0..=10).contains(&integer(input, "pain")?) {
        return Err(bad(
            "Use an integer pain score from 0 through 10 or leave it blank.",
        ));
    }
    let mut parts = vec![];
    let rows = input["tests"]
        .as_array()
        .filter(|a| a.len() <= 8)
        .ok_or_else(|| bad("Compare at most eight teeth, including the case tooth."))?;
    let why = bounded(input, "no_tests_reason", 500, false)?;
    if rows.is_empty() == why.is_empty() {
        return Err(bad(
            "Record results or give a reason why tests were omitted.",
        ));
    }
    let mut seen = BTreeSet::new();
    for row in rows {
        object(
            row,
            &[
                "tooth",
                "cold",
                "heat",
                "electric",
                "percussion",
                "palpation",
                "bite",
                "probing",
                "mobility",
                "other",
            ],
        )?;
        let site = text(row, "tooth")?;
        if !teeth::universal(site) || !seen.insert(site) {
            return Err(bad(
                "Enter each valid Universal tooth identifier only once.",
            ));
        }
        let mut findings = vec![];
        for &(key, title) in TESTS {
            let value = bounded(row, key, if key == "other" { 500 } else { 100 }, false)?;
            if !value.is_empty() {
                findings.push(format!("{title} {value}"))
            }
        }
        if findings.is_empty() {
            return Err(bad("Record a test or observation on each selected tooth."));
        }
        let role = if site == tooth {
            "Target"
        } else {
            "Comparison"
        };
        parts.push(format!("{role} #{site} · {}", findings.join(", ")));
    }
    if !rows.is_empty() && !seen.contains(tooth) {
        return Err(bad("Include a result on the case tooth."));
    }
    entry["test_summary"] = if parts.is_empty() {
        json!(format!("Tests omitted · {why}"))
    } else {
        json!(parts.join("\n"))
    };
    let mut details = vec![format!("Complaint · {}", text(input, "complaint")?)];
    if let Some(pain) = input["pain"].as_i64() {
        details.push(format!("Pain · {pain}/10"));
    }
    for (k, label) in [
        ("course", "History"),
        ("clinical", "Clinical findings"),
        ("radiographic", "Imaging findings"),
    ] {
        let value = optional(input, k)?;
        if !value.is_empty() {
            details.push(format!("{label} · {value}"))
        }
    }
    entry["endo_details"] = json!(details.join("\n"));
    entry["assessment"] = input.clone();
    entry["description"] = json!(format!(
        "Pulpal · {}\nApical · {}",
        text(input, "pulpal")?,
        text(input, "apical")?
    ));
    Ok(())
}
