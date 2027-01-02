//! Selected C-CDA CCD sections. Compare structured fields only. Never
//! execute stylesheets, load referenced resources or interpret prose.
use super::*;
use roxmltree::{Document, Node, ParsingOptions};
mod entries;
const CDA: &str = "urn:hl7-org:v3";
const LOINC: &str = "2.16.840.1.113883.6.1";
fn invalid() -> ApiError {
    bad(
        "Check the C-CDA continuity of care document. A supported, single-patient XML structure with named author and coded entries is required.",
    )
}
fn children<'a, 'i>(n: Node<'a, 'i>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |x| x.has_tag_name((CDA, tag)))
}
fn only<'a, 'i>(n: Node<'a, 'i>, tag: &'static str) -> ApiResult<Node<'a, 'i>> {
    let mut a = children(n, tag);
    let first = a.next().ok_or_else(invalid)?;
    if a.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}
fn optional_child<'a, 'i>(n: Node<'a, 'i>, tag: &'static str) -> ApiResult<Option<Node<'a, 'i>>> {
    let mut a = children(n, tag);
    let first = a.next();
    if a.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}
fn attribute<'a>(n: Node<'a, '_>, name: &str) -> ApiResult<&'a str> {
    if n.has_attribute("nullFlavor") {
        return Err(invalid());
    }
    simple(n.attribute(name).ok_or_else(invalid)?, 200)
}
fn content<'a>(n: Node<'a, '_>) -> ApiResult<&'a str> {
    if n.has_attribute("nullFlavor") || n.children().count() != 1 {
        return Err(invalid());
    }
    simple(n.text().ok_or_else(invalid)?, 200)
}
fn template(n: Node<'_, '_>, key: &str) -> bool {
    let root = format!("2.16.840.1.113883.10.20.22.{key}");
    children(n, "templateId").any(|v| v.attribute("root") == Some(root.as_str()))
}
fn name(n: Node<'_, '_>) -> ApiResult<String> {
    let mut parts = children(n, "given")
        .map(content)
        .collect::<ApiResult<Vec<_>>>()?;
    if parts.is_empty() {
        return Err(invalid());
    }
    parts.push(content(only(n, "family")?)?);
    if let Some(v) = optional_child(n, "suffix")? {
        parts.push(content(v)?)
    }
    Ok(simple(&parts.join(" "), 200)?.to_string())
}
fn author(root: Node<'_, '_>) -> ApiResult<(String, String)> {
    let mut people = vec![];
    let mut groups = BTreeSet::new();
    for a in children(root, "author") {
        let role = only(a, "assignedAuthor")?;
        let group = optional_child(role, "representedOrganization")?
            .map(|o| content(only(o, "name")?))
            .transpose()?;
        let by = match (
            optional_child(role, "assignedPerson")?,
            optional_child(role, "assignedAuthoringDevice")?,
        ) {
            (Some(p), None) => name(only(p, "name")?)?,
            (None, Some(d)) => format!("Device · {}", content(only(d, "softwareName")?)?),
            (None, None) => group.ok_or_else(invalid)?.to_owned(),
            _ => return Err(invalid()),
        };
        people.push(by);
        if let Some(g) = group {
            groups.insert(g);
        }
    }
    if people.len() > 5 {
        return Err(invalid());
    }
    Ok((
        simple(&people.join(" · "), 600)?.to_owned(),
        groups.into_iter().collect::<Vec<_>>().join(" · "),
    ))
}
// Accept a complete day, optionally followed by a valid local clock,
// fractional seconds and/or an explicit UTC offset. Never guess a day
// when the source gave only a month or year.
fn day(value: &str) -> ApiResult<NaiveDate> {
    if !value.is_ascii()
        || value.len() < 8
        || value.len() > 32
        || !value[..8].bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    let date = NaiveDate::parse_from_str(&value[..8], "%Y%m%d").map_err(|_| invalid())?;
    let mut rest = &value[8..];
    if let Some(i) = rest.find(['+', '-']) {
        let offset = &rest[i + 1..];
        if offset.len() != 4
            || !offset.bytes().all(|c| c.is_ascii_digit())
            || &offset[..2] > "14"
            || &offset[2..] > "59"
            || (&offset[..2] == "14" && &offset[2..] != "00")
        {
            return Err(invalid());
        }
        rest = &rest[..i];
    }
    if let Some((time, fraction)) = rest.split_once('.') {
        if time.len() != 6 || fraction.is_empty() || !fraction.bytes().all(|c| c.is_ascii_digit()) {
            return Err(invalid());
        }
        rest = time;
    }
    if !rest.is_empty()
        && (!matches!(rest.len(), 4 | 6)
            || !rest.bytes().all(|c| c.is_ascii_digit())
            || chrono::NaiveTime::parse_from_str(
                rest,
                if rest.len() == 4 { "%H%M" } else { "%H%M%S" },
            )
            .is_err())
    {
        return Err(invalid());
    }
    canonical_day(&date.to_string())
}
fn header(root: Node<'_, '_>) -> ApiResult<Value> {
    let code = only(root, "code")?;
    if !root.has_tag_name((CDA, "ClinicalDocument"))
        || !template(root, "1.2")
        || attribute(code, "codeSystem")? != LOINC
        || attribute(code, "code")? != "34133-9"
    {
        return Err(invalid());
    }
    only(root, "confidentialityCode").map_err(|_| protected())?;
    let id = only(root, "id")?;
    let system = attribute(id, "root")?;
    let identifier = if id.has_attribute("extension") {
        attribute(id, "extension")?
    } else {
        system
    };
    let document_key = sha256_hex(&json!(["CCD", system, identifier]).to_string());
    let p = only(only(only(root, "recordTarget")?, "patientRole")?, "patient")?;
    if p.children().any(|n| {
        n.is_element()
            && matches!(n.tag_name().name(), "deceasedTime" | "deceasedInd")
            && n.attribute("value") != Some("false")
    }) {
        return Err(invalid());
    }
    let person = name(only(p, "name")?)?;
    let birth = attribute(only(p, "birthTime")?, "value")?;
    if birth.len() != 8 {
        return Err(invalid());
    }
    let dob = day(birth)?;
    let issued = day(attribute(only(root, "effectiveTime")?, "value")?)?;
    if issued < dob || issued > Local::now().date_naive() {
        return Err(invalid());
    }
    let (by, organization) = author(root)?;
    let title = content(only(root, "title")?)?;
    Ok(
        json!({"format":"C-CDA CCD","document_key":document_key,"identifier":identifier,"system":system,
      "patient":{"name":person,"dob":dob},"issued":issued,"author":by,"organization":organization,"title":title}),
    )
}
pub(super) fn extract(raw: &str) -> ApiResult<Value> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 100_000,
        entity_resolver: None,
    };
    let doc = Document::parse_with_options(raw, options).map_err(|_| invalid())?;
    let root = doc.root_element();
    // CDA subject overrides or external entries make a partial projection
    // ambiguous. No narrative references are followed, even inside the file.
    for node in doc.descendants() {
        if node.is_pi() || node.ancestors().take(66).count() > 64 {
            return Err(invalid());
        }
        if !node.is_element() {
            continue;
        }
        let label = node.tag_name().name();
        // Nested CDA sections may override the header. Do not flatten any
        // special handling instructions into ordinary practice records.
        if matches!(label, "authorization" | "consent")
            || label == "confidentialityCode"
                && (!node.has_tag_name((CDA, "confidentialityCode"))
                    || node.attribute("code") != Some("N")
                    || node.attribute("codeSystem") != Some("2.16.840.1.113883.5.25")
                    || node.has_attribute("nullFlavor")
                    || node.children().any(|child| child.is_element()))
        {
            return Err(protected());
        }
        if matches!(
            label,
            "subject"
                | "externalDocument"
                | "externalObservation"
                | "externalAct"
                | "externalProcedure"
                | "nonXMLBody"
                | "relatedDocument"
                | "regionOfInterest"
                | "separatedSignature"
                | "associatedPatient"
        ) || (label == "recordTarget" && node.parent() != Some(root))
            || (label == "ClinicalDocument" && node != root)
            || node
                .attribute("contextConductionInd")
                .is_some_and(|s| !matches!(s, "true" | "1"))
        {
            return Err(invalid());
        }
    }
    let mut source = header(root)?;
    let body = only(only(root, "component")?, "structuredBody")?;
    let (items, omitted) = entries::sections(body)?;
    source["items"] = json!(items);
    source["other_entries"] = json!(omitted);
    Ok(source)
}
