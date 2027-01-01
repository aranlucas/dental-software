//! The package exposes the same allowlisted letter as the preview. Archive
//! paths are generated here, never copied from the file or a supplied title.
use super::*;
fn show(v: &Value) -> String {
    v.as_str()
        .unwrap_or("")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(super) fn encode(sheet: Value, files: Vec<Vec<u8>>) -> ApiResult<Vec<u8>> {
    let mut html = String::from(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline';base-uri 'none';form-action 'none'"><title>Referral letter</title><style>body{font:16px/1.5 system-ui,sans-serif;color:#133f35;max-width:760px;margin:auto;padding:30px;overflow-wrap:anywhere}h1,h2{line-height:1.2}h1{font-size:24px}h2{font-size:18px}article{white-space:pre-wrap}header{border-bottom:1px solid #91aca4}li{margin:8px 0;break-inside:avoid}footer{border-top:1px solid #91aca4;margin-top:25px;padding-top:14px}span{color:#445c55}a{color:#106f59}</style><body><header><small>FICTIONAL RECORD · LOCAL DEMO</small>"#,
    );
    let p = &sheet["patient"];
    html.push_str(&format!("<h1>{}</h1><p>{} · {} · {}</p></header><p>To <b>{}</b> {}</p><p>From <b>{}</b> · {}</p><h2>{}</h2><p>Born {} {}</p><article>{}</article>",show(&sheet["subject"]),show(&sheet["dated"]),show(&sheet["direction"]),show(&sheet["specialty"]),show(&sheet["recipient"]),show(&sheet["organization"]),show(&sheet["sender"]),show(&sheet["callback"]),show(&p["name"]),show(&p["dob"]),show(&p["phone"]),show(&sheet["message"])));
    let services = sheet["services"].as_array().ok_or_else(stale)?;
    if !services.is_empty() {
        html.push_str("<h2>Referred services</h2><ul>");
        for s in services {
            html.push_str(&format!(
                "<li><b>{} {}</b> {} {}<br><span>Requested {} · Target {}</span>",
                show(&s["code"]),
                show(&s["description"]),
                if s["tooth"].as_str().is_some_and(|v| !v.is_empty()) {
                    format!("Tooth {}", show(&s["tooth"]))
                } else {
                    String::new()
                },
                show(&s["surfaces"]),
                show(&s["requested_on"]),
                show(&s["target_date"])
            ));
            if s["performed_on"].is_string() {
                html.push_str(&format!(
                    "<br>Completed {} · {}",
                    show(&s["performed_on"]),
                    show(&s["provider"])
                ));
            }
            html.push_str("</li>");
        }
        html.push_str("</ul>");
    }
    let mut entries = Vec::new();
    let attachments = sheet["files"].as_array().ok_or_else(stale)?;
    if files.len() != attachments.len() {
        return Err(stale());
    }
    if !files.is_empty() {
        html.push_str("<h2>Attachments</h2><ol>");
        for (i, (v, b)) in attachments.iter().zip(files).enumerate() {
            let suffix = match text(v, "media_type")? {
                "image/png" => "png",
                "image/jpeg" => "jpg",
                "application/pdf" => "pdf",
                _ => return Err(stale()),
            };
            let path = format!("files/attachment-{:02}.{suffix}", i + 1);
            html.push_str(&format!(
                "<li><a href=\"{path}\">{}</a> · {path} · {} bytes</li>",
                show(&v["title"]),
                b.len()
            ));
            entries.push((path, b));
        }
        html.push_str("</ol>");
    }
    html.push_str(&format!(
        "<footer>Reviewed by {} · {}</footer></body></html>",
        show(&sheet["reviewer"]),
        show(&sheet["dated"])
    ));
    entries.push(("letter.html".to_owned(), html.into_bytes()));
    entries.push((
        "letter.json".to_owned(),
        serde_json::to_vec_pretty(&sheet).map_err(|_| bad("Could not encode the letter."))?,
    ));
    archive::encode(entries)
}
