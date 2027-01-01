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
    pub status: String,
    pub patient: String,
    pub member_id: String,
    pub fee_cents: i64,
    pub payment_cents: i64,
    pub responsibility_cents: Option<i64>,
    pub service_date: String,
    pub lines: Vec<Line>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Line {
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

fn money(s: &str) -> ApiResult<i64> {
    let (dollars, cents) = s.split_once('.').unwrap_or((s, ""));
    if dollars.is_empty()
        || !dollars.bytes().all(|b| b.is_ascii_digit())
        || cents.len() > 2
        || !cents.bytes().all(|b| b.is_ascii_digit())
        || s.ends_with('.')
    {
        return Err(bad(
            "Use nonnegative remittance amounts with up to two decimal places",
        ));
    }
    let value = format!("{dollars}{cents:0<2}")
        .parse::<i64>()
        .ok()
        .filter(|n| *n <= 5_000_000_000)
        .ok_or_else(|| bad("Remittance amount is out of range"))?;
    Ok(value)
}
fn day(s: &str) -> ApiResult<String> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad("Expected an eight-digit remittance date"));
    }
    NaiveDate::parse_from_str(s, "%Y%m%d")
        .map(|d| d.to_string())
        .map_err(|_| bad("Invalid remittance date"))
}
fn field<'a>(s: &[&'a str], i: usize) -> &'a str {
    s.get(i).copied().unwrap_or("").trim()
}
fn required<'a>(s: &[&'a str], i: usize) -> ApiResult<&'a str> {
    let value = field(s, i);
    if value.is_empty() || value.len() > 150 {
        return Err(bad("Missing or oversized remittance field"));
    }
    Ok(value)
}
fn number(s: &[&str], i: usize) -> ApiResult<usize> {
    required(s, i)?
        .parse::<usize>()
        .map_err(|_| bad("Invalid remittance control count"))
}
fn delimiters(raw: &str) -> ApiResult<(char, char, char, bool)> {
    let bytes = raw.as_bytes();
    let wrapped = raw.starts_with("ISA");
    let (element, component, terminator) = if wrapped && raw.len() >= 106 {
        (bytes[3] as char, bytes[104] as char, bytes[105] as char)
    } else if raw.starts_with("ST*835*") {
        ('*', ':', '~')
    } else {
        return Err(bad(
            "Select one 835 transaction beginning with an ISA envelope or ST*835",
        ));
    };
    if ![element, component, terminator]
        .iter()
        .all(|x| x.is_ascii_punctuation())
        || element == component
        || component == terminator
        || element == terminator
        || !raw.ends_with(terminator)
    {
        return Err(bad("Invalid element, component or segment separator"));
    }
    Ok((element, component, terminator, wrapped))
}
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
    for key in std::iter::once(q.control.as_str()).chain(q.lines.iter().map(|l| l.control.as_str()))
    {
        if key.starts_with("ENAMEL-")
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
        if l.service_date.is_empty() || l.service_date != q.service_date {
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
    let raw = content.trim();
    if content.len() > 1_000_000
        || raw.is_empty()
        || !raw
            .bytes()
            .all(|b| b.is_ascii_graphic() || matches!(b, b' ' | b'\n' | b'\r'))
    {
        return Err(bad("Choose one nonempty ASCII remittance up to 1 MB"));
    }
    let (element, component, end, wrapped) = delimiters(raw)?;
    let mut parts = vec![];
    for row in raw.split_terminator(end) {
        let row = row.trim_matches(['\n', '\r']);
        if row.is_empty()
            || row.len() > 2500
            || parts.len() >= 6000
            || row.contains(['\n', '\r'])
            || row.matches(element).count() > 40
        {
            return Err(bad("Invalid or oversized 835 segment"));
        }
        parts.push(row.split(element).collect::<Vec<_>>());
    }
    if parts.len() < 6 {
        return Err(bad("Incomplete 835 transaction"));
    }
    let mut segments = &parts[..];
    if wrapped {
        let (isa, gs, ge, iea) = (
            &parts[0],
            &parts[1],
            &parts[parts.len() - 2],
            &parts[parts.len() - 1],
        );
        if isa.len() != 17
            || field(isa, 12) != "00501"
            || field(isa, 15) != "T"
            || field(gs, 0) != "GS"
            || field(gs, 1) != "HP"
            || !matches!(field(gs, 8), "005010X221" | "005010X221A1")
            || field(ge, 0) != "GE"
            || field(iea, 0) != "IEA"
            || number(ge, 1)? != 1
            || number(iea, 1)? != 1
            || required(isa, 13)? != required(iea, 2)?
            || required(gs, 6)? != required(ge, 2)?
        {
            return Err(bad(
                "Use one test-mode 5010 835 group with matching interchange controls",
            ));
        }
        segments = &parts[2..parts.len() - 2];
    }
    let (st, se) = (&segments[0], segments.last().unwrap());
    if field(st, 0) != "ST"
        || field(st, 1) != "835"
        || !matches!(field(st, 3), "" | "005010X221" | "005010X221A1")
        || field(se, 0) != "SE"
        || number(se, 1)? != segments.len()
        || required(st, 2)? != required(se, 2)?
    {
        return Err(bad(
            "Expected one 835 with matching transaction number and segment count",
        ));
    }
    let mut a = Advice {
        control: required(st, 2)?.into(),
        ..Advice::default()
    };
    let mut claim = None;
    for s in &segments[1..segments.len() - 1] {
        match s[0] {
            "BPR" if a.method.is_empty() && claim.is_none() => {
                if field(s, 3) != "C" {
                    return Err(bad("Debits and reversals must be reviewed manually"));
                }
                a.deposit_cents = money(required(s, 2)?)?;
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
                a.carrier = required(s, 2)?.into()
            }
            "N1" if field(s, 1) == "PE" && a.payee.is_empty() && claim.is_none() => {
                a.payee = required(s, 2)?.into()
            }
            "CLP" => {
                finish(&mut claim, &mut a)?;
                let status = required(s, 2)?;
                if !matches!(status, "1" | "2" | "3" | "4" | "19" | "20" | "21") {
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
                let (qualifier, value) = code
                    .split_once(component)
                    .ok_or_else(|| bad("Missing dental service code"))?;
                if qualifier != "AD"
                    || value.is_empty()
                    || value.contains(component)
                    || !matches!(field(s, 5), "" | "1")
                    || !field(s, 6).is_empty() && field(s, 6) != code
                    || !matches!(field(s, 7), "" | "1")
                {
                    return Err(bad(
                        "Only single-unit dental services with an unchanged code are supported",
                    ));
                }
                q.lines.push(Line {
                    code: value.to_uppercase(),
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
            "CAS" => adjustment(service(&mut claim)?, s)?,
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
