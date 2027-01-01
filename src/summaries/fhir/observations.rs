use super::*;
const LOINC: &str = "http://loinc.org";
// Only assign a standard code when quantity and units are explicit.
// Preserve remaining measurements by name in their original units.
fn coding(key: &str, unit: &str) -> Option<(&'static str, &'static str)> {
    Some(match (key, unit) {
        ("systolic", "mmHg") => ("8480-6", "mm[Hg]"),
        ("diastolic", "mmHg") => ("8462-4", "mm[Hg]"),
        ("pulse", "bpm") => ("8867-4", "/min"),
        ("respirations", "breaths/min") => ("9279-1", "/min"),
        ("temperature", "°C") => ("8310-5", "Cel"),
        ("temperature", "°F") => ("8310-5", "[degF]"),
        ("height", "cm") => ("8302-2", "cm"),
        ("height", "in") => ("8302-2", "[in_i]"),
        ("weight", "kg") => ("29463-7", "kg"),
        ("weight", "lb") => ("29463-7", "[lb_av]"),
        ("bmi", "kg/m²") => ("39156-5", "kg/m2"),
        _ => return None,
    })
}
fn category() -> Value {
    json!([concept(
        "http://terminology.hl7.org/CodeSystem/observation-category",
        "vital-signs"
    )])
}
fn measured(r: &Value) -> ApiResult<(String, Value, bool)> {
    let unit = text(r, "unit")?;
    let key = text(r, "key")?;
    let title = text(r, "title")?;
    let raw = text(r, "value")?;
    let number = raw
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| bad("Check a signed measurement."))?;
    let mut q = json!({"unit":unit,"value":number});
    let mut code = json!({"text":title});
    let terms = coding(key, unit);
    if let Some((loinc, qty)) = terms {
        q["system"] = json!("http://unitsofmeasure.org");
        q["code"] = json!(qty);
        code["coding"] = concept(LOINC, loinc)["coding"].clone();
    }
    let mut label = format!("{title} {raw} {unit}");
    if r["calculated"] == true {
        label.push_str(" (calculated)")
    }
    Ok((
        label,
        json!({"code":code,"valueQuantity":q}),
        terms.is_some(),
    ))
}
pub(super) fn vital_signs(b: &mut Book, d: &Value) -> ApiResult<()> {
    let Some(sets) = d["vitals"].as_array() else {
        return Ok(());
    };
    let mut part = Part::default();
    for set in sets {
        let when = format!("{}T{}", text(set, "day")?, text(set, "time")?);
        let context = text(set, "context")?;
        let at = local(&when)?;
        let mut standard = json!({"subject":b.patient,"status":"final","effectiveDateTime":at,"note":[{"text":context}]});
        let performer = string(set, "performer");
        if !performer.is_empty() {
            standard["performer"] = json!([{"display":performer}])
        }
        if let Some(v) = &b.encounter {
            standard["encounter"] = v.clone()
        }
        let mut components = vec![];
        let mut bp = vec![];
        for r in set["readings"].as_array().into_iter().flatten() {
            let (description, mut value, known) = measured(r)?;
            if matches!(string(r, "key"), "systolic" | "diastolic") {
                components.push(value);
                bp.push(description);
                continue;
            }
            if known {
                value["category"] = category()
            }
            if r["calculated"] == true {
                value["method"] = json!({"text":"Calculated from recorded height and weight"})
            }
            value
                .as_object_mut()
                .unwrap()
                .extend(standard.as_object().unwrap().clone());
            let caption = words(&[&when, context, performer, &description]);
            part.push(b.add("Observation", value, &caption), caption);
        }
        if !components.is_empty() {
            if components.len() != 2 {
                return Err(bad("Review the signed blood pressure pair."));
            }
            let caption = words(&[&when, context, performer, &bp.join(", ")]);
            standard["category"] = category();
            standard["component"] = json!(components);
            standard["code"] = concept(LOINC, "85354-9");
            standard["code"]["text"] = json!("Blood pressure");
            part.push(b.add("Observation", standard, &caption), caption);
        }
    }
    part.add(
        b,
        "Vital signs",
        "No current signed measurements in this selection.",
    );
    Ok(())
}
