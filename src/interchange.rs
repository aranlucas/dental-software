//! Reader shared by the local single-transaction test imports. Never
//! interpret a production envelope or infer a missing transaction control.
use super::*;
pub(super) struct Packet<'a> {
    pub kind: &'a str,
    pub control: &'a str,
    pub sender: &'a str,
    pub receiver: &'a str,
    pub component: char,
    pub repetition: char,
    pub rows: Vec<Vec<&'a str>>,
}
pub(super) fn field<'a>(s: &[&'a str], i: usize) -> &'a str {
    s.get(i).copied().unwrap_or("").trim()
}
pub(super) fn required<'a>(s: &[&'a str], i: usize) -> ApiResult<&'a str> {
    let value = field(s, i);
    if value.is_empty() || value.len() > 150 {
        return Err(bad("Missing or oversized transaction field"));
    }
    Ok(value)
}
pub(super) fn number(s: &[&str], i: usize) -> ApiResult<usize> {
    let value = required(s, i)?;
    if !value.bytes().all(|d| d.is_ascii_digit()) {
        return Err(bad("Expected a numeric transaction control"));
    }
    value
        .parse()
        .map_err(|_| bad("Invalid transaction control count"))
}
pub(super) fn day(s: &str) -> ApiResult<String> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad("Expected an eight-digit transaction date"));
    }
    NaiveDate::parse_from_str(s, "%Y%m%d")
        .map(|d| d.to_string())
        .map_err(|_| bad("Invalid transaction date"))
}
pub(super) fn money(s: &str) -> ApiResult<i64> {
    let (dollars, cents) = s.split_once('.').unwrap_or((s, ""));
    if dollars.is_empty()
        || !dollars.bytes().all(|b| b.is_ascii_digit())
        || cents.len() > 2
        || !cents.bytes().all(|b| b.is_ascii_digit())
        || s.ends_with('.')
    {
        return Err(bad("Use nonnegative amounts with up to two decimal places"));
    }
    format!("{dollars}{cents:0<2}")
        .parse::<i64>()
        .ok()
        .filter(|n| *n <= 5_000_000_000)
        .ok_or_else(|| bad("Transaction amount is out of range"))
}
fn version(kind: &str, code: &str, status: bool) -> bool {
    match kind {
        "824" => code == "005010X186",
        "835" => matches!(code, "005010X221" | "005010X221A1"),
        "999" => matches!(code, "005010X231" | "005010X231A1"),
        "277" => code == if status { "005010X212" } else { "005010X214" },
        "271" => matches!(code, "005010X279" | "005010X279A1"),
        _ => false,
    }
}
pub(super) fn read<'a>(content: &'a str, allowed: &[&str]) -> ApiResult<Packet<'a>> {
    packet(content, allowed, false)
}
pub(super) fn read_status(content: &str) -> ApiResult<Packet<'_>> {
    packet(content, &["277"], true)
}
fn packet<'a>(content: &'a str, allowed: &[&str], status: bool) -> ApiResult<Packet<'a>> {
    let raw = content.trim();
    if content.len() > 1_000_000
        || raw.is_empty()
        || !raw
            .bytes()
            .all(|b| b.is_ascii_graphic() || matches!(b, b' ' | b'\r' | b'\n'))
    {
        return Err(bad("Choose one nonempty ASCII transaction up to 1 MB"));
    }
    let bytes = raw.as_bytes();
    let wrapped = raw.starts_with("ISA");
    let (element, component, end) = if wrapped && raw.len() >= 106 {
        (bytes[3] as char, bytes[104] as char, bytes[105] as char)
    } else if raw.starts_with("ST*") {
        ('*', ':', '~')
    } else {
        return Err(bad("Choose one transaction beginning with ISA or ST"));
    };
    if ![element, component, end]
        .iter()
        .all(|x| x.is_ascii_punctuation())
        || element == component
        || component == end
        || element == end
        || !raw.ends_with(end)
    {
        return Err(bad("Invalid element, component or segment separator"));
    }
    let mut parts = vec![];
    for row in raw.split_terminator(end) {
        let row = row.trim_matches(['\r', '\n']);
        if row.is_empty()
            || row.len() > 2500
            || parts.len() >= 6000
            || row.contains(['\r', '\n'])
            || row.matches(element).count() > 40
        {
            return Err(bad("Invalid or oversized transaction segment"));
        }
        parts.push(row.split(element).collect::<Vec<_>>());
    }
    if parts.len() < if wrapped { 7 } else { 3 } {
        return Err(bad("Incomplete transaction"));
    }
    let repetition = if wrapped { bytes[82] as char } else { '^' };
    if wrapped
        && (!repetition.is_ascii_punctuation() || [element, component, end].contains(&repetition))
    {
        return Err(bad("Invalid repetition delimiter"));
    }
    let mut sender = "";
    let mut receiver = "";
    if wrapped {
        let (isa, gs, ge, iea) = (
            &parts[0],
            &parts[1],
            &parts[parts.len() - 2],
            &parts[parts.len() - 1],
        );
        let kind = field(&parts[2], 1);
        if isa.len() != 17
            || field(isa, 0) != "ISA"
            || field(isa, 12) != "00501"
            || field(isa, 15) != "T"
            || field(gs, 0) != "GS"
            || !matches!(
                (kind, field(gs, 1)),
                ("824", "AG") | ("835", "HP") | ("999", "FA") | ("277", "HN") | ("271", "HB")
            )
            || !version(kind, field(gs, 8), status)
            || field(ge, 0) != "GE"
            || field(iea, 0) != "IEA"
            || number(ge, 1)? != 1
            || number(iea, 1)? != 1
            || required(isa, 13)? != required(iea, 2)?
            || required(gs, 6)? != required(ge, 2)?
        {
            return Err(bad(
                "Use one test-mode 5010 group with matching interchange controls",
            ));
        }
        sender = required(isa, 6)?;
        receiver = required(isa, 8)?;
        if kind == "824" && (required(gs, 2)? != sender || required(gs, 3)? != receiver) {
            return Err(bad(
                "The 824 group and interchange identify different parties.",
            ));
        }
        parts.truncate(parts.len() - 2);
        parts.drain(0..2);
    }
    let (st, se) = (&parts[0], parts.last().unwrap());
    let kind = required(st, 1)?;
    let control = required(st, 2)?;
    if !allowed.contains(&kind)
        || field(st, 0) != "ST"
        || (!(kind == "835" && field(st, 3).is_empty()) && !version(kind, field(st, 3), status))
        || field(se, 0) != "SE"
        || number(se, 1)? != parts.len()
        || control != required(se, 2)?
    {
        return Err(bad(
            "Check the transaction type, version, control and segment count",
        ));
    }
    parts.pop();
    parts.remove(0);
    Ok(Packet {
        kind,
        control,
        sender,
        receiver,
        component,
        repetition,
        rows: parts,
    })
}
