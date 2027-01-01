//! Area, anatomy and placement for one occurrence of a dental service.
//! The user reviews a limited clinical snapshot before producing a test file.
use super::*;
use workflow::optional;
const AREAS: &[&str] = &["", "00", "01", "02", "10", "20", "30", "40"];
pub(super) fn attach(registrations: &[Value], packet: &mut Value) -> ApiResult<()> {
    let pid = integer(packet, "patient_id")?;
    for line in packet["lines"]
        .as_array_mut()
        .ok_or_else(|| bad("Missing services"))?
    {
        let proc = integer(line, "procedure_id")?;
        if let Some(device) = registrations.iter().find(|d| {
            d["patient_id"] == pid
                && d["status"] != "void"
                && d["procedure_ids"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == proc))
        }) {
            line["prosthesis"] = json!({"registration_id":device["registration_id"],"prosthesis_id":device["id"],"placement":device["placement"],
               "prior_date":device["prior_date"],"placed_on":device["placed_on"],"arch":device["arch"],"kind":device["kind"],
               "sites":device["sites"],"supports":device["supports"]});
        }
    }
    Ok(())
}
fn group(tooth: &str) -> usize {
    if let Ok(n) = tooth.parse::<usize>() {
        if n > 50 { (n - 51) / 8 } else { (n - 1) / 8 }
    } else {
        (tooth.as_bytes()[0] - b'A') as usize / 5
    }
}
fn within(area: &str, site: &str) -> bool {
    if !teeth::universal(site) {
        return false;
    }
    let quadrant = group(site);
    match area {
        "" | "00" => true,
        "01" => quadrant < 2,
        "02" => quadrant >= 2,
        other => AREAS.get(4 + quadrant).is_some_and(|v| *v == other),
    }
}
pub(super) fn validate(p: &Value, line: &Value, code: &Value) -> ApiResult<()> {
    object(
        code,
        &[
            "procedure_id",
            "code",
            "area",
            "sites",
            "placement",
            "date_kind",
            "prior_date",
            "registration_id",
        ],
    )?;
    for key in ["area", "placement", "date_kind", "prior_date"] {
        if code.get(key).is_some() && code[key] != optional(code, key)? {
            return Err(bad("Check the format of the service line"));
        }
    }
    let area = optional(code, "area")?;
    if !AREAS.contains(&area) {
        return Err(bad("Choose a supported oral cavity area"));
    }
    let original = line["tooth"].as_str().unwrap_or("");
    if !original.is_empty() && !within(area, original) {
        return Err(bad("The oral area does not match the original tooth"));
    }
    let mut chosen = std::collections::BTreeSet::new();
    if let Some(raw) = code.get("sites") {
        let sites = raw
            .as_array()
            .filter(|a| a.len() <= 32)
            .ok_or_else(|| bad("Use up to 32 tooth identifiers on one service"))?;
        if !original.is_empty() && !sites.is_empty() {
            return Err(bad("The charted tooth and surfaces must remain unchanged"));
        }
        for value in sites {
            let site = value
                .as_str()
                .ok_or_else(|| bad("Choose Universal identifiers"))?;
            if !chosen.insert(site) || !within(area, site) {
                return Err(bad(
                    "Use distinct tooth identifiers within the selected area",
                ));
            }
        }
    }
    let placement = optional(code, "placement")?;
    let prior = optional(code, "prior_date")?;
    let kind = optional(code, "date_kind")?;
    if !matches!(placement, "" | "I" | "R" | "skip") {
        return Err(bad("Select an initial placement, a replacement or neither"));
    }
    if placement == "R" {
        if !matches!(kind, "actual" | "estimated")
            || prior.is_empty()
            || canonical_day(prior)? < date(p, "dob")?
            || canonical_day(prior)? > date(p, "service_date")?
        {
            return Err(bad(
                "Enter the actual or estimated prior placement date between birth and service",
            ));
        }
    } else if !prior.is_empty() || !kind.is_empty() {
        return Err(bad("Prior placement dates apply only to replacements"));
    }
    if let Some(prosthesis) = line.get("prosthesis") {
        if code["registration_id"] != prosthesis["registration_id"] {
            return Err(bad("Choose the current linked prosthesis registration"));
        }
        if placement != "skip"
            && match prosthesis["placement"].as_str() {
                Some("initial") => placement != "I",
                Some("replacement") => placement != "R",
                _ => placement.is_empty(),
            }
        {
            return Err(bad("Review the linked prosthesis placement before saving"));
        }
        let old = optional(prosthesis, "prior_date")?;
        let placed = optional(prosthesis, "placed_on")?;
        if placement == "R" && !old.is_empty() && (prior != old || kind != "actual")
            || !placed.is_empty() && !prior.is_empty() && prior > placed
        {
            return Err(bad(
                "Check the original placement date against the linked prosthesis",
            ));
        }
        let arch = text(prosthesis, "arch")?;
        let fits = match arch {
            "upper" => "01",
            "lower" => "02",
            _ => "00",
        };
        if matches!(
            (arch, area),
            ("upper", "02" | "30" | "40") | ("lower", "01" | "10" | "20" | "00") | ("upper", "00")
        ) {
            return Err(bad("Choose an area in the linked prosthesis arch"));
        }
        let covered = prosthesis["sites"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(prosthesis["supports"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        if !covered.is_empty() && !covered.iter().any(|s| within(area, s))
            || chosen
                .iter()
                .any(|s| !within(fits, s) || !covered.is_empty() && !covered.contains(s))
        {
            return Err(bad("Check submitted sites against the linked prosthesis"));
        }
    } else if placement == "skip" || code.get("registration_id").is_some() {
        return Err(bad("Review the current treatment link"));
    }
    Ok(())
}
pub(super) fn encode(
    out: &mut Vec<String>,
    line: &Value,
    code: &Value,
    amount: &str,
) -> ApiResult<()> {
    // SV306 is situational. Every service here represents a single occurrence.
    let mut sv = format!("SV3*AD:{}*{amount}", text(code, "code")?);
    let area = optional(code, "area")?;
    let placement = optional(code, "placement")?;
    let placement = if placement == "skip" { "" } else { placement };
    if !area.is_empty() || !placement.is_empty() {
        sv.push_str(&format!("**{area}"));
    }
    if !placement.is_empty() {
        sv.push_str(&format!("*{placement}"));
    }
    out.push(sv);
    let tooth = line["tooth"].as_str().unwrap_or("");
    if !tooth.is_empty() {
        let surfaces = line["surfaces"]
            .as_str()
            .unwrap_or("")
            .chars()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(":");
        out.push(if surfaces.is_empty() {
            format!("TOO*JP*{tooth}")
        } else {
            format!("TOO*JP*{tooth}*{surfaces}")
        });
    } else {
        for site in code["sites"].as_array().into_iter().flatten() {
            out.push(format!(
                "TOO*JP*{}",
                site.as_str()
                    .ok_or_else(|| bad("Missing tooth identifier"))?
            ));
        }
    }
    if placement == "R" {
        let qualifier = if code["date_kind"] == "estimated" {
            "139"
        } else {
            "441"
        };
        let date = canonical_day(text(code, "prior_date")?)?;
        out.push(format!("DTP*{qualifier}*D8*{}", date.format("%Y%m%d")));
    }
    Ok(())
}
