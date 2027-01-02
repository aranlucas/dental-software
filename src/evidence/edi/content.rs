//! The local 005010X210 test profile has a single BIN payload. Use the
//! original for a lone document. For notes, charts and mixed image sets,
//! emit a plain RTF document with literal text and embedded PNG/JPEGs.
//! No free-form RTF fields, links, objects or external resources.
use super::*;
use std::fmt::Write;

const LIMIT: usize = 5 * 1024 * 1024;
fn literal(s: &str) -> String {
    let mut out = String::new();
    for u in s.encode_utf16() {
        match u {
            10 => out.push_str("\\line "),
            13 => {}
            9 => out.push_str("\\tab "),
            92 | 123 | 125 => {
                out.push('\\');
                out.push(u as u8 as char);
            }
            32..=126 => out.push(u as u8 as char),
            _ => write!(out, "\\u{}?", u as i16).unwrap(),
        }
    }
    out
}
fn val(v: &Value) -> String {
    match v {
        Value::String(s) => literal(s),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "Y".into(),
        Value::Bool(false) => "N".into(),
        _ => "-".into(),
    }
}
fn rtf(packet: &material::Packet) -> ApiResult<Vec<u8>> {
    let v = &packet.manifest;
    let mut s = String::from(r"{\rtf1\ansi\deff0\uc1{\fonttbl{\f0\fswiss Arial;}}\f0\fs22 ");
    write!(
        s,
        "\\b Claim {} - fictional test\\b0\\par {} (DOB {})\\par Service date {}\\par ",
        val(&v["claim_id"]),
        val(&v["patient"]),
        val(&v["dob"]),
        val(&v["service_date"])
    )
    .unwrap();
    for l in v["procedures"].as_array().into_iter().flatten() {
        s.push_str(&val(&l["code"]));
        for (label, key) in [("Tooth", "tooth"), ("Surfaces", "surfaces")] {
            if l[key].as_str().is_some_and(|s| !s.is_empty()) {
                write!(s, " - {label} {}", val(&l[key])).unwrap();
            }
        }
        s.push_str("\\par ");
    }
    if let Some(note) = v["narrative"].as_str() {
        write!(
            s,
            "\\par\\b Clinical narrative\\b0\\par {}\\par ",
            literal(note)
        )
        .unwrap();
    }
    let chart = &v["perio"];
    if chart.is_object() {
        let margin = if chart["margin_convention"] == "coronal_positive" {
            "Positive margins are coronal."
        } else {
            "Margin convention unspecified."
        };
        write!(
            s,
            "\\par\\b Periodontal measurements\\b0\\par {} - {}\\par {}\\par ",
            val(&chart["date"]),
            val(&chart["provider"]),
            margin
        )
        .unwrap();
        for t in chart["teeth"].as_array().into_iter().flatten() {
            write!(
                s,
                "\\par Tooth {} - {} - Implant {} - Mobility {} - Furcation {}\\par ",
                val(&t["tooth"]),
                val(&t["status"]),
                val(&t["implant"]),
                val(&t["mobility"]),
                val(&t["furcation"])
            )
            .unwrap();
            for site in t["sites"].as_array().into_iter().flatten() {
                write!(s,"{}: depth {} mm, margin {} mm, bleeding {}, suppuration {}, plaque {}, calculus {}",val(&site["site"]),val(&site["probing_depth_mm"]),val(&site["gingival_margin_mm"]),val(&site["bleeding"]),val(&site["suppuration"]),val(&site["plaque"]),val(&site["calculus"])).unwrap();
                if !site["mgj_mm"].is_null() {
                    write!(s, ", MGJ {} mm", val(&site["mgj_mm"])).unwrap();
                }
                if !site["furcation_grade"].is_null() {
                    write!(
                        s,
                        ", site furcation grade {}",
                        val(&site["furcation_grade"])
                    )
                    .unwrap();
                }
                s.push_str("\\par ");
            }
        }
    }
    write!(
        s,
        "\\par Reviewed by {} - {}\\par ",
        val(&v["reviewed_by"]),
        val(&v["signed_at"])
    )
    .unwrap();
    for (name, bytes) in &packet.files {
        if s.len() + bytes.len() * 2 + 256 > LIMIT {
            return Err(too_large());
        }
        let format = if name.ends_with(".png") {
            "pngblip"
        } else if name.ends_with(".jpg") {
            "jpegblip"
        } else {
            return Err(bad(
                "Use one PDF on its own, or use the reviewed ZIP for mixed PDFs.",
            ));
        };
        write!(
            s,
            "\\page\\b {}\\b0\\par {{\\pict\\{} ",
            literal(name),
            format
        )
        .unwrap();
        for b in bytes {
            write!(s, "{b:02x}").unwrap();
        }
        s.push_str("}\\par ");
    }
    s.push('}');
    Ok(s.into_bytes())
}
fn too_large() -> ApiError {
    bad("This attachment exceeds the 5 MiB test payload limit. Use a reviewed ZIP instead.")
}
pub(super) fn payload(packet: &material::Packet) -> ApiResult<(&'static str, Vec<u8>)> {
    let lone = packet.manifest["narrative"].is_null()
        && packet.manifest["perio"].is_null()
        && packet.files.len() == 1;
    let (kind, bytes) = if lone {
        let (name, bytes) = &packet.files[0];
        let ext = if name.ends_with(".png") {
            "PNG"
        } else if name.ends_with(".jpg") {
            "JPEG"
        } else if name.ends_with(".pdf") {
            "PDF"
        } else {
            return Err(bad("Choose a supported original."));
        };
        (ext, bytes.clone())
    } else {
        ("RTF", rtf(packet)?)
    };
    if bytes.len() > LIMIT {
        return Err(too_large());
    }
    Ok((kind, bytes))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn claim_275_rtf_separates_site_measurements_from_tooth_grades() {
        let p = material::Packet {
            manifest: json!({"perio":{"teeth":[{"tooth":"2","furcation":2,"sites":[{"site":"MB","mgj_mm":0,"furcation_grade":3},{"site":"B","furcation_grade":0},{"site":"L"}]}]}}),
            files: vec![],
            digest: String::new(),
        };
        let rendered = String::from_utf8(rtf(&p).unwrap_or_else(|e| panic!("{}", e.1))).unwrap();
        assert!(rendered.contains("Furcation 2"));
        assert!(rendered.contains("MGJ 0 mm, site furcation grade 3"));
        assert!(rendered.contains("site furcation grade 0"));
        assert_eq!(rendered.matches("MGJ").count(), 1);
    }
    #[test]
    fn claim_275_rtf_text_stays_literal_even_with_braces_backslashes_and_unicode() {
        assert_eq!(
            literal("é {\\object}\n😀"),
            "\\u233? \\{\\\\object\\}\\line \\u-10179?\\u-8704?"
        );
    }
}
