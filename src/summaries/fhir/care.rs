use super::*;
fn appointment_caption(a: &Value) -> String {
    words(&[
        string(a, "start"),
        string(a, "end"),
        string(a, "provider"),
        string(a, "office"),
    ])
}
pub(super) fn visit(b: &mut Book, a: &Value) -> ApiResult<(Value, String)> {
    let start = local(text(a, "start")?)?;
    let end = local(text(a, "end")?)?;
    let label = appointment_caption(a);
    let mut encounter = json!({
       "status":"finished","class":{"system":"http://terminology.hl7.org/CodeSystem/v3-ActCode","code":"AMB"},
       "period":{"start":start,"end":end},"subject":b.patient,
    });
    if !string(a, "provider").is_empty() {
        encounter["participant"] = json!([{"individual":{"display":a["provider"]}}])
    }
    if !string(a, "office").is_empty() {
        encounter["serviceProvider"] = json!({"display":a["office"]})
    }
    let link = b.add(
        "Encounter",
        encounter,
        &format!("Completed dental visit. Appointment times and provider: {label}"),
    );
    Ok((link, label))
}
fn location(p: &Value) -> String {
    let mut parts = vec![];
    let tooth = string(p, "tooth");
    if !tooth.is_empty() {
        parts.push(format!("Tooth {tooth}"))
    }
    let surfaces = &p["surfaces"];
    let used = match surfaces.as_array() {
        Some(a) => a
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        _ => string(p, "surfaces").to_string(),
    };
    if !used.is_empty() {
        parts.push(format!("Surfaces {used}"))
    }
    parts.join(" · ")
}
fn procedure(b: &mut Book, part: &mut Part, p: &Value, done: bool) -> ApiResult<()> {
    let code = text(p, "code")?;
    let name = words(&[string(p, "description"), code]);
    // Clinic codes have no declared external system. Preserve the exact local
    // text without representing these values as CDT or SNOMED identifiers.
    let site = location(p);
    let mut value = json!({"code":{"text":name},"subject":b.patient});
    if !site.is_empty() {
        value["bodySite"] = json!([{"text":site}])
    }
    let label = words(&[&name, &site, string(p, "day"), string(p, "provider")]);
    let kind = if done {
        value["status"] = json!("completed");
        value["performedDateTime"] = p["day"].clone();
        if let Some(link) = &b.encounter {
            value["encounter"] = link.clone()
        }
        if !string(p, "provider").is_empty() {
            value["performer"] = json!([{"actor":{"display":p["provider"]}}])
        }
        "Procedure"
    } else {
        value["status"] = json!("active");
        value["intent"] = json!("plan");
        "ServiceRequest"
    };
    let narrative = if done {
        format!("Completed treatment. {label}")
    } else {
        format!("Accepted plan, still to complete. {label}")
    };
    part.push(b.add(kind, value, &narrative), label);
    Ok(())
}
pub(super) fn events(b: &mut Book, d: &Value) -> ApiResult<()> {
    if let Some(visits) = d["visits"].as_array() {
        let mut part = Part::default();
        for a in visits {
            let (link, label) = visit(b, a)?;
            part.push(link, label);
        }
        part.add(
            b,
            "Completed visits",
            "No completed visits recorded for this period.",
        );
    }
    for (key, title) in [
        ("completed", "Completed treatment"),
        ("accepted", "Accepted treatment still to complete"),
    ] {
        let Some(services) = d[key].as_array() else {
            continue;
        };
        let mut part = Part::default();
        for p in services {
            procedure(b, &mut part, p, key == "completed")?;
        }
        part.add(
            b,
            title,
            "No matching services in the selected information.",
        );
    }
    if let Some(visits) = d["upcoming"].as_array() {
        let mut part = Part::default();
        for a in visits {
            let caption = appointment_caption(a);
            let start = local(text(a, "start")?)?;
            let end = local(text(a, "end")?)?;
            let mut item = json!({"status":"booked","start":start,"end":end,"participant":[{"actor":b.patient,"status":"needs-action"}]});
            if !string(a, "provider").is_empty() {
                item["participant"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"actor":{"display":a["provider"]},"status":"needs-action"}))
            }
            if !string(a, "office").is_empty() {
                item["description"] = a["office"].clone()
            }
            part.push(
                b.add(
                    "Appointment",
                    item,
                    &format!(
                        "Scheduled dental visit. {caption}. Ask the practice to confirm attendance."
                    ),
                ),
                caption,
            );
        }
        part.add(
            b,
            "Later appointments",
            "No later appointments on this copy.",
        );
    }
    Ok(())
}
fn allergy(b: &Book, item: &Value) -> ApiResult<Value> {
    let mut reaction = json!({"manifestation":[{"text":text(item,"reaction")?}]});
    if matches!(string(item, "severity"), "Mild" | "Moderate" | "Severe") {
        reaction["severity"] = json!(string(item, "severity").to_ascii_lowercase())
    }
    Ok(
        json!({"patient":b.patient,"clinicalStatus":concept("http://terminology.hl7.org/CodeSystem/allergyintolerance-clinical","active"),
        "code":{"text":item["title"]},"reaction":[reaction]}),
    )
}
pub(super) fn lists(b: &mut Book, d: &Value) -> ApiResult<()> {
    for (key, title) in [
        ("allergy", "Allergies"),
        ("condition", "Health conditions"),
        ("medication", "Reported medications"),
    ] {
        if d[key].is_null() {
            continue;
        }
        let mut part = Part::default();
        let group = &d[key];
        let stamp = words(&[text(group, "reviewed_on")?, text(group, "result")?]);
        part.lines.push(format!("List review · {stamp}"));
        for item in group["items"].as_array().into_iter().flatten() {
            let title = text(item, "title")?;
            let onset = string(item, "started_on");
            let label = words(&[
                title,
                string(item, "reaction"),
                string(item, "severity"),
                onset,
            ]);
            let (kind, mut resource) = match key {
                "allergy" => ("AllergyIntolerance", allergy(b, item)?),
                "condition" => (
                    "Condition",
                    json!({"subject":b.patient,"clinicalStatus":concept("http://terminology.hl7.org/CodeSystem/condition-clinical","active"),"code":{"text":title}}),
                ),
                _ => (
                    "MedicationStatement",
                    json!({"subject":b.patient,"status":"active","medicationCodeableConcept":{"text":title}}),
                ),
            };
            if !onset.is_empty() {
                canonical_day(onset)?;
                if key == "medication" {
                    resource["effectivePeriod"] = json!({"start":onset})
                } else {
                    resource["onsetDateTime"] = json!(onset)
                }
            }
            let description =
                format!("Active {key} on the reviewed list. {label}. List review · {stamp}.");
            part.push(b.add(kind, resource, &description), label);
        }
        // An empty reconciled list means exactly what the signed finding
        // says. Never synthesize a negative diagnosis, allergy or statement.
        part.add(b, title, "");
    }
    Ok(())
}
