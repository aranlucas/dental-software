//! Read one matched claim response. Never route X214 acknowledgments here.
//! Reported payments provide follow-up evidence only.
use super::*;
use interchange::{day, field, money, required};
fn match_name(
    s: &[&str],
    label: &str,
    kind: &str,
    name: &str,
    qualifier: &str,
    id: &str,
) -> ApiResult<()> {
    if field(s, 0) != "NM1"
        || field(s, 1) != label
        || field(s, 2) != kind
        || !field(s, 3).eq_ignore_ascii_case(name)
        || field(s, 8) != qualifier
        || field(s, 9) != id
    {
        return Err(bad(
            "The response name, identifier or qualifier does not match this inquiry.",
        ));
    }
    Ok(())
}
struct Reader<'a> {
    rows: &'a [Vec<&'a str>],
}
impl<'a> Reader<'a> {
    fn next(&mut self) -> ApiResult<&'a [&'a str]> {
        let (s, more) = self
            .rows
            .split_first()
            .ok_or_else(|| bad("The claim response is incomplete."))?;
        self.rows = more;
        Ok(s)
    }
    fn peek(&self) -> &str {
        self.rows.first().map_or("", |s| s[0])
    }
    fn level(&mut self, id: &str, parent: &str, role: &str, children: bool) -> ApiResult<()> {
        let s = self.next()?;
        if field(s, 0) != "HL"
            || field(s, 1) != id
            || field(s, 2) != parent
            || field(s, 3) != role
            || (children && field(s, 4) != "1")
            || (!children && !matches!(field(s, 4), "" | "0"))
        {
            return Err(bad(
                "Use a single response with the matching payer, receiver, provider and patient hierarchy.",
            ));
        }
        Ok(())
    }
    fn names(&mut self, q: &Value) -> ApiResult<()> {
        let d = &q["details"];
        let p = &q["route"];
        self.level("1", "", "20", true)?;
        match_name(
            self.next()?,
            "PR",
            "2",
            text(q, "carrier")?,
            "PI",
            text(p, "payer_id")?,
        )?;
        self.level("2", "1", "21", true)?;
        match_name(
            self.next()?,
            "41",
            "2",
            text(p, "organization")?,
            "46",
            text(p, "sender")?,
        )?;
        self.level("3", "2", "19", true)?;
        match_name(
            self.next()?,
            "1P",
            "2",
            text(p, "organization")?,
            "XX",
            text(p, "billing_npi")?,
        )?;
        let dependent = q["relationship"] != "self";
        self.level("4", "3", "22", dependent)?;
        let member = text(q, "member")?;
        if dependent {
            let s = self.next()?;
            match_name(s, "IL", "1", text(d, "subscriber_family")?, "MI", member)?;
            if !field(s, 4).eq_ignore_ascii_case(text(d, "subscriber_given")?) {
                return Err(bad("The response subscriber does not match."));
            }
            self.level("5", "4", "23", false)?;
        }
        if self.peek() == "DMG" {
            let s = self.next()?;
            if field(s, 1) != "D8"
                || day(required(s, 2)?)? != q["dob"]
                || (!field(s, 3).is_empty() && d["sex"] != field(s, 3))
            {
                return Err(bad("The patient details have changed."));
            }
        }
        let s = self.next()?;
        let (key, qualifier, id) = if dependent {
            ("QC", "", "")
        } else {
            ("IL", "MI", member)
        };
        match_name(s, key, "1", text(d, "family")?, qualifier, id)?;
        if !field(s, 4).eq_ignore_ascii_case(text(d, "given")?) {
            return Err(bad("Patient first name does not match."));
        }
        let trn = self.next()?;
        if field(trn, 0) != "TRN" || field(trn, 1) != "2" || q["trace"] != field(trn, 2) {
            return Err(bad("Match the original inquiry trace."));
        }
        Ok(())
    }
}
fn period(s: &[&str], q: &Value) -> ApiResult<()> {
    let v = required(s, 3)?;
    let (a, b) = match field(s, 2) {
        "D8" => (v, v),
        "RD8" => v
            .split_once('-')
            .ok_or_else(|| bad("Missing service date range."))?,
        _ => return Err(bad("Review the service dates.")),
    };
    if field(s, 1) != "472" || a != b || day(a)? != q["service_date"] {
        return Err(bad("The service period does not match this claim."));
    }
    Ok(())
}
fn classification(cat: &str) -> ApiResult<&'static str> {
    let name = match cat {
        "A0" => "forwarded",
        "A1" => "received by payer",
        "A2" => "accepted for review",
        "A5" => "split claim",
        "A3" | "A6" | "A7" | "A8" => "rejected",
        "A4" | "D0" => "not found",
        "P0" | "P1" | "P2" => "pending",
        "P3" => "pending provider information",
        "P4" => "pending patient information",
        "P5" => "administrative hold",
        "F2" => "denied",
        "F1" => "payment reported",
        "F0" => "finalized",
        "F3" => "revised",
        "F3F" => "finalized and forwarded",
        "F3N" => "finalized without forwarding",
        "F4" => "finalized without further payment",
        "F5" => "cannot process",
        "R0" | "R1" | "R3" | "R4" | "R5" | "R6" | "R7" | "R8" | "R9" | "R10" | "R11" | "R12"
        | "R13" | "R14" | "R15" | "R16" | "R17" => "information requested",
        "E0" | "E1" | "E2" | "E3" | "E4" => "inquiry error",
        _ => return Err(bad("An unfamiliar claim status needs manual follow-up.")),
    };
    Ok(name)
}
fn status(s: &[&str], sep: char, since: &str, until: &str, fee: i64) -> ApiResult<Value> {
    let coded = required(s, 1)?;
    let codes = coded.split(sep).collect::<Vec<_>>();
    if !(2..=3).contains(&codes.len())
        || codes
            .iter()
            .any(|x| x.is_empty() || x.len() > 6 || !x.bytes().all(|c| c.is_ascii_alphanumeric()))
        || s.len() > 10
    {
        return Err(bad("Use one simple claim status code per STC segment."));
    }
    let state = classification(codes[0])?;
    let when = day(required(s, 2)?)?;
    if when.as_str() < since || when.as_str() > until {
        return Err(bad(
            "Status date outside the service and response interval.",
        ));
    }
    let charge = if field(s, 4).is_empty() {
        None
    } else {
        Some(money(required(s, 4)?)?)
    };
    let paid = if field(s, 5).is_empty() {
        None
    } else {
        Some(money(required(s, 5)?)?)
    };
    if charge.is_some_and(|n| n != fee) || paid.is_some_and(|n| n > fee) {
        return Err(bad("Check reported service charges and payments."));
    }
    let paid_on = if field(s, 6).is_empty() {
        None
    } else {
        Some(day(required(s, 6)?)?)
    };
    let check_date = if field(s, 8).is_empty() {
        None
    } else {
        Some(day(required(s, 8)?)?)
    };
    Ok(
        json!({"category":codes[0],"code":codes[1],"entity":codes.get(2),"status":state,"as_of":when,"charge_cents":charge,
        "reported_cents":paid,"remittance_date":paid_on,"check_date":check_date}),
    )
}
fn service(q: &Value, reader: &mut Reader, sep: char, until: &str) -> ApiResult<Value> {
    let svc = reader.next()?;
    let item = required(svc, 1)?;
    let (code, terms) = if q["format"] == "837P" {
        let (code, terms) = professional::response_line(svc, sep, false)?;
        (code, Some(terms))
    } else {
        let code = item
            .split_once(sep)
            .filter(|(a, _)| *a == "AD")
            .map(|(_, b)| b)
            .ok_or_else(|| bad("Expected a dental code."))?;
        if !validation::dental_code(code)
            || !matches!(field(svc, 7), "" | "1")
            || !matches!(field(svc, 5), "" | "1")
            || !field(svc, 6).is_empty()
        {
            return Err(bad("Check the single-unit dental service."));
        }
        (code, None)
    };
    let fee = money(required(svc, 2)?)?;
    let paid = if field(svc, 3).is_empty() {
        None
    } else {
        Some(money(required(svc, 3)?)?)
    };
    if paid.is_some_and(|n| n > fee) {
        return Err(bad("Check the reported service payment."));
    }
    let mut control = None;
    let mut states = vec![];
    let mut dated = false;
    while !matches!(reader.peek(), "" | "SVC") {
        let s = reader.next()?;
        match s[0] {
            "STC" if states.len() < 12 => {
                let entry = status(s, sep, text(q, "service_date")?, until, fee)?;
                if let (Some(x), Some(y)) = (paid, entry["reported_cents"].as_i64())
                    && x != y
                {
                    return Err(bad("Conflicting reported service payments."));
                }
                states.push(entry);
            }
            "REF" if field(s, 1) == "FJ" && control.is_none() => control = Some(required(s, 2)?),
            "DTP" if !dated => {
                period(s, q)?;
                dated = true;
            }
            _ => return Err(bad("Review the service status or line control manually.")),
        }
    }
    if states.is_empty() || !dated {
        return Err(bad("Each reported line needs a status and service date."));
    }
    let lines = q["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing claim lines."))?;
    let mut matches = lines.iter().filter(|l| {
        l["code"] == code
            && terms.as_ref().is_none_or(|t| t.matches(&l["professional"]))
            && l["fee_cents"] == fee
            && control.is_none_or(|s| s == format!("ENAMEL-{}", l["procedure_id"]))
    });
    let selected = matches
        .next()
        .ok_or_else(|| bad("The reported procedure, charge or line control changed."))?;
    if matches.next().is_some() {
        return Err(bad("Repeated services require original line controls."));
    }
    let mut line = json!({"procedure_id":selected["procedure_id"],"code":code,"fee_cents":fee,"reported_cents":paid,"states":states});
    if let Some(terms) = terms {
        line["professional"] = json!(terms);
    }
    Ok(line)
}
pub(super) fn parse(q: &Value, sent_on: &str, content: &str) -> ApiResult<Value> {
    let packet = interchange::read_status(content)?;
    let p = &q["route"];
    if !packet.sender.is_empty()
        && (packet.sender != p["receiver"] || packet.receiver != p["sender"])
    {
        return Err(bad("The interchange parties do not match this request."));
    }
    let mut reader = Reader { rows: &packet.rows };
    let bht = reader.next()?;
    let when = day(required(bht, 4)?)?;
    let time = required(bht, 5)?;
    if field(bht, 0) != "BHT"
        || field(bht, 1) != "0010"
        || field(bht, 2) != "08"
        || !matches!(field(bht, 6), "DG" | "")
        || when.as_str() < sent_on
        || when > Local::now().date_naive().to_string()
        || !matches!(time.len(), 4 | 6)
        || chrono::NaiveTime::parse_from_str(time, if time.len() == 4 { "%H%M" } else { "%H%M%S" })
            .is_err()
    {
        return Err(bad(
            "Check the 277 response type and date against the handoff.",
        ));
    }
    let response = required(bht, 3)?;
    reader.names(q)?;
    let (mut control, mut ej, mut dated) = (None, false, false);
    let mut states = vec![];
    let mut lines = vec![];
    let mut used = BTreeSet::new();
    let fee = integer(q, "fee_cents")?;
    while !reader.peek().is_empty() {
        if reader.peek() == "SVC" && lines.len() < 100 {
            let line = service(q, &mut reader, packet.component, &when)?;
            if !used.insert(integer(&line, "procedure_id")?) {
                return Err(bad("Repeated service status."));
            }
            lines.push(line);
            continue;
        }
        let s = reader.next()?;
        match s[0] {
            "STC" if states.len() < 12 => states.push(status(
                s,
                packet.component,
                text(q, "service_date")?,
                &when,
                fee,
            )?),
            "REF" if field(s, 1) == "1K" && control.is_none() => {
                let number = required(s, 2)?;
                let expected = workflow::optional(&q["details"], "payer_control")?;
                if !expected.is_empty() && number != expected {
                    return Err(bad("The payer claim control does not match."));
                }
                control = Some(number)
            }
            "REF" if field(s, 1) == "EJ" && !ej => {
                if required(s, 2)? != format!("ENAMEL-{}", q["claim_id"]) {
                    return Err(bad("Check the patient account control."));
                }
                ej = true;
            }
            "DTP" if !dated => {
                period(s, q)?;
                dated = true;
            }
            _ => {
                return Err(bad(
                    "Choose one claim response without split, repeated or unsupported details.",
                ));
            }
        }
    }
    let expected = workflow::optional(&q["details"], "payer_control")?;
    if states.is_empty()
        || (!dated && lines.is_empty())
        || (!expected.is_empty() && control.is_none())
        || (!ej && expected.is_empty() && !states.iter().any(|x| x["charge_cents"].is_number()))
    {
        return Err(bad(
            "Match the response to the original claim using its dates and an amount or control.",
        ));
    }
    Ok(
        json!({"date":when,"control":packet.control,"number":response,"payer_control":control,"states":states,"lines":lines,
        "digest":sha256_hex(content.trim())}),
    )
}
