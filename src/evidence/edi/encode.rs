//! A single unsolicited 005010X210 transaction in a test interchange.
//! BIN01 counts the XML octets exactly, excluding the segment terminator.
use super::*;

pub(super) fn message(
    batch: &Value,
    item: &Value,
    control: i64,
    extension: &str,
    bytes: &[u8],
) -> ApiResult<String> {
    let profile = &batch["profile"]["values"];
    let p = &item["source"]["packet"];
    let d = &item["values"];
    let sender = text(profile, "sender")?;
    let receiver = text(profile, "receiver")?;
    let org = text(profile, "organization")?;
    let date = text(batch, "date")?;
    let time = text(batch, "time")?;
    let day = canonical_day(text(p, "service_date")?)?
        .format("%Y%m%d")
        .to_string();
    let id = integer(p, "claim_id")?;
    let n = format!("{control:09}");
    let isa = format!(
        "ISA*00*          *00*          *ZZ*{sender:<15}*ZZ*{receiver:<15}*{}*{time}*^*00501*{n}*0*T*:",
        date.get(2..).ok_or_else(stale)?
    );
    if isa.len() != 105 || !isa.is_ascii() {
        return Err(bad("Check the test 275 envelope settings."));
    }
    let mut segments = vec![
        isa,
        format!("GS*PI*{sender}*{receiver}*{date}*{time}*{control}*X*005010X210"),
    ];
    let xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><ClaimAttachment xmlns="http://ca.schema.tmhp.com"><FileName>enamel-{n}</FileName><FileTypeExtension>{extension}</FileTypeExtension><FileData>{}</FileData></ClaimAttachment>"#,
        STANDARD.encode(bytes)
    );
    let reference = text(d, "attachment_ref")?;
    let transaction = [
        "ST*275*0001*005010X210".into(),
        format!("BGN*02*{n}*{date}"),
        format!(
            "NM1*PR*2*{}*****PI*{}",
            text(p, "carrier")?,
            text(profile, "payer_id")?
        ),
        format!("NM1*41*2*{org}*****46*{sender}"),
        format!("NM1*1P*2*{org}*****XX*{}", text(profile, "billing_npi")?),
        format!("PRV*BI*PXC*{}", text(profile, "taxonomy")?),
        "NX1*1P".into(),
        format!("N3*{}", text(profile, "street")?),
        format!(
            "N4*{}*{}*{}",
            text(profile, "city")?,
            text(profile, "region")?,
            text(profile, "zip")?
        ),
        format!(
            "NM1*QC*1*{}*{}****MI*{}",
            text(d, "family")?,
            text(d, "given")?,
            text(p, "subscriber_id")?
        ),
        format!("REF*EJ*ENAMEL-{id}"),
        format!("DTP*472*D8*{day}"),
        "LX*1".into(),
        format!("TRN*1*{reference}"),
        format!("DTP*368*D8*{day}"),
        "CAT*AE*MB".into(),
        "EFI*05".into(),
        format!("BIN*{}*{xml}", xml.len()),
    ];
    let count = transaction.len() + 1;
    segments.extend(transaction);
    segments.extend([
        format!("SE*{count}*0001"),
        format!("GE*1*{control}"),
        format!("IEA*1*{n}"),
    ]);
    Ok(segments.join("~\r\n") + "~")
}
