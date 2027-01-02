use super::*;
pub(super) fn evidence(
    c: &Connection,
    request: &Value,
    day: NaiveDate,
    record: &mut Value,
) -> ApiResult<()> {
    let pid = integer(request, "patient_id")?;
    let health = care::current_review(c, request)?;
    record["health_review_id"] = health.map_or(Value::Null, |r| r["id"].clone());
    record["medical_snapshot"] = medical::checked(c, pid, request)?;
    if let Some(visit) = linked(c, request, "appointment_id", "appointments")? {
        if !active(&visit) || timestamp(&visit, "start")?.date() != day {
            return Err(bad(
                "Choose an appointment on this date that was not cancelled or missed.",
            ));
        }
        record["appointment_id"] = visit["id"].clone();
        record["appointment_start"] = visit["start"].clone();
    }
    if let Some(service) = linked(c, request, "procedure_id", "procedures")? {
        if !matches!(
            service["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        ) || service["tooth"]
            .as_str()
            .is_some_and(|t| !t.is_empty() && record["tooth"] != t)
        {
            return Err(bad(
                "Choose a current service for this tooth or a general service.",
            ));
        }
        record["procedure_id"] = service["id"].clone();
        record["procedure"] = json!({"code":service["code"],"description":service["description"],"status":service["status"]});
    }
    if let Some(note) = linked(c, request, "signed_note_id", "signed_notes")? {
        if date(&note, "service_date")? != day {
            return Err(bad("Choose a progress note for this date."));
        }
        record["signed_note_id"] = note["id"].clone();
    }
    if let Some(referral) = linked(c, request, "referral_id", "referrals")? {
        if referral["tooth"]
            .as_str()
            .is_some_and(|t| !t.is_empty() && record["tooth"] != t)
        {
            return Err(bad("The referral must match the case tooth."));
        }
        record["referral_id"] = referral["id"].clone();
    }
    let ids = request["series_ids"]
        .as_array()
        .filter(|v| v.len() <= 8)
        .ok_or_else(|| bad("Select up to eight signed image series."))?;
    let mut images = vec![];
    let mut seen = BTreeSet::new();
    for id in ids {
        let id = id
            .as_i64()
            .filter(|n| seen.insert(*n))
            .ok_or_else(|| bad("Choose each series once."))?;
        let series = on_patient(c, pid, "image_series", id)?;
        if series["status"] != "final" || date(&series, "service_date")? > day {
            return Err(bad("Use signed image series through this service date."));
        }
        images.push(json!({"id":id,"title":series["title"],"version":series["version"],"service_date":series["service_date"]}));
    }
    record["images"] = json!(images);
    record["series_ids"] = json!(ids);
    Ok(())
}
