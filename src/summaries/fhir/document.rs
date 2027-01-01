use super::*;

pub(super) fn assemble(
    view: &Value,
    id: &str,
    time: &str,
    ids: Vec<String>,
) -> ApiResult<(Value, Vec<String>)> {
    if !plain(view) {
        return Err(bad(
            "The signed summary contains characters unsuitable for a structured document.",
        ));
    }
    let d = &view["document"];
    let p = &d["patient"];
    let patient = text(p, "name")?;
    let title = text(d, "title")?;
    let author = text(view, "author")?;
    let signed = text(view, "signed_at")?;
    let mut book = Book {
        ids,
        entries: vec![],
        sections: vec![],
        patient: Value::Null,
        encounter: None,
    };
    let intro = format!(
        "{title}. Selected dental information for {patient}. Signed by {author} on {signed}. Fictional data."
    );
    book.add("Composition", json!({}), &intro);
    let mut person = json!({"name":[{"text":patient}]});
    let dob = string(p, "dob");
    if !dob.is_empty() {
        canonical_day(dob)?;
        person["birthDate"] = p["dob"].clone()
    }
    let who = book.add("Patient", person, &words(&[patient, dob]));
    book.patient = who.clone();
    let by = book.add("Practitioner", json!({"name":[{"text":author}]}), author);
    let mut composition = json!({"status":"final","type":concept("http://loinc.org","60591-5"),"title":title,"subject":who,"author":[by],"date":signed});
    if d["office"].is_object() {
        let o = &d["office"];
        let name = text(o, "name")?;
        let mut resource = json!({"name":name});
        let mut telecom = vec![];
        for key in ["phone", "email"] {
            if !string(o, key).is_empty() {
                telecom.push(json!({"system":key,"value":o[key]}))
            }
        }
        if !telecom.is_empty() {
            resource["telecom"] = json!(telecom)
        }
        if !string(o, "address").is_empty() {
            resource["address"] = json!([{"text":o["address"]}])
        }
        let details = words(&[
            name,
            string(o, "address"),
            string(o, "phone"),
            string(o, "email"),
        ]);
        composition["custodian"] = book.add("Organization", resource, &details);
    }
    let asof = text(d, "as_of")?;
    let scope = if d["encounter"].is_object() {
        let (link, caption) = care::visit(&mut book, &d["encounter"])?;
        composition["encounter"] = link.clone();
        book.encounter = Some(link);
        format!("Visit {caption}")
    } else {
        let start = string(d, "from");
        let through = text(d, "through")?;
        if start.is_empty() {
            format!("History through {through}")
        } else {
            format!("History from {start} through {through}")
        }
    };
    book.note("Scope",&format!("{scope}. Selected information as of {asof}. This patient summary is a subset of a fictional record."));
    book.note("From your care team", text(d, "message")?);
    care::events(&mut book, d)?;
    observations::vital_signs(&mut book, d)?;
    care::lists(&mut book, d)?;
    for h in d["instructions"].as_array().into_iter().flatten() {
        let date = words(&[
            string(h, "day"),
            string(h, "language"),
            string(h, "provider"),
        ]);
        book.note(text(h, "title")?, &format!("{date}\n{}", text(h, "body")?));
    }
    book.note("Next steps", string(d, "next_steps"));
    book.note("How to reach us", string(d, "contact"));
    composition["section"] = json!(book.sections);
    composition["text"] = narrative(&intro);
    composition["id"] = json!(book.ids[0]);
    composition["resourceType"] = json!("Composition");
    book.entries[0]["resource"] = composition;
    let bundle = json!({
      "resourceType":"Bundle","id":id,"meta":{"lastUpdated":time},
      "type":"document","timestamp":time,
      "identifier":{"system":"urn:ietf:rfc:3986","value":format!("urn:uuid:{id}")},
      "entry":book.entries
    });
    Ok((bundle, book.ids))
}
