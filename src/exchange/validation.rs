//! The profile and claim data are local test values. Disallow delimiters,
//! line breaks and unreviewed substitutions before generating any segments.
use super::*;

pub(super) const PROFILE_KEYS: &[&str] = &[
    "sender",
    "receiver",
    "receiver_name",
    "payer_id",
    "organization",
    "tax_id",
    "billing_npi",
    "phone",
    "street",
    "city",
    "region",
    "zip",
    "dentist_given",
    "dentist_family",
    "dentist_npi",
    "taxonomy",
];

pub(crate) fn checked(s: &str, key: &str, max: usize) -> ApiResult<()> {
    if s.trim().is_empty()
        || s != s.trim()
        || s.len() > max
        || !s
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b" -.'&/,+()#".contains(&x))
    {
        return Err(bad(&format!(
            "Review {key}. Use 1–{max} plain letters, numbers and basic punctuation, without file separators."
        )));
    }
    Ok(())
}
fn value(v: &Value, key: &str, max: usize) -> ApiResult<()> {
    checked(v[key].as_str().unwrap_or(""), key, max)
}
fn digits(v: &Value, key: &str, lengths: &[usize]) -> ApiResult<()> {
    let s = text(v, key)?;
    if !lengths.contains(&s.len()) || !s.bytes().all(|x| x.is_ascii_digit()) {
        return Err(bad(&format!(
            "Use digits only and review the length of {key}"
        )));
    }
    Ok(())
}
fn name(v: &Value, given: &str, family: &str) -> ApiResult<()> {
    value(v, given, 35)?;
    value(v, family, 60)
}
pub(super) fn address(v: &Value) -> ApiResult<()> {
    value(v, "street", 55)?;
    value(v, "city", 30)?;
    value(v, "zip", 9)?;
    digits(v, "zip", &[5, 9])?;
    value(v, "region", 2)?;
    let state = text(v, "region")?;
    if state.len() != 2 || !state.bytes().all(|c| c.is_ascii_uppercase()) {
        return Err(bad("Use a two-letter uppercase state code"));
    }
    Ok(())
}
pub(crate) fn profile(v: &Value) -> ApiResult<()> {
    object(v, PROFILE_KEYS)?;
    for k in ["sender", "receiver", "payer_id"] {
        value(v, k, 15)?;
        let id = text(v, k)?;
        if id.len() < 2 || !id.bytes().all(|x| x.is_ascii_alphanumeric() || x == b'-') {
            return Err(bad("Use 2–15 letters, digits or hyphens for trading IDs"));
        }
    }
    value(v, "receiver_name", 60)?;
    value(v, "organization", 60)?;
    for (k, n) in [
        ("tax_id", 9),
        ("billing_npi", 10),
        ("dentist_npi", 10),
        ("phone", 10),
    ] {
        value(v, k, n)?;
        digits(v, k, &[n])?
    }
    value(v, "taxonomy", 10)?;
    if text(v, "taxonomy")?.len() != 10
        || !text(v, "taxonomy")?
            .bytes()
            .all(|b| b.is_ascii_alphanumeric())
    {
        return Err(bad("Enter a ten-character provider taxonomy"));
    }
    address(v)?;
    name(v, "dentist_given", "dentist_family")
}
pub(super) fn dental_code(s: &str) -> bool {
    s.len() == 5 && s.starts_with('D') && s.as_bytes()[1..].iter().all(|b| b.is_ascii_digit())
}
fn adjustments(raw: &Value, total: i64) -> ApiResult<()> {
    let entries = raw
        .as_array()
        .filter(|a| a.len() <= 12)
        .ok_or_else(|| bad("Enter up to 12 adjustments per prior payer"))?;
    let mut sum = 0;
    for item in entries {
        object(item, &["group", "reason", "amount_cents"])?;
        choice(item, "group", &["PR", "CO", "OA", "PI"])?;
        let code = text(item, "reason")?;
        if code.len() > 5 || !code.bytes().all(|i| i.is_ascii_alphanumeric()) {
            return Err(bad("Enter a valid prior adjustment reason code"));
        }
        let amount = integer(item, "amount_cents")?;
        if !(1..=100_000_000).contains(&amount) {
            return Err(bad("Use a positive adjustment amount"));
        }
        sum += amount;
    }
    if sum != total {
        return Err(bad(
            "Each earlier payment and its adjustments must equal the billed total",
        ));
    }
    Ok(())
}
fn prior(s: &Value, v: &Value) -> ApiResult<()> {
    let source = &s["prior"];
    let items = v["prior"]
        .as_array()
        .filter(|a| a.len() == source.as_array().map_or(0, Vec::len))
        .ok_or_else(|| bad("Review every earlier payer"))?;
    for (prior, earlier) in items.iter().zip(source.as_array().into_iter().flatten()) {
        object(
            prior,
            &[
                "enrollment_id",
                "payer_id",
                "given",
                "family",
                "response_date",
                "adjustments",
            ],
        )?;
        if prior["enrollment_id"] != earlier["enrollment_id"] {
            return Err(conflict("Earlier payer order changed"));
        }
        name(prior, "given", "family")?;
        value(prior, "payer_id", 15)?;
        if workflow::past_day(prior, "response_date")? < date(&s["packet"], "service_date")? {
            return Err(bad("Earlier payment date precedes the services"));
        }
        adjustments(
            &prior["adjustments"],
            integer(&s["packet"], "total_cents")? - integer(earlier, "paid_cents")?,
        )?;
    }
    Ok(())
}
pub(super) fn validate_source(packet: &Value, earlier: &[Value]) -> ApiResult<()> {
    value(packet, "carrier", 60)?;
    value(packet, "subscriber_id", 80)?;
    if date(packet, "dob").is_err() || date(packet, "dob")? > date(packet, "service_date")? {
        return Err(bad("Check date of birth on the patient record"));
    }
    if earlier.len() > 2 {
        return Err(bad(
            "Only primary through tertiary test files are supported. Use a manual packet for further payers.",
        ));
    }
    for payer in earlier {
        value(payer, "member_id", 80)?;
        value(payer, "carrier", 60)?;
    }
    let lines = packet["lines"]
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(|| bad("Use 1–100 services per claim"))?;
    if packet["professional"] == true {
        return Ok(());
    }
    for line in lines {
        let tooth = line["tooth"].as_str().unwrap_or("");
        let surfaces = line["surfaces"].as_str().unwrap_or("");
        if !tooth.is_empty() && !teeth::universal(tooth)
            || !surfaces.is_empty()
                && (tooth.is_empty()
                    || surfaces.len() > 5
                    || !surfaces.bytes().all(|b| b"MODIFBL".contains(&b)))
        {
            return Err(bad(
                "Check tooth and surface identifiers or use the manual claim packet",
            ));
        }
    }
    Ok(())
}
pub(super) fn details(s: &Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &[
            "given",
            "family",
            "subscriber_given",
            "subscriber_family",
            "street",
            "city",
            "region",
            "zip",
            "sex",
            "group",
            "codes",
            "prior",
            "assignment",
            "release",
            "authorization",
            "attachment_ref",
            "tooth_status_ids",
            "predetermination",
            "referral",
            "claim_note",
            "diagnoses",
            "professional",
        ],
    )?;
    name(v, "given", "family")?;
    name(v, "subscriber_given", "subscriber_family")?;
    address(v)?;
    choice(v, "sex", &["M", "F", "U"])?;
    choice(v, "assignment", &["Y", "N"])?;
    choice(v, "release", &["Y", "I"])?;
    for k in ["group", "authorization", "attachment_ref"] {
        if !workflow::optional(v, k)?.is_empty() {
            value(v, k, 30)?;
        }
    }
    let p = &s["packet"];
    supplement::validate(p, v)?;
    professional::details(p, v)?;
    coding::validate(p, v)?;
    if p["relationship"] == "self"
        && (v["given"] != v["subscriber_given"] || v["family"] != v["subscriber_family"])
    {
        return Err(bad(
            "Self coverage requires matching subscriber and patient names",
        ));
    }
    if let Some(r) = p["support"]["reference"].as_str()
        && workflow::optional(v, "attachment_ref")? != r
    {
        return Err(conflict("Use the reference recorded in Claim attachments."));
    }
    if p["attachments"]
        .as_array()
        .is_some_and(|items| !items.is_empty())
        && workflow::optional(v, "attachment_ref")?.is_empty()
    {
        return Err(bad(
            "Enter the separate attachment reference for these documents",
        ));
    }
    let services = p["lines"].as_array().unwrap();
    let codes = v["codes"]
        .as_array()
        .filter(|a| a.len() == services.len())
        .ok_or_else(|| bad("Review each service code"))?;
    for (line, code) in services.iter().zip(codes) {
        if p["professional"] == true {
            professional::line(line, code)?;
            continue;
        }
        line::validate(p, line, code)?;
        if line["procedure_id"] != integer(code, "procedure_id")?
            || !dental_code(text(code, "code")?)
            || code["code"] != text(code, "code")?
            || dental_code(text(line, "code")?) && line["code"] != code["code"]
        {
            return Err(bad(
                "Use a D and four digits per service. Existing dental codes must stay unchanged.",
            ));
        }
    }
    prior(s, v)
}
