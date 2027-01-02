use super::*;
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn value(v: &Value) -> String {
    match v {
        Value::String(s) => esc(s),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "Yes".into(),
        Value::Bool(false) => "No".into(),
        _ => "—".into(),
    }
}
fn measurements(chart: &Value) -> String {
    if !chart.is_object() {
        return String::new();
    }
    let mut s = format!(
        "<section><h2>Periodontal measurements · {}</h2><p>{} · {}</p><table><thead><tr><th>Tooth</th><th>Site</th><th>Depth (mm)</th><th>Margin (mm)</th><th>Bleeding</th><th>Suppuration</th><th>Plaque</th><th>Calculus</th><th>MGJ (mm)</th><th>Site furcation grade</th></tr></thead>",
        value(&chart["date"]),
        value(&chart["provider"]),
        if chart["margin_convention"] == "coronal_positive" {
            "Positive margins are coronal."
        } else {
            "No margin convention recorded."
        }
    );
    for t in chart["teeth"].as_array().into_iter().flatten() {
        s.push_str(&format!("<tbody><tr><th>{}</th><td colspan=9>{} · Mobility {} · Furcation {} · Implant {}</td></tr>",value(&t["tooth"]),value(&t["status"]),value(&t["mobility"]),value(&t["furcation"]),value(&t["implant"])));
        for x in t["sites"].as_array().into_iter().flatten() {
            s.push_str("<tr><td></td>");
            for k in [
                "site",
                "probing_depth_mm",
                "gingival_margin_mm",
                "bleeding",
                "suppuration",
                "plaque",
                "calculus",
                "mgj_mm",
                "furcation_grade",
            ] {
                s.push_str(&format!("<td>{}</td>", value(&x[k])));
            }
            s.push_str("</tr>");
        }
        s.push_str("</tbody>");
    }
    s.push_str("</table></section>");
    s
}
pub(super) fn encode(approval: Value, mut p: material::Packet) -> ApiResult<Vec<u8>> {
    let v = &mut p.manifest;
    v["intended_recipient"] = approval["recipient"].clone();
    let mut s = String::from(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline';base-uri 'none';form-action 'none'"><title>Claim support</title><style>body{max-width:940px;padding:24px;margin:auto;color:#173a34;font:15px/1.55 system-ui,sans-serif;overflow-wrap:anywhere}h1,h2,h3{line-height:1.2}h2{font-size:18px;margin-top:26px}table{width:100%;border-collapse:collapse;font-size:13px}td,th{text-align:left;padding:5px;border-bottom:1px solid #ccd6d3}th{background:#f1f6f4}blockquote{white-space:pre-wrap;margin:0}tbody{break-inside:avoid}small{color:#516966}@media print{body{padding:0;font-size:11pt}table{font-size:8pt}td,th{padding:3px}}</style><body><small>FICTIONAL DEMO · LOCAL TEST ONLY</small>"#,
    );
    s.push_str(&format!("<h1>Claim #{} · {}</h1><p>Birth date {} · Service date {}<br>For {}</p><h2>Services</h2><ul>",value(&v["claim_id"]),value(&v["patient"]),value(&v["dob"]),value(&v["service_date"]),value(&v["intended_recipient"])));
    for line in v["procedures"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "<li>{} · Tooth {} · Surfaces {}</li>",
            value(&line["code"]),
            value(&line["tooth"]),
            value(&line["surfaces"])
        ));
    }
    s.push_str("</ul>");
    if let Some(body) = v["narrative"].as_str() {
        s.push_str(&format!(
            "<h2>Clinical narrative</h2><blockquote>{}</blockquote>",
            esc(body)
        ));
    }
    if !p.files.is_empty() {
        s.push_str("<h2>Files</h2><ul>");
        for doc in v["documents"].as_array().into_iter().flatten() {
            let path = value(&doc["path"]);
            s.push_str(&format!(
                "<li><a href=\"{path}\">{path}</a> · {} · {} bytes</li>",
                value(&doc["date"]),
                value(&doc["byte_count"])
            ));
        }
        s.push_str("</ul>");
    }
    s.push_str(&measurements(&v["perio"]));
    s.push_str(&format!(
        "<p>Reviewed by {} · {}</p></body></html>",
        value(&v["reviewed_by"]),
        value(&v["signed_at"])
    ));
    p.files.push(("packet.html".into(), s.into_bytes()));
    p.files.push((
        "manifest.json".into(),
        serde_json::to_vec_pretty(v).map_err(|_| bad("Could not prepare the manifest."))?,
    ));
    archive::encode(p.files)
}
