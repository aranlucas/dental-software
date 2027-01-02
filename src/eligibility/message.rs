//! Dental coverage inquiry and conservative response summary. Preserve
//! benefit distinctions and service dates without changing network fees.
use super::*;
use interchange::{day, field, money, required};

pub(super) fn encode(q: &Value) -> ApiResult<String> {
    let p = &q["route"];
    let sender = text(p, "sender")?;
    let receiver = text(p, "receiver")?;
    let n = integer(q, "control")?;
    let date = text(q, "date")?;
    let time = text(q, "time")?;
    let isa = format!(
        "ISA*00*          *00*          *ZZ*{sender:<15}*ZZ*{receiver:<15}*{}*{time}*^*00501*{n:09}*0*T*:",
        &date[2..]
    );
    if isa.len() != 105 {
        return Err(bad("Check payer profile settings"));
    }
    let mut segments = vec![
        isa,
        format!("GS*HS*{sender}*{receiver}*{date}*{time}*{n}*X*005010X279A1"),
        "ST*270*0001*005010X279A1".into(),
        format!("BHT*0022*13*{}*{date}*{time}", text(q, "trace")?),
        "HL*1**20*1".into(),
        format!(
            "NM1*PR*2*{}*****PI*{}",
            text(q, "carrier")?,
            text(p, "payer_id")?
        ),
        "HL*2*1*21*1".into(),
        format!(
            "NM1*1P*2*{}*****XX*{}",
            text(p, "organization")?,
            text(p, "billing_npi")?
        ),
    ];
    let family = text(q, "family")?;
    let given = text(q, "given")?;
    let member = text(q, "member")?;
    let trace = format!("TRN*1*{}*9ENAMEL001", text(q, "trace")?);
    if q["relationship"] == "self" {
        segments.extend([
            "HL*3*2*22*0".into(),
            trace,
            format!("NM1*IL*1*{family}*{given}****MI*{member}"),
        ]);
    } else {
        segments.extend([
            "HL*3*2*22*1".into(),
            format!("NM1*IL*1******MI*{member}"),
            "HL*4*3*23*0".into(),
            trace,
            format!("NM1*03*1*{family}*{given}"),
        ]);
    }
    segments.extend([
        format!("DMG*D8*{}", text(q, "dob")?.replace('-', "")),
        format!("DTP*291*D8*{}", text(q, "service_date")?.replace('-', "")),
        "EQ*35".into(),
    ]);
    segments.extend([
        format!("SE*{}*0001", segments.len() - 1),
        format!("GE*1*{n}"),
        format!("IEA*1*{n:09}"),
    ]);
    Ok(segments.join("~\r\n") + "~")
}
fn rate(s: &str) -> ApiResult<u32> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if !matches!(whole, "" | "0" | "1")
        || s.is_empty()
        || s.ends_with('.')
        || frac.len() > 4
        || !frac.bytes().all(|x| x.is_ascii_digit())
    {
        return Err(bad("Check the benefit percentage"));
    }
    let n = format!("{whole}{frac:0<4}")
        .parse::<u32>()
        .map_err(|_| bad("Invalid benefit percentage"))?;
    if n > 10000 {
        return Err(bad("The benefit percentage exceeds 100%"));
    }
    Ok(n)
}
fn benefit(s: &[&str], repeat: char) -> ApiResult<Value> {
    let code = required(s, 1)?;
    let service = field(s, 3);
    let services = service
        .split(repeat)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let amount = field(s, 7);
    let percent = field(s, 8);
    if services.len() > 50
        || services
            .iter()
            .any(|code| code.len() > 3 || !code.bytes().all(|x| x.is_ascii_alphanumeric()))
        || field(s, 5).len() > 150
    {
        return Err(bad("Invalid benefit service codes or label"));
    }
    let amount = if amount.is_empty() {
        None
    } else {
        Some(money(amount)?)
    };
    let percent = if percent.is_empty() {
        None
    } else {
        Some(rate(percent)?)
    };
    Ok(
        json!({"code":code,"level":field(s,2),"insurance_type":field(s,4),"qualified":s.iter().skip(13).any(|x|!x.is_empty()),"services":services,"plan":field(s,5),"period":field(s,6),
 "amount_cents":amount,"rate_basis_points":percent,"quantity_kind":field(s,9),"quantity":field(s,10),"authorization":field(s,11),"network":field(s,12),"dates":[],"notes":[]}),
    )
}
fn interval(s: &[&str]) -> ApiResult<Value> {
    let qualifier = required(s, 1)?;
    let value = required(s, 3)?;
    let (from, to) = match field(s, 2) {
        "D8" => {
            let d = day(value)?;
            match qualifier {
                "346" | "356" => (Some(d), None),
                "347" | "357" => (None, Some(d)),
                _ => (Some(d.clone()), Some(d)),
            }
        }
        "RD8" => {
            let (a, b) = value
                .split_once('-')
                .ok_or_else(|| bad("Missing date range"))?;
            let a = day(a)?;
            let b = day(b)?;
            if a > b {
                return Err(bad("Reversed date range"));
            }
            (Some(a), Some(b))
        }
        _ => return Err(bad("Unsupported coverage date format")),
    };
    Ok(json!({"kind":qualifier,"from":from,"to":to}))
}
fn valid_for(d: &Value, service: &str) -> bool {
    matches!(
        d["kind"].as_str(),
        Some("291" | "346" | "347" | "356" | "357" | "307" | "292")
    ) && !d["from"].as_str().is_some_and(|from| from > service)
        && !d["to"].as_str().is_some_and(|to| to < service)
}
fn summary(benefits: &[Value], errors: &[Value], dates: &[Value], service: &str) -> &'static str {
    if !errors.is_empty() || !dates.iter().all(|d| valid_for(d, service)) {
        return "review";
    }
    let mut active = false;
    let mut inactive = false;
    for v in benefits {
        let codes = v["services"].as_array().unwrap();
        let specific = codes.iter().any(|c| c == "35");
        let broad = codes.iter().any(|c| c == "30") || codes.is_empty();
        if !specific && !broad {
            continue;
        }
        if !v["dates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| valid_for(d, service))
        {
            return "review";
        }
        match v["code"].as_str().unwrap_or("") {
            "1" if specific => active = true,
            "6" if specific => inactive = true,
            "2" | "3" | "4" | "5" | "6" | "7" | "8" | "I" | "U" | "V" => return "review",
            _ => {}
        }
    }
    match (active, inactive) {
        (true, false) => "active",
        (false, true) => "inactive",
        _ => "review",
    }
}
pub(super) fn parse(q: &Value, content: &str) -> ApiResult<Value> {
    let input = interchange::read(content, &["271"])?;
    let p = &q["route"];
    if !input.sender.is_empty() && (input.sender != p["receiver"] || input.receiver != p["sender"])
    {
        return Err(bad("Envelope IDs differ from the selected inquiry"));
    }
    let mut payer = false;
    let mut receiver = false;
    let mut subscriber = false;
    let mut identity = false;
    let mut trace = false;
    let mut dob = false;
    let mut level = "";
    let dependent = q["relationship"] != "self";
    let mut dates = vec![];
    let mut errors = vec![];
    let mut benefits: Vec<Value> = vec![];
    let mut notes = vec![];
    let mut response_date = String::new();
    for (index, s) in input.rows.iter().enumerate() {
        match (s[0], field(s, 1)) {
            ("BHT", "0022") if index == 0 && field(s, 2) == "11" => {
                response_date = day(required(s, 4)?)?;
                if response_date > Local::now().date_naive().to_string()
                    || response_date.replace('-', "").as_str() < text(q, "date")?
                {
                    return Err(bad(
                        "The response date must be between inquiry creation and today",
                    ));
                }
            }
            ("HL", _) => {
                let next = required(s, 3)?;
                if !matches!(
                    (level, next),
                    ("", "20") | ("20", "21") | ("21", "22") | ("22", "23")
                ) || next == "23" && !dependent
                {
                    return Err(bad("Use one subscriber or dependent response per inquiry"));
                }
                level = next;
            }
            ("NM1", "PR")
                if level == "20"
                    && !payer
                    && field(s, 8) == "PI"
                    && required(s, 9)? == p["payer_id"] =>
            {
                payer = true
            }
            ("NM1", "1P")
                if level == "21"
                    && !receiver
                    && field(s, 8) == "XX"
                    && required(s, 9)? == p["billing_npi"] =>
            {
                receiver = true
            }
            ("TRN", "2") if !trace && required(s, 2)? == q["trace"] => trace = true,
            ("NM1", "IL" | "03") => {
                if s[1] == "IL" {
                    if level != "22"
                        || subscriber
                        || field(s, 8) != "MI"
                        || required(s, 9)? != q["member"]
                    {
                        return Err(bad("Subscriber ID does not match the inquiry"));
                    }
                    subscriber = true;
                    if dependent {
                        continue;
                    }
                } else if level != "23" || !dependent {
                    return Err(bad("Unexpected dependent in response"));
                }
                if identity
                    || !required(s, 3)?.eq_ignore_ascii_case(text(q, "family")?)
                    || !required(s, 4)?.eq_ignore_ascii_case(text(q, "given")?)
                {
                    return Err(bad("The patient name differs from the inquiry"));
                }
                identity = true;
            }
            ("DMG", "D8") if level == "22" && dependent => {
                day(required(s, 2)?)?;
            }
            ("DMG", "D8") if identity && !dob && day(required(s, 2)?)? == q["dob"] => dob = true,
            ("DTP", _) if identity => {
                let d = interval(s)?;
                if let Some(b) = benefits.last_mut() {
                    b["dates"].as_array_mut().unwrap().push(d)
                } else {
                    dates.push(d)
                }
            }
            ("EB", _) if identity && benefits.len() < 250 => {
                benefits.push(benefit(s, input.repetition)?)
            }
            ("AAA", _) if errors.len() < 10 => {
                errors.push(json!({"level":level,"reason":required(s,3)?,"action":field(s,4)}))
            }
            ("MSG", _) if identity => {
                let info = required(s, 1)?;
                if let Some(b) = benefits.last_mut() {
                    b["notes"].as_array_mut().unwrap().push(json!(info))
                } else {
                    notes.push(info)
                }
            }
            ("N3" | "N4" | "REF" | "PER" | "INS" | "III", _) => {
                if let Some(row) = benefits.last_mut() {
                    row["qualified"] = json!(true);
                }
            }
            _ => {
                return Err(bad(
                    "Unexpected 271 segment or mismatched payer, provider, trace or birth date. Review the response manually.",
                ));
            }
        }
    }
    if response_date.is_empty()
        || !payer
        || !receiver
        || !trace
        || !subscriber
        || !identity
        || (!dob && errors.is_empty())
        || benefits.is_empty() && errors.is_empty()
    {
        return Err(bad(
            "Missing 271 control, payer, provider, patient identity, date of birth or response information",
        ));
    }
    let result = summary(&benefits, &errors, &dates, text(q, "service_date")?);
    Ok(
        json!({"selection_version":1,"control":input.control,"received_on":response_date,"indication":result,"benefits":benefits,"dates":dates,"errors":errors,"notes":notes,"digest":sha256_hex(content.trim())}),
    )
}
