//! Professional claims share the original charges, coverage order and file
//! lifecycle. Never create a second procedure to enter a medical cross-code.
use super::*;

pub(super) fn attach(c: &Connection, p: &mut Value) -> ApiResult<()> {
    if p.get("orthodontics").is_some() || p["support"]["paired"] == true {
        return Err(bad(
            "Use the dental file workflow for scheduled orthodontics and paired dental attachments.",
        ));
    }
    let pid = integer(p, "patient_id")?;
    p["professional"] = json!(true);
    for line in p["lines"]
        .as_array_mut()
        .ok_or_else(|| bad("Missing professional services."))?
    {
        let service = workflow::on_patient(c, pid, "procedures", integer(line, "procedure_id")?)?;
        if service["status"] != "completed"
            || !diagnosis::matches_service(line, &service)
            || service["fee_cents"] != line["fee_cents"]
        {
            return Err(conflict(
                "Review the original completed procedure and claim charge.",
            ));
        }
        line["medical_code"] = service["medical_code"].clone();
        line["provider"] = service["provider"].clone();
    }
    Ok(())
}

fn identifier(raw: &str, n: usize) -> bool {
    raw.len() == n
        && raw
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

pub(crate) fn medical_code(code: &str) -> bool {
    identifier(code, 5)
}

pub(super) fn line(source: &Value, v: &Value) -> ApiResult<()> {
    object(v, &["procedure_id", "code", "units", "modifiers", "reason"])?;
    let code = text(v, "code")?;
    if integer(v, "procedure_id")? != integer(source, "procedure_id")?
        || v["code"] != code
        || !medical_code(code)
    {
        return Err(bad(
            "Check the service order and use a five-character medical code with uppercase letters or digits.",
        ));
    }
    let reason = workflow::optional(v, "reason")?;
    if reason.len() > 300 || (source["medical_code"] != v["code"] && reason.is_empty()) {
        return Err(bad(
            "Explain a new or changed medical code in up to 300 bytes. This note stays internal.",
        ));
    }
    if !(1..=999).contains(&integer(v, "units")?) {
        return Err(bad(
            "Enter 1–999 service units. The charge is the line total.",
        ));
    }
    let modifiers = v["modifiers"]
        .as_array()
        .filter(|a| a.len() <= 4)
        .ok_or_else(|| bad("Choose up to four modifiers per service."))?;
    let mut unique = BTreeSet::new();
    for m in modifiers {
        let value = m.as_str().unwrap_or("");
        if !identifier(value, 2) || !unique.insert(value) {
            return Err(bad(
                "Enter distinct two-character modifiers using uppercase letters or digits.",
            ));
        }
    }
    Ok(())
}

fn npi(v: &Value) -> ApiResult<()> {
    let s = text(v, "npi")?;
    if v["npi"] != s || s.len() != 10 || !s.bytes().all(|c| c.is_ascii_digit()) {
        return Err(bad("Enter ten digits for the fictional provider NPI."));
    }
    Ok(())
}

pub(super) fn details(p: &Value, v: &Value) -> ApiResult<()> {
    if p["professional"] != true {
        return if v.get("professional").is_none() {
            Ok(())
        } else {
            Err(bad("Professional fields require a medical plan."))
        };
    }
    let info = &v["professional"];
    object(info, &["place", "referring", "facility", "onset"])?;
    if !matches!(
        info["place"].as_str(),
        Some("11" | "19" | "21" | "22" | "24" | "49" | "50" | "72")
    ) {
        return Err(bad("Select a supported place of service."));
    }
    if !v["predetermination"].is_null() && v["predetermination"] != ""
        || v.get("tooth_status_ids").is_some()
    {
        return Err(bad(
            "Do not include dental predeterminations or tooth status fields on a professional claim.",
        ));
    }
    if !info["referring"].is_null() {
        let r = &info["referring"];
        object(r, &["npi", "given", "family"])?;
        validation::checked(
            r["given"].as_str().unwrap_or(""),
            "referring provider given name",
            35,
        )?;
        validation::checked(
            r["family"].as_str().unwrap_or(""),
            "referring provider family name",
            60,
        )?;
        npi(r)?;
    }
    if !info["facility"].is_null() {
        let x = &info["facility"];
        object(x, &["npi", "name", "street", "city", "region", "zip"])?;
        validation::checked(x["name"].as_str().unwrap_or(""), "service facility", 60)?;
        npi(x)?;
        validation::address(x)?;
    } else if info["place"] != "11" {
        return Err(bad(
            "Review the service facility for a visit outside the billing office.",
        ));
    }
    if info.get("onset").is_some() && info["onset"] != "" {
        let d = canonical_day(info["onset"].as_str().unwrap_or(""))?;
        if d > date(p, "service_date")? || d < date(p, "dob")? {
            return Err(bad(
                "Check the onset date against the patient’s birth and service dates.",
            ));
        }
    }
    if v["diagnoses"].as_array().is_none_or(|d| d.is_empty())
        || !p["lines"].as_array().is_some_and(|lines| {
            lines
                .iter()
                .any(|l| l["coding"]["codes"][0] == v["diagnoses"][0])
        })
    {
        return Err(bad(
            "Select a signed primary diagnosis first and include a primary diagnosis for every service.",
        ));
    }
    Ok(())
}

pub(super) fn encode_line(
    s: &mut Vec<String>,
    service: &Value,
    code: &Value,
    pointers: &str,
    amount: &str,
) -> ApiResult<()> {
    if pointers.is_empty() {
        return Err(bad("Each service requires a signed diagnosis pointer."));
    }
    let mut id = format!("HC:{}", text(code, "code")?);
    for m in code["modifiers"]
        .as_array()
        .ok_or_else(|| bad("Check the service modifiers."))?
    {
        id.push(':');
        id.push_str(m.as_str().ok_or_else(|| bad("Invalid modifier."))?);
    }
    s.push(format!(
        "SV1*{id}*{amount}*UN*{}***{pointers}",
        integer(code, "units")?
    ));
    s.push(format!(
        "DTP*472*D8*{}",
        text(service, "service_date")?.replace('-', "")
    ));
    Ok(())
}
// Keep the service terms with each professional line through both 277
// review and 835 allocation. Absence on a legacy record means dental.
#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
pub(crate) struct Terms {
    pub(crate) modifiers: Vec<String>,
    pub(crate) units: i64,
}
impl Terms {
    pub(crate) fn matches(&self, v: &Value) -> bool {
        v["units"] == self.units && v["modifiers"] == json!(self.modifiers)
    }
}

fn units(raw: &str) -> ApiResult<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|n| (1..=999).contains(n) && n.to_string() == raw)
        .ok_or_else(|| bad("Check the original number of professional service units."))
}

