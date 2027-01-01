//! Single-claim 005010X212 benefit payer status requests. The patient
//! is either the subscriber or one identified dependent on the plan.
use super::*;
pub(super) fn encode(q: &Value) -> ApiResult<String> {
    let p = &q["route"];
    let sender = text(p, "sender")?;
    let receiver = text(p, "receiver")?;
    let provider = text(p, "organization")?;
    let n = integer(q, "control")?;
    let date = text(q, "date")?;
    let time = text(q, "time")?;
    let trace = text(q, "trace")?;
    let isa = format!(
        "ISA*00*          *00*          *ZZ*{sender:<15}*ZZ*{receiver:<15}*{}*{time}*^*00501*{n:09}*0*T*:",
        date.get(2..)
            .ok_or_else(|| bad("Invalid interchange date."))?
    );
    if isa.len() != 105 {
        return Err(bad("Check payer profile settings."));
    }
    let mut rows = vec![
        isa,
        format!("GS*HR*{sender}*{receiver}*{date}*{time}*{n}*X*005010X212"),
        "ST*276*0001*005010X212".into(),
        format!("BHT*0010*13*{trace}*{date}*{time}"),
        "HL*1**20*1".into(),
        format!(
            "NM1*PR*2*{}*****PI*{}",
            text(q, "carrier")?,
            text(p, "payer_id")?
        ),
        "HL*2*1*21*1".into(),
        format!("NM1*41*2*{provider}*****46*{sender}"),
        "HL*3*2*19*1".into(),
        format!("NM1*1P*2*{provider}*****XX*{}", text(p, "billing_npi")?),
    ];
    let member = text(q, "member")?;
    let details = &q["details"];
    let given = text(details, "given")?;
    let family = text(details, "family")?;
    let demographics = format!(
        "DMG*D8*{}*{}",
        text(q, "dob")?.replace('-', ""),
        text(details, "sex")?
    );
    if q["relationship"] == "self" {
        rows.extend([
            "HL*4*3*22*0".into(),
            demographics,
            format!("NM1*IL*1*{family}*{given}****MI*{member}"),
        ]);
    } else {
        rows.extend([
            "HL*4*3*22*1".into(),
            format!(
                "NM1*IL*1*{}*{}****MI*{member}",
                text(details, "subscriber_family")?,
                text(details, "subscriber_given")?
            ),
            "HL*5*4*23*0".into(),
            demographics,
            format!("NM1*QC*1*{family}*{given}"),
        ]);
    }
    rows.push(format!("TRN*1*{trace}"));
    if let Some(id) = details["payer_control"].as_str().filter(|s| !s.is_empty()) {
        rows.push(format!("REF*1K*{id}"));
    }
    let fee = integer(q, "fee_cents")?;
    let day = text(q, "service_date")?.replace('-', "");
    rows.extend([
        format!("REF*EJ*ENAMEL-{}", q["claim_id"]),
        format!("AMT*T3*{}.{:02}", fee / 100, fee % 100),
        format!("DTP*472*RD8*{day}-{day}"),
    ]);
    rows.extend([
        format!("SE*{}*0001", rows.len() - 1),
        format!("GE*1*{n}"),
        format!("IEA*1*{n:09}"),
    ]);
    Ok(rows.join("~\r\n") + "~")
}
