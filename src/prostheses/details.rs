use super::*;
fn short<'a>(v: &'a Value, key: &str, required: bool) -> ApiResult<&'a str> {
    let value = if required {
        text(v, key)?
    } else {
        optional(v, key)?
    };
    if value.len() > 200 || value.chars().any(char::is_control) {
        return Err(bad(&format!("Keep {key} to a short line")));
    }
    Ok(value)
}
fn arch(tooth: &str) -> ApiResult<&'static str> {
    if !teeth::universal(tooth) {
        return Err(bad("Enter Universal tooth numbers or primary letters"));
    }
    let upper = if let Ok(n) = tooth.parse::<i64>() {
        n <= 16 || (51..=66).contains(&n)
    } else {
        tooth.as_bytes()[0] <= b'J'
    };
    Ok(if upper { "upper" } else { "lower" })
}
fn in_arch(name: &str, tooth: &str) -> ApiResult<bool> {
    let target = arch(tooth)?;
    Ok(name == "both" || target == name)
}
fn teeth(v: &Value, key: &str, occupied: &mut BTreeSet<String>) -> ApiResult<Vec<String>> {
    let mut values = Vec::new();
    for raw in v[key]
        .as_array()
        .filter(|a| a.len() <= 64)
        .ok_or_else(|| bad("Enter the selected sites and supports"))?
    {
        let tooth = raw
            .as_str()
            .ok_or_else(|| bad("Choose valid tooth identifiers"))?;
        if !in_arch(text(v, "arch")?, tooth)? || !occupied.insert(tooth.to_owned()) {
            return Err(bad(
                "Choose distinct sites and supports within the same arch",
            ));
        }
        values.push(tooth.to_owned());
    }
    Ok(values)
}
fn matching(v: &Value, tooth: &str) -> ApiResult<bool> {
    if tooth.is_empty() {
        return Ok(true);
    }
    let fits = in_arch(text(v, "arch")?, tooth)?;
    let included = |key: &str| {
        v[key]
            .as_array()
            .is_some_and(|a| a.iter().any(|n| n == tooth))
    };
    Ok(fits
        && (matches!(
            v["kind"].as_str(),
            Some("complete" | "overdenture" | "guard" | "retainer" | "other")
        ) || included("sites")
            || included("supports")))
}
fn registration(c: &Connection, input: &Value, when: NaiveDate) -> ApiResult<Value> {
    let pid = integer(input, "patient_id")?;
    let v = &input["details"];
    object(
        v,
        &[
            "kind",
            "arch",
            "label",
            "source",
            "sites",
            "supports",
            "placement",
            "placed_on",
            "previous_id",
            "previous_revision",
            "prior_date",
            "replacement_reason",
            "reference",
            "maker",
            "material",
            "shade",
            "serial",
            "warranty_end",
            "legacy_id",
            "implant_ids",
        ],
    )?;
    choice(
        v,
        "kind",
        &[
            "crown",
            "bridge",
            "partial",
            "complete",
            "overdenture",
            "guard",
            "retainer",
            "other",
        ],
    )?;
    choice(v, "arch", &["upper", "lower", "both"])?;
    choice(v, "source", &["office", "outside"])?;
    choice(v, "placement", &["initial", "replacement", "unknown"])?;
    let mut occupied = BTreeSet::new();
    let sites = teeth(v, "sites", &mut occupied)?;
    let supports = teeth(v, "supports", &mut occupied)?;
    let kind = text(v, "kind")?;
    if v["arch"] == "both" && !matches!(kind, "other" | "guard" | "retainer") {
        return Err(bad("Choose a single arch for this device"));
    }
    let ok = match kind {
        "crown" => sites.len() == 1 && supports.is_empty(),
        "bridge" => !sites.is_empty() && !supports.is_empty(),
        "partial" => !sites.is_empty(),
        "complete" => sites.is_empty() && supports.is_empty(),
        _ => true,
    };
    if !ok {
        return Err(bad(
            "Choose a crown site, pontic and supports for a bridge, replaced sites for a partial, or a whole arch for a full denture",
        ));
    }
    let area = if sites.is_empty() {
        "Whole arch".to_owned()
    } else {
        format!("Sites {}", sites.join(", "))
    };
    let coverage = if supports.is_empty() {
        area
    } else {
        format!("{area} · Supports {}", supports.join(", "))
    };
    let placed = optional(v, "placed_on")?;
    if !placed.is_empty() && canonical_day(placed)? > when {
        return Err(bad("Placement cannot be after the recorded service"));
    }
    if v["source"] == "office" && (placed != when.to_string() || v["placement"] == "unknown") {
        return Err(bad(
            "For an office placement use the service date and indicate initial or replacement",
        ));
    }
    let end = optional(v, "warranty_end")?;
    if !end.is_empty()
        && canonical_day(end)?
            < if placed.is_empty() {
                when
            } else {
                canonical_day(placed)?
            }
    {
        return Err(bad("Warranty cannot end before placement or registration"));
    }
    let prior_date = optional(v, "prior_date")?;
    let replace = v["placement"] == "replacement";
    if !replace
        && (!v["previous_id"].is_null()
            || !prior_date.is_empty()
            || !optional(v, "replacement_reason")?.is_empty())
    {
        return Err(bad("Prior placement details apply only to replacements"));
    }
    let reason = if replace {
        text(v, "replacement_reason")?
    } else {
        ""
    };
    if !prior_date.is_empty()
        && canonical_day(prior_date)?
            > if placed.is_empty() {
                when
            } else {
                canonical_day(placed)?
            }
    {
        return Err(bad("A prior placement cannot follow its replacement"));
    }
    if let Some(previous) = v["previous_id"].as_i64() {
        let prev = on_patient(c, pid, DEVICE, previous)?;
        if prev["placed_on"] != prior_date || prev["revision"] != v["previous_revision"] {
            return Err(conflict(
                "Review the earlier prosthesis and its original placement date",
            ));
        }
    } else if !v["previous_id"].is_null() || !v["previous_revision"].is_null() {
        return Err(bad("Choose an earlier prosthesis"));
    }
    if !v["legacy_id"].is_null() {
        let old = on_patient(c, pid, "specialty_records", integer(v, "legacy_id")?)?;
        if old["record_type"] != "Prosthesis"
            || list(c, "specialty_records")?
                .iter()
                .any(|r| r["supersedes_id"] == old["id"])
        {
            return Err(conflict("Choose a current prosthesis specialty record"));
        }
    }
    let mut fixtures = BTreeSet::new();
    let mut fixture_details = Vec::new();
    for value in v["implant_ids"]
        .as_array()
        .filter(|a| a.len() <= 32)
        .ok_or_else(|| bad("Choose at most 32 fixture links"))?
    {
        let id = value
            .as_i64()
            .filter(|id| fixtures.insert(*id))
            .ok_or_else(|| bad("Choose distinct implant links"))?;
        let fixture = on_patient(c, pid, "implant_devices", id)?;
        fixture_details.push(json!({"id":id,"registration_id":fixture["registered_id"],"tooth":fixture["tooth"],"manufacturer":fixture["manufacturer"],"reference":fixture["reference"],"serial":fixture["serial"],"placed_on":fixture["placed_on"]}));
        if fixture["component"] != "fixture"
            || !matches!(fixture["status"].as_str(), Some("placed" | "restored"))
            || !matching(v, text(&fixture, "tooth")?)?
            || date(&fixture, "placed_on")? > when
        {
            return Err(bad(
                "Choose fixtures in the recorded area that were placed by this service date",
            ));
        }
    }
    let mut out = json!({"kind":kind,"arch":v["arch"],"label":short(v,"label",true)?,"sites":sites,"supports":supports,"coverage":coverage,
        "source":v["source"],"placement":v["placement"],"placed_on":placed,"previous_id":v["previous_id"],"prior_date":prior_date,
        "replacement_reason":reason,"legacy_id":v["legacy_id"],"implant_ids":fixtures,"fixture_details":fixture_details,"previous_revision":v["previous_revision"],"warranty_end":end});
    for k in ["reference", "maker", "material", "shade", "serial"] {
        out[k] = json!(short(v, k, false)?);
    }
    Ok(out)
}
pub(super) fn prepare(c: &Connection, v: &Value, device: &Value) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    let when = past_day(v, "service_date")?;
    let action = text(v, "action")?;
    let mut entry = if action == "register" {
        registration(c, v, when)?
    } else {
        if !v["details"].is_null() {
            return Err(bad("Change the registration separately"));
        }
        let mut base = json!({});
        for key in ["label", "kind", "arch", "sites", "supports", "coverage"] {
            base[key] = device[key].clone();
        }
        base
    };
    let review = optional(v, "review_date")?;
    if !review.is_empty() && (canonical_day(review)? <= when || matches!(action, "remove" | "lost"))
    {
        return Err(bad("Use a later review date for an active device"));
    }
    entry["review_date"] = json!(review);
    entry["service_date"] = json!(when);
    entry["provider"] = json!(short(v, "provider", true)?);
    entry["notes"] = json!(text(v, "notes")?);
    if let Some(a) = linked(c, v, "appointment_id", "appointments")? {
        if !active(&a) || timestamp(&a, "start")?.date() != when {
            return Err(bad("Choose a visit on the service day"));
        }
        entry["appointment_id"] = a["id"].clone();
        entry["visit_start"] = a["start"].clone();
    }
    if let Some(d) = linked(c, v, "document_id", "documents")? {
        entry["document_id"] = d["id"].clone();
        entry["document_name"] = d["name"].clone();
        entry["document_revision"] = d["revision"].clone();
    }
    if let Some(case) = linked(c, v, "lab_case_id", "lab_cases")? {
        if case["status"] != "delivered"
            || case["delivery_day"].is_string() && date(&case, "delivery_day")? > when
        {
            return Err(bad("Choose lab work delivered by the service date"));
        }
        entry["lab_case_id"] = case["id"].clone();
        entry["lab_revision"] = case["revision"].clone();
        entry["order_id"] = case["slip_id"].clone();
        entry["laboratory"] = case["lab_snapshot"]["name"].clone();
    }
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    for raw in v["procedure_ids"]
        .as_array()
        .filter(|ids| ids.len() <= 64)
        .ok_or_else(|| bad("Choose up to 64 treatment links"))?
    {
        let id = raw
            .as_i64()
            .filter(|n| seen.insert(*n))
            .ok_or_else(|| bad("Choose distinct procedure links"))?;
        let p = on_patient(c, pid, "procedures", id)?;
        if !matches!(
            p["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        ) || !matching(&entry, p["tooth"].as_str().unwrap_or(""))?
        {
            return Err(bad("Choose current treatment in this arch and area"));
        }
        names.push(text(&p, "code")?.to_owned());
    }
    entry["procedure_ids"] = json!(seen);
    entry["code"] = json!(names.join(", "));
    Ok(entry)
}
