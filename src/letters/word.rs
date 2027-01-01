//! Fixed-part WordprocessingML package. No external relationships, fields,
//! rich-text input, macros or untrusted filenames are used.
use super::*;
use std::fmt::Write as _;
const MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;
const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="document" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/letters/word", post(document))
        .route(
            "/mailing.js",
            asset("text/javascript", include_str!("../../static/mailing.js")),
        )
        .route(
            "/mailing.css",
            asset("text/css", include_str!("../../static/mailing.css")),
        )
}
fn run(text: &str) -> ApiResult<String> {
    let mut inner = String::from("<w:t xml:space=\"preserve\">");
    for ch in text.replace("\r\n", "\n").chars() {
        match ch {
            '&' => inner.push_str("&amp;"),
            '<' => inner.push_str("&lt;"),
            '>' => inner.push_str("&gt;"),
            '\t' => inner.push_str("</w:t><w:tab/><w:t xml:space=\"preserve\">"),
            '\r' | '\n' => inner.push_str("</w:t><w:br/><w:t xml:space=\"preserve\">"),
            _ if ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}') => {
                return Err(bad(
                    "Review an unsupported character before saving this letter.",
                ));
            }
            _ => inner.push(ch),
        }
    }
    inner.push_str("</w:t>");
    Ok(inner)
}
fn paragraph(xml: &mut String, content: &str, style: &str) -> ApiResult<()> {
    let (size, bold, color, space) = match style {
        "practice" => (34, true, "135B50", 100),
        "heading" => (27, true, "102D2A", 210),
        "note" => (19, false, "495E59", 100),
        "address" => (22, false, "173331", 50),
        _ => (23, false, "1E2B2A", 180),
    };
    let text = run(content)?;
    let emphasize = if bold { "<w:b/>" } else { "" };
    write!(xml,r#"<w:p><w:pPr><w:spacing w:after="{space}" w:line="290" w:lineRule="auto"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/>{emphasize}<w:color w:val="{color}"/><w:sz w:val="{size}"/></w:rPr>{text}</w:r></w:p>"#).map_err(|_|bad("Could not assemble the letter."))
}
fn package(rows: &[Value]) -> ApiResult<Vec<u8>> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for (n, letter) in rows.iter().enumerate() {
        if n > 0 {
            xml.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
        let copy = &letter["copy"];
        let profile = &copy["practice"];
        let head = profile["show_letterhead"] == true;
        if head {
            paragraph(&mut xml, text(profile, "name")?, "practice")?;
            let office = ["address", "phone", "email"]
                .into_iter()
                .filter_map(|k| profile[k].as_str().filter(|s| !s.trim().is_empty()))
                .collect::<Vec<_>>()
                .join("  ·  ");
            if !office.is_empty() {
                paragraph(&mut xml, &office, "note")?;
            }
        }
        paragraph(&mut xml, text(copy, "issued")?, "note")?;
        paragraph(&mut xml, text(copy, "name")?, "address")?;
        for line in copy["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            paragraph(&mut xml, line, "address")?;
        }
        paragraph(&mut xml, "", "address")?;
        paragraph(&mut xml, text(copy, "subject")?, "heading")?;
        for part in text(copy, "body")?.replace("\r\n", "\n").split("\n\n") {
            paragraph(&mut xml, part, "normal")?;
        }
        if head && let Some(footer) = profile["footer"].as_str().filter(|s| !s.is_empty()) {
            paragraph(&mut xml, footer, "note")?;
        }
        if xml.len() > 12 * 1024 * 1024 {
            return Err(bad("Prepare fewer copies in one Word file."));
        }
    }
    xml.push_str(r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#);
    archive::word(TYPES, RELS, xml)
}
async fn document(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Response> {
    origin(&h)?;
    object(&v, &["letter_ids"])?;
    let c = lock(&db)?;
    let rows = delivery::selected(&c, &v, true)?;
    let bytes = package(&rows)?;
    for letter in rows {
        audit(&c, "exported_word_copy", LETTER, integer(&letter, "id")?)?;
    }
    Ok((
        [
            (header::CONTENT_TYPE, MIME),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=enamel-correspondence.docx",
            ),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}
