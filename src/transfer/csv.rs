use super::*;
/// Keep CSV cells literal for spreadsheets. The last column identifies just
/// the guarded fields, so the importer can restore leading + and - exactly.
const MARKER: &str = "__enamel_literals_v1";

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
fn cell(v: &Value) -> ApiResult<String> {
    match v {
        Value::Null => Ok(String::new()),
        Value::String(s) if s.len() <= 10000 && !s.contains('\0') => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(bad(
            "An export field exceeds the 10,000 byte conversion limit or has unsupported contents. Use structured data.",
        )),
    }
}
fn encode(headers: &[&str], row: &Value) -> ApiResult<String> {
    let mut guard = vec![];
    let mut cells = vec![];
    for (i, key) in headers.iter().enumerate() {
        let mut s = cell(&row[*key])?;
        if !matches!(*key, "amount" | "fee")
            && s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                .starts_with([
                    '+', '-', '@', '=', '\u{ff1d}', '\u{ff0b}', '\u{ff0d}', '\u{ff20}',
                ])
        {
            guard.push(i.to_string());
            s.insert(0, '\'');
        }
        cells.push(quote(&s));
    }
    cells.push(quote(&format!("v1:{}", guard.join("|"))));
    Ok(cells.join(",") + "\r\n")
}
pub(super) fn save(
    out: &mut Output,
    name: &str,
    fields: &[&str],
    rows: &[Value],
    keep_patient: bool,
) -> ApiResult<()> {
    let header = fields
        .iter()
        .chain([&MARKER])
        .map(|v| quote(v))
        .collect::<Vec<_>>()
        .join(",")
        + "\r\n";
    let mut page = header.clone();
    let mut n = 0;
    let mut part = 1;
    let mut i = 0;
    while i < rows.len() {
        let mut group = String::new();
        let mut end = i;
        while end < rows.len()
            && (i == end || keep_patient && rows[end]["external_id"] == rows[i]["external_id"])
        {
            group.push_str(&encode(fields, &rows[end])?);
            end += 1;
            if end - i > 500 || header.len() + group.len() > 1_500_000 {
                return Err(bad(
                    "One chart’s opening entries exceed a conversion file. Use structured data and reconcile these separately.",
                ));
            }
        }
        if n + end - i > 500 || page.len() + group.len() > 1_500_000 {
            out.add(
                format!("conversion/{name}-{part:04}.csv"),
                n,
                page.into_bytes(),
            )?;
            part += 1;
            page = header.clone();
            n = 0;
        }
        page.push_str(&group);
        n += end - i;
        i = end;
    }
    if n > 0 {
        out.add(
            format!("conversion/{name}-{part:04}.csv"),
            n,
            page.into_bytes(),
        )?
    }
    Ok(())
}
