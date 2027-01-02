//! A bounded base R4 document reader. Require a closed graph with a single
//! patient. Reconcile only direct entries of the Composition's sections.
use super::*;
mod entries;
mod json;
fn invalid() -> ApiError {
    bad(
        "Use a final, single-patient FHIR R4 document with one author and fully linked entries. Check the supported summary format.",
    )
}
fn array<'a>(v: &'a Value, k: &str) -> ApiResult<&'a [Value]> {
    v[k].as_array().map(Vec::as_slice).ok_or_else(invalid)
}
fn one<'a>(v: &'a Value, k: &str) -> ApiResult<&'a Value> {
    match array(v, k)? {
        [single] => Ok(single),
        _ => Err(invalid()),
    }
}
fn id(v: &Value) -> ApiResult<&str> {
    let reference = short(v, "reference")?;
    if v.get("identifier").is_some() || !reference.starts_with("urn:uuid:") {
        return Err(invalid());
    }
    Ok(reference)
}
fn identity(r: &Value) -> ApiResult<String> {
    let name = one(r, "name")?;
    let full = optional(name, "text")?;
    if name.get("use").is_some() && !matches!(name["use"].as_str(), Some("official" | "usual")) {
        return Err(invalid());
    }
    if name.get("family").is_none() && name.get("given").is_none() {
        if name.get("suffix").is_some() {
            return Err(invalid());
        }
        return Ok(simple(full, 200)?.to_owned());
    }
    let mut parts = array(name, "given")?
        .iter()
        .map(|v| v.as_str().ok_or_else(invalid))
        .collect::<ApiResult<Vec<_>>>()?;
    parts.push(short(name, "family")?);
    if name.get("suffix").is_some() {
        for member in array(name, "suffix")? {
            parts.push(simple(member.as_str().ok_or_else(invalid)?, 100)?);
        }
    }
    let joined = parts.join(" ");
    if !full.is_empty() && normal(&joined) != normal(full) {
        return Err(invalid());
    }
    Ok(simple(&joined, 200)?.to_owned())
}
type Graph<'a> = BTreeMap<&'a str, &'a Value>;
fn links<'a>(v: &'a Value, out: &mut Vec<&'a str>) -> ApiResult<()> {
    if let Some(row) = v.as_object() {
        if row.contains_key("reference") {
            out.push(id(v)?)
        }
        for item in row.values() {
            if item.get("resourceType").is_some() {
                return Err(invalid());
            }
            links(item, out)?;
        }
    } else if let Some(a) = v.as_array() {
        for item in a {
            if item.get("resourceType").is_some() {
                return Err(invalid());
            }
            links(item, out)?;
        }
    }
    Ok(())
}
fn check_graph(graph: &Graph, root: &str, pid: &str) -> ApiResult<()> {
    let mut seen = BTreeSet::new();
    let mut pending = vec![root];
    while let Some(key) = pending.pop() {
        if !seen.insert(key) {
            continue;
        }
        let r = *graph.get(key).ok_or_else(invalid)?;
        match short(r, "resourceType")? {
            "Patient" if key == pid => {}
            "Composition" if key == root => {}
            "AllergyIntolerance" if id(&r["patient"])? == pid => {}
            "MedicationStatement"
            | "Condition"
            | "Procedure"
            | "Observation"
            | "ServiceRequest"
            | "Encounter"
                if id(&r["subject"])? == pid => {}
            "Practitioner" | "Organization" => {}
            "Appointment"
                if array(r, "participant")?
                    .iter()
                    .any(|p| p["actor"]["reference"] == pid) => {}
            _ => return Err(invalid()),
        }
        for k in ["subject", "patient"] {
            if r.get(k).is_some() && id(&r[k])? != pid {
                return Err(invalid());
            }
        }
        links(r, &mut pending)?;
    }
    if seen.len() != graph.len() {
        return Err(invalid());
    }
    Ok(())
}
fn urn(key: &str) -> bool {
    let Some(v) = key.strip_prefix("urn:uuid:") else {
        return false;
    };
    v.len() == 36
        && v.bytes().enumerate().all(|(n, b)| {
            if matches!(n, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn index(entries: &[Value]) -> ApiResult<Graph<'_>> {
    if !(3..=2000).contains(&entries.len()) {
        return Err(invalid());
    }
    let mut graph = Graph::new();
    let mut ids = BTreeSet::new();
    for e in entries {
        let url = short(e, "fullUrl")?;
        let r = &e["resource"];
        if !urn(url) || !ids.insert(url.to_ascii_lowercase()) || graph.insert(url, r).is_some() {
            return Err(invalid());
        }
        if r.get("id").is_some() && url.strip_prefix("urn:uuid:") != r["id"].as_str() {
            return Err(invalid());
        }
    }
    Ok(graph)
}
fn selected<'a>(c: &'a Value, graph: &Graph) -> ApiResult<BTreeSet<&'a str>> {
    let mut selected = BTreeSet::new();
    for section in array(c, "section")? {
        if ["focus", "section", "mode", "orderedBy"]
            .iter()
            .any(|k| section.get(*k).is_some())
        {
            return Err(invalid());
        }
        if section.get("entry").is_some() {
            if section.get("emptyReason").is_some() {
                return Err(invalid());
            }
            for link in array(section, "entry")? {
                let key = id(link)?;
                if !graph.contains_key(key) || !selected.insert(key) {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(selected)
}
pub(super) fn extract(input: &str) -> ApiResult<Value> {
    let bundle = json::read(input)?;
    if bundle["resourceType"] != "Bundle" || bundle["type"] != "document" {
        return Err(invalid());
    }
    // No labelled resources can be safely reduced to ordinary list entries.
    if bundle["meta"].get("security").is_some() {
        return Err(protected());
    }
    let identifier = &bundle["identifier"];
    let system = short(identifier, "system")?;
    let number = short(identifier, "value")?;
    let entries = array(&bundle, "entry")?;
    let graph = index(entries)?;
    let c = &entries[0]["resource"];
    if graph.values().any(|r| r["meta"].get("security").is_some())
        || c.get("confidentiality").is_some_and(|value| value != "N")
    {
        return Err(protected());
    }
    if c["resourceType"] != "Composition" || c["status"] != "final" {
        return Err(invalid());
    }
    let pid = id(&c["subject"])?;
    let patient = graph
        .get(pid)
        .filter(|p| p["resourceType"] == "Patient")
        .ok_or_else(invalid)?;
    if patient.get("active").is_some_and(|v| v != true)
        || patient.get("deceasedBoolean").is_some_and(|v| v != false)
        || patient.get("deceasedDateTime").is_some()
        || patient.get("link").is_some()
    {
        return Err(invalid());
    }
    check_graph(&graph, short(&entries[0], "fullUrl")?, pid)?;
    let name = identity(patient)?;
    let dob = short(patient, "birthDate")?;
    let author = graph.get(id(one(c, "author")?)?).ok_or_else(invalid)?;
    let by = match short(author, "resourceType")? {
        "Practitioner" => identity(author)?,
        "Organization" => short(author, "name")?.to_owned(),
        _ => return Err(invalid()),
    };
    let org = if c.get("custodian").is_some() {
        let r = graph
            .get(id(&c["custodian"])?)
            .filter(|v| v["resourceType"] == "Organization")
            .ok_or_else(invalid)?;
        short(r, "name")?
    } else {
        ""
    };
    let date = short(c, "date")?;
    let signed = chrono::DateTime::parse_from_rfc3339(date).map_err(|_| invalid())?;
    let assembled = chrono::DateTime::parse_from_rfc3339(short(&bundle, "timestamp")?)
        .map_err(|_| invalid())?;
    if signed > assembled
        || signed.with_timezone(&Local).date_naive() > Local::now().date_naive()
        || signed.date_naive() < canonical_day(dob)?
    {
        return Err(invalid());
    }
    let selection = selected(c, &graph)?;
    let mut items = vec![];
    for e in entries {
        let r = &e["resource"];
        let kind = short(r, "resourceType")?;
        if !matches!(
            kind,
            "Condition" | "AllergyIntolerance" | "MedicationStatement"
        ) {
            continue;
        }
        if !selection.contains(short(e, "fullUrl")?) {
            return Err(invalid());
        }
        let mut item = entries::fact(kind, r)?;
        item["line"] = json!(items.len() + 1);
        items.push(item);
    }
    let key = sha256_hex(&json!(["R4", system, number]).to_string());
    Ok(
        json!({"format":"FHIR R4","document_key":key,"identifier":number,"system":system,"author":by,"issued":date,
        "patient":{"name":name,"dob":dob},"title":short(c,"title")?,"organization":org,
        "other_entries":entries.len()-items.len(),"items":items}),
    )
}
