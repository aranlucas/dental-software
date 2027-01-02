//! A conservative, single-payment subset of the 5010 X12 835 transaction.
//! Keep only matching and remittance evidence. Never retain the original
//! document, bank routing fields, addresses or contact segments.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Advice {
    pub reference: String,
    pub carrier: String,
    pub payee: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub payee_npi: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub payer_id: String,
    pub received_on: String,
    pub deposit_cents: i64,
    pub method: String,
    pub control: String,
    pub claims: Vec<Claim>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Claim {
    pub control: String,
    pub payer_reference: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub estimate_reference: String,
    pub status: String,
    pub patient: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subscriber: String,
    pub member_id: String,
    pub fee_cents: i64,
    pub payment_cents: i64,
    pub responsibility_cents: Option<i64>,
    pub service_date: String,
    pub lines: Vec<Line>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Line {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub professional: Option<exchange::professional::Terms>,
    pub code: String,
    pub service_date: String,
    pub fee_cents: i64,
    pub payment_cents: i64,
    pub deductible_cents: i64,
    pub contractual_cents: i64,
    pub control: String,
    pub adjustments: Vec<Adjustment>,
    pub remarks: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Adjustment {
    pub group: String,
    pub reason: String,
    pub amount_cents: i64,
}

use interchange::{day, field, money, required};
fn service(claim: &mut Option<Claim>) -> ApiResult<&mut Line> {
    claim
        .as_mut()
        .and_then(|q| q.lines.last_mut())
        .ok_or_else(|| {
            bad("A service segment is required. Claim-level adjustments need manual review.")
        })
}
fn adjustment(line: &mut Line, s: &[&str]) -> ApiResult<()> {
    let group = required(s, 1)?;
    if !matches!(group, "CO" | "PR" | "OA" | "PI") || s.len() < 4 || s.len() > 20 {
        return Err(bad("Unsupported adjustment. Review the EOB manually."));
    }
    let mut n = 2;
    while n < s.len() {
        let reason = required(s, n)?;
        let amount = money(required(s, n + 1)?)?;
        if !matches!(field(s, n + 2), "" | "0" | "1") || line.adjustments.len() >= 30 {
            return Err(bad("Unsupported adjustment quantity or count"));
        }
        if (group, reason) == ("PR", "1") {
            line.deductible_cents += amount
        }
        if (group, reason) == ("CO", "45") {
            line.contractual_cents += amount
        }
        line.adjustments.push(Adjustment {
            group: group.into(),
            reason: reason.into(),
            amount_cents: amount,
        });
        n += 3;
    }
    Ok(())
}
fn finish(claim: &mut Option<Claim>, a: &mut Advice) -> ApiResult<()> {
    let Some(mut q) = claim.take() else {
        return Ok(());
    };
    if q.lines.is_empty() || q.lines.len() > 100 || a.claims.len() >= 50 {
        return Err(bad("Use 1–100 services per claim, up to 50 claims"));
    }
    if q.lines.iter().any(|l| l.professional.is_some())
        && (local_id(&q.control).is_none()
            || q.lines
                .iter()
                .any(|l| l.professional.is_none() || local_id(&l.control).is_none()))
    {
        return Err(bad(
            "A professional payment needs the original claim and service controls and only professional lines.",
        ));
    }
    for key in std::iter::once(q.control.as_str()).chain(q.lines.iter().map(|l| l.control.as_str()))
    {
        if q.status != "25"
            && key.starts_with("ENAMEL-")
            && local_id(key).is_none_or(|n| n <= 0 || key != format!("ENAMEL-{n}"))
        {
            return Err(bad("Invalid Enamel claim or service control"));
        }
    }
    if a.claims
        .iter()
        .any(|previous| previous.control == q.control)
    {
        return Err(bad("Repeated claim control number"));
    }
    let mut billed = 0;
    let mut total = 0;
    let mut responsibility = 0;
    let common_day = q.service_date.clone();
    for l in &mut q.lines {
        if l.service_date.is_empty() {
            l.service_date = common_day.clone()
        }
        if q.service_date.is_empty() {
            q.service_date = l.service_date.clone()
        }
        if q.status == "25" {
            if !matches!(l.service_date.as_str(), "" | "1900-01-01")
                || !matches!(q.service_date.as_str(), "" | "1900-01-01")
                || l.payment_cents != 0
            {
                return Err(bad(
                    "A pricing response cannot report a service date or payment.",
                ));
            }
        } else if l.service_date.is_empty() || l.service_date != q.service_date {
            return Err(bad(
                "Every service must have the same known date within a claim",
            ));
        }
        let adjusted: i64 = l.adjustments.iter().map(|x| x.amount_cents).sum();
        if l.fee_cents != l.payment_cents + adjusted {
            return Err(bad(
                "Service payment and adjustments do not balance to the billed amount",
            ));
        }
        responsibility += l
            .adjustments
            .iter()
            .filter(|x| x.group == "PR")
            .map(|x| x.amount_cents)
            .sum::<i64>();
        billed += l.fee_cents;
        total += l.payment_cents;
    }
    if billed != q.fee_cents
        || total != q.payment_cents
        || q.responsibility_cents.is_some_and(|n| n != responsibility)
        || q.status == "4" && total != 0
    {
        return Err(bad(
            "Claim totals or patient responsibility do not match the services",
        ));
    }
    a.claims.push(q);
    Ok(())
}
pub(super) fn parse(content: &str) -> ApiResult<Advice> {
    read(content, false)
}
pub(super) fn pricing(content: &str) -> ApiResult<Advice> {
    read(content, true)
}
fn read(content: &str, pricing: bool) -> ApiResult<Advice> {
    let input = interchange::read(content, &["835"])?;
    let component = input.component;
    let mut a = Advice {
        control: input.control.into(),
        ..Advice::default()
    };
    let medical = input
        .rows
        .iter()
        .any(|s| field(s, 0) == "SVC" && field(s, 1).split(component).next() == Some("HC"));
    if medical && pricing {
        return Err(bad("Use a dental service for an estimate response."));
    }
    let mut claim = None;
    for s in &input.rows {
        match s[0] {
            "BPR" if a.method.is_empty() && claim.is_none() => {
                if field(s, 3) != "C" {
                    return Err(bad("Debits and reversals must be reviewed manually"));
                }
                a.deposit_cents = money(required(s, 2)?)?;
                if pricing
                    && (a.deposit_cents != 0
                        || field(s, 4) != "NON"
                        || !matches!(field(s, 1), "H" | "I"))
                {
                    return Err(bad("Choose an 835 pricing response with no payment."));
                }
                a.method = match field(s, 4) {
                    "CHK" => "check",
                    "ACH" => "eft",
                    "NON" if a.deposit_cents == 0 => "other",
                    _ => return Err(bad("Use a check, ACH credit or nonpayment remittance")),
                }
                .into();
                a.received_on = day(required(s, 16)?)?;
            }
            "TRN" if field(s, 1) == "1" && a.reference.is_empty() && claim.is_none() => {
                a.reference = required(s, 2)?.into()
            }
            "N1" if field(s, 1) == "PR" && a.carrier.is_empty() && claim.is_none() => {
                a.carrier = required(s, 2)?.into();
                if (pricing || medical) && (!field(s, 3).is_empty() || !field(s, 4).is_empty()) {
                    if field(s, 3) != "PI" {
                        return Err(bad("Check the payer identifier qualifier."));
                    }
                    a.payer_id = required(s, 4)?.into();
                }
            }
            "N1" if field(s, 1) == "PE" && a.payee.is_empty() && claim.is_none() => {
                a.payee = required(s, 2)?.into();
                if (pricing || medical) && (!field(s, 3).is_empty() || !field(s, 4).is_empty()) {
                    if field(s, 3) != "XX" {
                        return Err(bad("Check the payee identifier qualifier."));
                    }
                    a.payee_npi = required(s, 4)?.into();
                }
            }
            "CLP" => {
                finish(&mut claim, &mut a)?;
                let status = required(s, 2)?;
                if pricing && status != "25" {
                    return Err(bad(
                        "Only pricing responses with CLP status 25 can be reviewed here.",
                    ));
                }
                if !pricing && status == "25" {
                    return Err(bad(
                        "Open the matching Predetermination for pricing-only 835 responses. No funds were paid.",
                    ));
                }
                if !pricing && !matches!(status, "1" | "2" | "3" | "4" | "19" | "20" | "21") {
                    return Err(bad(
                        "Unsupported claim status. Reversals and special payments require manual review.",
                    ));
                }
                claim = Some(Claim {
                    control: required(s, 1)?.into(),
                    payer_reference: field(s, 7).into(),
                    status: status.into(),
                    fee_cents: money(required(s, 3)?)?,
                    payment_cents: money(required(s, 4)?)?,
                    responsibility_cents: if field(s, 5).is_empty() {
                        None
                    } else {
                        Some(money(field(s, 5))?)
                    },
                    ..Claim::default()
                });
            }
            "NM1" if matches!(field(s, 1), "QC" | "IL") => {
                let q = claim.as_mut().ok_or_else(|| bad("Missing claim"))?;
                if (pricing || medical)
                    && (field(s, 2) != "1" || (!field(s, 9).is_empty() && field(s, 8) != "MI"))
                {
                    return Err(bad("Check the member name and identifier qualifier."));
                }
                if (pricing || medical) && field(s, 1) == "IL" {
                    if !q.subscriber.is_empty() {
                        return Err(bad("Repeated subscriber identifier."));
                    }
                    q.subscriber = format!("{} {}", required(s, 4)?, required(s, 3)?);
                }
                if field(s, 1) == "QC" {
                    if !q.patient.is_empty() {
                        return Err(bad("Repeated patient identifier"));
                    }
                    q.patient = format!("{} {}", required(s, 4)?, required(s, 3)?)
                        .trim()
                        .to_string();
                }
                if field(s, 8) == "MI" {
                    let id = required(s, 9)?;
                    if !q.member_id.is_empty() && !equal(id, &q.member_id) {
                        return Err(bad("Conflicting member identifiers require manual review"));
                    }
                    q.member_id = id.into();
                }
            }
            "DTM" if matches!(field(s, 1), "232" | "233") => {
                let q = claim.as_mut().ok_or_else(|| bad("Missing claim date"))?;
                let date = day(required(s, 2)?)?;
                if !q.service_date.is_empty() && q.service_date != date {
                    return Err(bad("Multi-day claims require manual review"));
                }
                q.service_date = date;
            }
            "SVC" => {
                let q = claim
                    .as_mut()
                    .ok_or_else(|| bad("Missing claim for service"))?;
                let code = required(s, 1)?;
                let (value, professional) = if code.split(component).next() == Some("HC") {
                    let (code, terms) = exchange::professional::response_line(s, component, true)?;
                    (code, Some(terms))
                } else {
                    let (qualifier, value) = code
                        .split_once(component)
                        .ok_or_else(|| bad("Missing service code"))?;
                    if qualifier != "AD"
                        || value.is_empty()
                        || value.contains(component)
                        || !matches!(field(s, 5), "" | "1")
                        || !field(s, 6).is_empty() && field(s, 6) != code
                        || !matches!(field(s, 7), "" | "1")
                    {
                        return Err(bad(
                            "Use a single-unit dental service or the original professional code and units.",
                        ));
                    }
                    (value, None)
                };
                q.lines.push(Line {
                    code: value.to_uppercase(),
                    professional,
                    fee_cents: money(required(s, 2)?)?,
                    payment_cents: money(required(s, 3)?)?,
                    ..Line::default()
                });
            }
            "DTM" if field(s, 1) == "472" => {
                let l = service(&mut claim)?;
                if !l.service_date.is_empty() {
                    return Err(bad("Repeated service date"));
                }
                l.service_date = day(required(s, 2)?)?;
            }
            "CAS" if !pricing && s.iter().skip(2).step_by(3).any(|x| x.trim() == "101") => {
                return Err(bad("Anticipated benefits cannot be posted as payments."));
            }
            "CAS" => adjustment(service(&mut claim)?, s)?,
            "REF" if pricing && field(s, 1) == "G3" => {
                let q = claim
                    .as_mut()
                    .ok_or_else(|| bad("Missing predetermination"))?;
                let reference = required(s, 2)?;
                if !q.estimate_reference.is_empty() && q.estimate_reference != reference {
                    return Err(bad("Different estimate references require manual review."));
                }
                q.estimate_reference = reference.into();
            }
            "REF" if field(s, 1) == "6R" => {
                let l = service(&mut claim)?;
                if !l.control.is_empty() {
                    return Err(bad("Repeated line control"));
                }
                l.control = required(s, 2)?.into();
            }
            "LQ" => {
                let l = service(&mut claim)?;
                l.remarks.push(required(s, 2)?.into());
            }
            "PLB" => {
                return Err(bad(
                    "Provider-level adjustments require manual reconciliation",
                ));
            }
            "CUR" if field(s, 2) == "USD" => {}
            "N3" | "N4" | "PER" | "REF" | "NM1" | "LX" | "TS3" | "TS2" | "MIA" | "MOA" => {}
            "DTM" if matches!(field(s, 1), "050" | "405" | "036") => {}
            "AMT" if matches!(field(s, 1), "B6" | "AU" | "D8" | "F5" | "I") => {}
            _ => {
                return Err(bad(
                    "Unexpected or unsupported 835 segment. Review manually.",
                ));
            }
        }
    }
    finish(&mut claim, &mut a)?;
    if a.claims.is_empty()
        || a.carrier.is_empty()
        || a.reference.is_empty()
        || a.method.is_empty()
        || a.claims.iter().map(|c| c.lines.len()).sum::<usize>() > 500
    {
        return Err(bad(
            "Missing payment, trace, payer or claim information, or over 500 service lines",
        ));
    }
    if medical && (a.payer_id.is_empty() || a.payee_npi.is_empty() || a.payee.is_empty()) {
        return Err(bad(
            "Professional payments need the payer ID and payee name and NPI from the original file.",
        ));
    }
    if pricing && a.claims.len() != 1 {
        return Err(bad("Use one estimate response per transaction."));
    }
    if a.deposit_cents != a.claims.iter().map(|c| c.payment_cents).sum::<i64>() {
        return Err(bad("BPR deposit does not match claim payments"));
    }
    if a.received_on.as_str() > Local::now().date_naive().to_string().as_str()
        || a.claims.iter().any(|q| q.service_date > a.received_on)
    {
        return Err(bad("Check service and payment dates before importing"));
    }
    Ok(a)
}
