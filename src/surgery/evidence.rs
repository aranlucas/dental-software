//! Capture only identifiers and relevant display fields. The appointment,
//! signed medical lists and form originals remain in their original charts.
use super::*;
fn selections(v: &Value, k: &str, n: usize) -> ApiResult<Vec<i64>> {
    let mut seen = BTreeSet::new();
    v[k].as_array()
        .filter(|a| a.len() <= n)
        .ok_or_else(|| bad(&format!("Select up to {n} records for {k}.")))?
        .iter()
        .map(|id| {
            id.as_i64()
                .filter(|id| *id > 0 && seen.insert(*id))
                .ok_or_else(|| bad("Select each chart record once."))
        })
        .collect()
}
pub(super) fn visit(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let a = on_patient(c, pid, "appointments", id)?;
    if !active(&a) {
        return Err(conflict(
            "The appointment was cancelled or missed. Choose a different visit.",
        ));
    }
    Ok(
        json!({"id":a["id"],"start":a["start"],"end":a["end"],"provider":a["provider"],"operatory":a["operatory"],"office_id":a["office_id"],"procedure_ids":a["procedure_ids"]}),
    )
}
fn forms(c: &Connection, v: &Value, p: &Value) -> ApiResult<Vec<Value>> {
    let mut forms = vec![];
    let corrected = list(c, "patient_forms")?
        .iter()
        .filter_map(|f| f["correction"]["source_id"].as_i64())
        .collect::<BTreeSet<_>>();
    for id in selections(v, "form_ids", 10)? {
        let f = on_patient(c, integer(p, "id")?, "patient_forms", id)?;
        forms::verify(&f)?;
        if corrected.contains(&id)
            || ["name", "dob"]
                .iter()
                .any(|k| f["patient_snapshot"][*k] != p[*k])
        {
            return Err(conflict(
                "The form has a correction or different patient details. Review the latest signed copy.",
            ));
        }
        forms.push(json!({"id":id,"title":f["template_snapshot"]["title"],"signed_at":f["finalized_at"],"signer":f["signature"]["signer_name"],"role":f["signature"]["signer_role"],"checksum":f["sha256"]}));
    }
    Ok(forms)
}
fn services(c: &Connection, pid: i64, v: &Value, visit: &Value) -> ApiResult<Vec<Value>> {
    let mut items = vec![];
    for id in selections(v, "procedure_ids", 40)? {
        let item = on_patient(c, pid, "procedures", id)?;
        if !matches!(
            item["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        ) || !visit["procedure_ids"]
            .as_array()
            .is_some_and(|s| s.iter().any(|value| *value == id))
        {
            return Err(bad("Choose a current service attached to this visit."));
        }
        items.push(json!({"id":id,"code":item["code"],"description":item["description"],"tooth":item["tooth"],"surfaces":item["surfaces"],"provider":item["provider"]}));
    }
    Ok(items)
}
pub(super) fn capture(c: &Connection, v: &Value) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    let person = record(c, "patients", pid)?;
    let identity = json!({"name":person["name"],"dob":person["dob"]});
    if person["status"] != "active" || v["identity"] != identity {
        return Err(conflict(
            "The patient's name, date of birth or status changed. Check the correct chart.",
        ));
    }
    let appointment = visit(c, pid, integer(v, "appointment_id")?)?;
    if appointment != v["visit"] {
        return Err(conflict(
            "The appointment, services or care team changed. Review the current visit.",
        ));
    }
    let day = past_day(v, "service_date")?;
    let procedures = services(c, pid, v, &appointment)?;
    let selected = v.get("selected_services").unwrap_or(&Value::Null);
    if !(procedures.is_empty() && selected.is_null()) && *selected != json!(procedures) {
        return Err(conflict(
            "The linked procedure details changed. Review the visit services before signing.",
        ));
    }
    let printed = forms(c, v, &person)?;
    let forms_text = printed
        .iter()
        .map(|f| {
            format!(
                "#{} · {} · {}",
                f["id"],
                f["title"].as_str().unwrap_or_default(),
                f["signed_at"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let service_summary = procedures
        .iter()
        .map(|s| {
            format!(
                "#{} · {} {} {} {}",
                s["id"],
                s["code"].as_str().unwrap_or_default(),
                s["description"].as_str().unwrap_or_default(),
                s["tooth"].as_str().unwrap_or_default(),
                s["surfaces"].as_str().unwrap_or_default()
            )
            .trim()
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let medical = medical::checked(c, pid, v)?;
    let health = care::current_review(c, v)?;
    let vital = vitals::for_exam(c, v, day)?;
    let referral=linked(c,v,"referral_id","referrals")?.map(|r|json!({"id":r["id"],"contact":r["contact"],"reason":r["reason"],"direction":r["direction"]}));
    Ok(
        json!({"identity":identity,"appointment_id":appointment["id"],"visit":appointment,"forms":printed,"services":procedures,"form_ids":v["form_ids"],"procedure_ids":v["procedure_ids"],
    "form_summary":forms_text,"service_summary":service_summary,"vital_id":v["vital_id"],"vital_reading":vital,"medical_snapshot":medical,"health_review_id":health.map(|h|h["id"].clone()),"referral_id":v["referral_id"],"referral":referral}),
    )
}
