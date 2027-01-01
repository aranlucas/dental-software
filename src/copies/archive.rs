use super::*;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn display(v: &Value) -> String {
    match v {
        Value::Null => String::from("—"),
        Value::String(s) => escape(s),
        Value::Bool(true) => "Yes".into(),
        Value::Bool(false) => "No".into(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) if a.iter().all(|x| !x.is_array() && !x.is_object()) => {
            a.iter().map(display).collect::<Vec<_>>().join(", ")
        }
        Value::Array(a) => format!(
            "<ol>{}</ol>",
            a.iter()
                .map(|x| format!("<li>{}</li>", display(x)))
                .collect::<String>()
        ),
        Value::Object(m) => {
            let mut list = String::from("<dl>");
            for (k, val) in m {
                if val.is_null() || val == "" {
                    continue;
                }
                let name = escape(&k.replace('_', " "));
                let value = if k == "amount_cents" && val.is_i64() {
                    let n = val.as_i64().unwrap();
                    format!(
                        "{}{}.{:02}",
                        if n < 0 { "−$" } else { "$" },
                        n.unsigned_abs() / 100,
                        n.unsigned_abs() % 100
                    )
                } else if k == "strokes" && val.is_array() {
                    let mut figures = String::new();
                    for stroke in val.as_array().unwrap() {
                        let points = stroke
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|pt| {
                                Some(format!(
                                    "{:.2},{:.2}",
                                    pt["x"].as_f64()? * 400.,
                                    pt["y"].as_f64()? * 120.
                                ))
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        figures.push_str(&format!("<polyline points=\"{points}\"/>"));
                    }
                    if figures.is_empty() {
                        continue;
                    }
                    format!(
                        "<svg viewBox=\"0 0 400 120\" aria-label=\"Drawn signature\">{figures}</svg>"
                    )
                } else {
                    display(val)
                };
                let name = if k == "amount_cents" {
                    "amount (USD)"
                } else {
                    &name
                };
                list.push_str(&format!("<dt>{name}</dt><dd>{value}</dd>"));
            }
            list.push_str("</dl>");
            list
        }
    }
}
fn heading(v: &Value) -> String {
    display(v).replace('_', " ")
}
fn page(view: &Value) -> ApiResult<String> {
    let patient = &view["patient"];
    let mut html = include_str!("record.html").to_owned();
    let office = display(&view["office"]["name"]);
    let patient_line = format!(
        "{} · Chart #{} · Birth date {}",
        display(&patient["name"]),
        display(&patient["id"]),
        display(&patient["dob"])
    );
    html.push_str(&format!("<header><strong>{office}</strong> · Patient record</header><h1>{patient_line}</h1><p>Copy #{} · Approved {}</p>",display(&view["copy_id"]),display(&view["approved_at"])));
    let range = format!(
        "{} to {}",
        view["from"]
            .as_str()
            .map(escape)
            .unwrap_or_else(|| "Earliest".into()),
        view["to"]
            .as_str()
            .map(escape)
            .unwrap_or_else(|| "Latest".into())
    );
    html.push_str(&format!(
        "<p>Dates &nbsp; {range} · {} individually omitted</p>",
        display(&view["omitted_count"])
    ));
    html.push_str("<h2>Contents</h2><ul>");
    for section in GROUPS {
        if let Some(n) = view["counts"].get(*section) {
            html.push_str(&format!("<li>{section} · {n} entries</li>"))
        }
    }
    let skipped = GROUPS
        .iter()
        .filter(|x| view["counts"].get(**x).is_none())
        .copied()
        .collect::<Vec<_>>();
    html.push_str("</ul>");
    if !skipped.is_empty() {
        html.push_str(&format!(
            "<p>Sections left out &nbsp; {}</p>",
            skipped.join(", ")
        ))
    }
    html.push_str("<aside>This is a selected copy from a fictional practice. Identity, selected contact details and alerts are current at approval. Other records use service, scheduled or recorded dates. Account amounts are individual entries in USD. Household details, ledger descriptions, draft forms, insurance files and internal tasks are outside this copy. Free text can contain references to other events. Originals are provided only when selected. Open them from the extracted folder. The JSON file holds the same record fields.</aside>");
    let mut last = "";
    for line in view["entries"]
        .as_array()
        .ok_or_else(|| bad("Copy has no records"))?
    {
        let section = text(line, "section")?;
        if section != last {
            html.push_str(&format!(
                "<h2 class=\"section\">{}</h2><p class=\"identity\">{patient_line}</p>",
                escape(section)
            ));
            last = section;
        }
        html.push_str(&format!(
            "<article><h3>{} · {} #{}</h3>",
            display(&line["date"]),
            heading(&line["kind"]),
            display(&line["id"])
        ));
        if section == "originals" {
            let path = escape(text(&line["record"], "file")?);
            html.push_str(&format!("<a href=\"{path}\">Open original file</a>"));
        }
        html.push_str(&display(&line["record"]));
        html.push_str("</article>");
        if html.len() > 24 * 1024 * 1024 {
            return Err(bad(
                "This printable record is too large. Select a smaller range.",
            ));
        }
    }
    html.push_str("</main></body></html>");
    Ok(html)
}
pub(super) fn encode(packet: Packet, row: &Value) -> ApiResult<Vec<u8>> {
    let Packet {
        mut view, files, ..
    } = packet;
    view["approved_at"] = row["created_at"].clone();
    view["copy_id"] = row["id"].clone();
    let html = page(&view)?;
    let json = serde_json::to_vec_pretty(&view).map_err(|_| bad("Could not format the record"))?;
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .unix_permissions(0o600);
    for (path, bytes) in [
        ("record.html".to_owned(), html.into_bytes()),
        ("record.json".to_owned(), json),
    ]
    .into_iter()
    .chain(files)
    {
        zip.start_file(path, options)
            .map_err(|_| bad("Could not create an archive entry"))?;
        zip.write_all(&bytes)
            .map_err(|_| bad("Could not write an archive entry"))?;
    }
    Ok(zip
        .finish()
        .map_err(|_| bad("Could not finish the record archive"))?
        .into_inner())
}