pub(crate) fn response_line<'a>(
    s: &[&'a str],
    sep: char,
    advice: bool,
) -> ApiResult<(&'a str, Terms)> {
    use interchange::{field, required};
    let id = required(s, 1)?;
    let mut parts = id.split(sep);
    let qualifier = parts.next().unwrap_or_default();
    let code = parts.next().unwrap_or_default();
    let modifiers: Vec<_> = parts.map(str::to_string).collect();
    if qualifier != "HC"
        || !medical_code(code)
        || modifiers.len() > 4
        || modifiers.iter().any(|m| !identifier(m, 2))
        || modifiers.iter().collect::<BTreeSet<_>>().len() != modifiers.len()
        || !field(s, 4).is_empty()
        || s.iter().skip(8).any(|x| !x.is_empty())
        || !(field(s, 6).is_empty() || advice && field(s, 6) == id)
        || !advice && !field(s, 5).is_empty()
    {
        return Err(bad(
            "Check the original professional procedure, modifiers and units. Repriced codes need manual review.",
        ));
    }
    let n = match (field(s, 5), field(s, 7)) {
        ("", "") => 1,
        ("", original) | (original, "") => units(original)?,
        ("0", original) if advice && interchange::money(required(s, 3)?)? == 0 => units(original)?,
        (paid, original) if paid == original => units(original)?,
        _ => {
            return Err(bad(
                "Review changed professional service quantities manually.",
            ));
        }
    };
    Ok((
        code,
        Terms {
            modifiers,
            units: n,
        },
    ))
}

pub(crate) fn recorded(c: &Connection, claim: &Value) -> ApiResult<Value> {
    let Some(id) = claim["exchange_file_id"].as_i64() else {
        return Err(bad("Select a recorded professional test submission."));
    };
    let f = record(c, FILE, id)?;
    if f["status"] != "recorded"
        || f["profile"]["format"] != "837P"
        || f["profile"]["plan_id"] != claim["plan_id"]
        || f["items"].as_array().is_none_or(|a| {
            !a.iter().any(|i| {
                let p = &i["source"]["packet"];
                p["professional"] == true
                    && p["claim_id"] == claim["id"]
                    && p["patient_id"] == claim["patient_id"]
                    && p["total_cents"] == claim["total_cents"]
                    && i["values"]["codes"] == claim["export_codes"]
            })
        })
    {
        return Err(conflict(
            "Check the recorded professional file and current claim.",
        ));
    }
    Ok(f["profile"].clone())
}
