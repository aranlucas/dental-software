//! Deterministic test-mode dental and professional claim interchange. A frozen batch keeps
//! its assigned controls and exact content even after the directory changes.
use super::*;
fn money(amount: i64) -> String {
    format!("{}.{:02}", amount / 100, amount % 100)
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}
fn rel(k: &str) -> &'static str {
    match k {
        "self" => "18",
        "spouse" => "01",
        "child" => "19",
        _ => "G8",
    }
}
fn level(index: usize) -> &'static str {
    ["P", "S", "T"][index]
}
fn address(lines: &mut Vec<String>, v: &Value) {
    lines.push(format!("N3*{}", field(v, "street")));
    lines.push(format!(
        "N4*{}*{}*{}",
        field(v, "city"),
        field(v, "region"),
        field(v, "zip")
    ));
}
fn person(lines: &mut Vec<String>, v: &Value, patient: &Value) {
    address(lines, v);
    lines.push(format!(
        "DMG*D8*{}*{}",
        field(patient, "dob").replace('-', ""),
        field(v, "sex")
    ));
}
fn identify(lines: &mut Vec<String>, family: &str, given: &str, member: &str) {
    lines.push(format!("NM1*IL*1*{family}*{given}****MI*{member}"));
}
fn previous(lines: &mut Vec<String>, pos: usize, source: &Value, entry: &Value) -> ApiResult<()> {
    lines.push(format!(
        "SBR*{}*{}*******CI",
        level(pos),
        rel(field(source, "relationship"))
    ));
    for item in entry["adjustments"].as_array().unwrap() {
        lines.push(format!(
            "CAS*{}*{}*{}",
            text(item, "group")?,
            text(item, "reason")?,
            money(integer(item, "amount_cents")?)
        ));
    }
    lines.push(format!("AMT*D*{}", money(integer(source, "paid_cents")?)));
    lines.push("OI***Y***I".into());
    identify(
        lines,
        field(entry, "family"),
        field(entry, "given"),
        field(source, "member_id"),
    );
    lines.push(format!(
        "NM1*PR*2*{}*****PI*{}",
        text(source, "carrier")?,
        text(entry, "payer_id")?
    ));
    lines.push(format!(
        "DTP*573*D8*{}",
        text(entry, "response_date")?.replace('-', "")
    ));
    Ok(())
}
fn transaction(
    set: usize,
    date: &str,
    time: &str,
    control: &str,
    profile: &Value,
    review: &Value,
) -> ApiResult<Vec<String>> {
    let p = &review["source"]["packet"];
    let details = &review["values"];
    let earlier = review["source"]["prior"].as_array().unwrap();
    let medical = p["professional"] == true;
    let version = if medical {
        "005010X222A1"
    } else {
        "005010X224A2"
    };
    let information = &details["professional"];
    let mut segments = vec![
        format!("ST*837*{set:04}*{version}"),
        format!("BHT*0019*00*{control}{set:04}*{date}*{time}*CH"),
        format!(
            "NM1*41*2*{}*****46*{}",
            text(profile, "organization")?,
            text(profile, "sender")?
        ),
        format!(
            "PER*IC*{}*TE*{}",
            text(profile, "organization")?,
            text(profile, "phone")?
        ),
        format!(
            "NM1*40*2*{}*****46*{}",
            text(profile, "receiver_name")?,
            text(profile, "receiver")?
        ),
        "HL*1**20*1".into(),
        format!(
            "NM1*85*2*{}*****XX*{}",
            text(profile, "organization")?,
            text(profile, "billing_npi")?
        ),
    ];
    let s = &mut segments;
    address(s, profile);
    s.push(format!("REF*EI*{}", text(profile, "tax_id")?));
    let own = p["relationship"] == "self";
    s.push(format!("HL*2*1*22*{}", i32::from(!own)));
    s.push(format!(
        "SBR*{}*{}*{}******CI",
        level(earlier.len()),
        if own { "18" } else { "" },
        field(details, "group")
    ));
    identify(
        s,
        text(details, "subscriber_family")?,
        text(details, "subscriber_given")?,
        text(p, "subscriber_id")?,
    );
    if own {
        person(s, details, p);
    }
    s.push(format!(
        "NM1*PR*2*{}*****PI*{}",
        text(p, "carrier")?,
        text(profile, "payer_id")?
    ));
    if !own {
        s.push("HL*3*2*23*0".into());
        s.push(format!("PAT*{}", rel(text(p, "relationship")?)));
        s.push(format!(
            "NM1*QC*1*{}*{}",
            text(details, "family")?,
            text(details, "given")?
        ));
        person(s, details, p);
    }
    let estimate = p.get("estimate_id").is_some();
    let reference = if estimate {
        format!("ENAMEL-EST-{}", integer(p, "estimate_id")?)
    } else {
        format!("ENAMEL-{}", integer(p, "claim_id")?)
    };
    let place = if medical {
        text(information, "place")?
    } else {
        "11"
    };
    let mut header = format!(
        "CLM*{reference}*{}***{place}:B:1*Y*A*{}*{}",
        money(integer(p, "total_cents")?),
        text(details, "assignment")?,
        text(details, "release")?
    );
    if estimate {
        header.push_str("**********PB");
    }
    s.push(header);
    let mut months_of_treatment = None;
    if let Some(ortho) = p.get("orthodontics") {
        let placement = canonical_day(text(ortho, "placement_date")?)?;
        let months = integer(ortho, "months")?;
        let left = integer(ortho, "remaining")?;
        if placement > canonical_day(text(p, "service_date")?)?
            || !(1..=240).contains(&months)
            || !(0..=months).contains(&left)
        {
            return Err(bad("Review orthodontic dates and months on the draft"));
        }
        s.push(format!("DTP*452*D8*{}", placement.format("%Y%m%d")));
        months_of_treatment = Some(format!("DN1*{months}*{left}**Y"));
    }
    if medical && !field(information, "onset").is_empty() {
        s.push(format!(
            "DTP*431*D8*{}",
            field(information, "onset").replace('-', "")
        ));
    }
    if !estimate && !medical {
        s.push(format!(
            "DTP*472*D8*{}",
            field(p, "service_date").replace('-', "")
        ));
    }
    if let Some(segment) = months_of_treatment {
        s.push(segment);
    }
    for status in supplement::selected(p, details)? {
        s.push(format!(
            "DN2*{}*{}****JP",
            text(status, "tooth")?,
            text(status, "code")?
        ));
    }
    let receipt = field(details, "attachment_ref");
    if !receipt.is_empty() {
        s.push(format!("PWK*OZ*EL***AC*{receipt}"))
    }
    for (key, qualifier) in [
        ("predetermination", "G3"),
        ("referral", "9F"),
        ("authorization", "G1"),
    ] {
        let value = field(details, key);
        if !value.is_empty() {
            s.push(format!("REF*{qualifier}*{value}"));
        }
    }
    s.push(format!("REF*D9*{control}{set:04}"));
    if !field(details, "claim_note").is_empty() {
        s.push(format!("NTE*ADD*{}", text(details, "claim_note")?));
    }
    coding::header(s, details)?;
    if medical && information["referring"].is_object() {
        let r = &information["referring"];
        s.push(format!(
            "NM1*DN*1*{}*{}****XX*{}",
            text(r, "family")?,
            text(r, "given")?,
            text(r, "npi")?
        ));
    }
    s.push(format!(
        "NM1*82*1*{}*{}****XX*{}",
        text(profile, "dentist_family")?,
        text(profile, "dentist_given")?,
        text(profile, "dentist_npi")?
    ));
    s.push(format!("PRV*PE*PXC*{}", text(profile, "taxonomy")?));
    if medical && information["facility"].is_object() {
        let f = &information["facility"];
        s.push(format!(
            "NM1*77*2*{}*****XX*{}",
            text(f, "name")?,
            text(f, "npi")?
        ));
        address(s, f);
    }
    for (i, source) in earlier.iter().enumerate() {
        previous(s, i, source, &details["prior"][i])?
    }
    for (i, line) in p["lines"].as_array().unwrap().iter().enumerate() {
        s.push(format!("LX*{}", i + 1));
        if medical {
            professional::encode_line(
                s,
                p,
                &details["codes"][i],
                &coding::pointers(line, details)?,
                &money(integer(line, "fee_cents")?),
            )?;
        } else {
            line::encode(
                s,
                line,
                &details["codes"][i],
                &coding::pointers(line, details)?,
                &money(integer(line, "fee_cents")?),
            )?;
        }
        let prefix = if estimate { "ENAMEL-EST-" } else { "ENAMEL-" };
        s.push(format!("REF*6R*{prefix}{}", integer(line, "procedure_id")?));
    }
    s.push(format!("SE*{}*{set:04}", s.len() + 1));
    Ok(segments)
}
pub(super) fn encode(batch: &Value) -> ApiResult<String> {
    let profile = &batch["profile"]["values"];
    let sender = text(profile, "sender")?;
    let receiver = text(profile, "receiver")?;
    let date = text(batch, "date")?;
    let time = text(batch, "time")?;
    let control = integer(batch, "control")?;
    let n = format!("{control:09}");
    let isa = format!(
        "ISA*00*          *00*          *ZZ*{sender:<15}*ZZ*{receiver:<15}*{}*{time}*^*00501*{n}*0*T*:",
        &date[2..]
    );
    if isa.len() != 105 {
        return Err(bad("Invalid test envelope settings"));
    }
    let professional = batch["profile"]["format"] == "837P";
    let version = if professional {
        "005010X222A1"
    } else {
        "005010X224A2"
    };
    let mut segments = vec![
        isa,
        format!("GS*HC*{sender}*{receiver}*{date}*{time}*{control}*X*{version}"),
    ];
    let entries = batch["items"]
        .as_array()
        .ok_or_else(|| bad("Missing claim details"))?;
    for (i, item) in entries.iter().enumerate() {
        if (item["source"]["packet"]["professional"] == true) != professional {
            return Err(conflict("Review the claim format for this profile."));
        }
        segments.extend(transaction(i + 1, date, time, &n, profile, item)?)
    }
    segments.push(format!("GE*{}*{control}", entries.len()));
    segments.push(format!("IEA*1*{n}"));
    Ok(segments.join("~\r\n") + "~")
}
