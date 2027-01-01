use super::*;
fn reviewer(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "reviewer_id")?;
    team::directory(c)?
        .into_iter()
        .find(|r| r["id"] == id && (r["role"] == "clinician" || r["role"] == "admin"))
        .ok_or_else(|| bad("Choose an active clinical reviewer"))
}
pub(super) fn pending(c: &Connection, pid: i64) -> ApiResult<Vec<Value>> {
    let mut replaced = std::collections::BTreeSet::new();
    let drafts = list(c, DRAFT)?;
    for d in &drafts {
        if let Some(previous) = d["prior_draft_id"].as_i64() {
            replaced.insert(previous);
        }
    }
    for h in list(c, HISTORY)? {
        if let Some(id) = h["draft_id"].as_i64() {
            replaced.insert(id);
        }
    }
    Ok(drafts
        .into_iter()
        .filter(|d| {
            d["patient_id"] == pid
                && d["status"] == "draft"
                && !replaced.contains(&d["id"].as_i64().unwrap_or_default())
        })
        .collect())
}
pub(super) fn editable(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    pending(c, pid)?
        .into_iter()
        .find(|d| d["id"] == id)
        .ok_or_else(|| conflict("Draft already changed. Open the latest record for this patient."))
}
pub(super) fn verify(c: &Connection, d: &Value) -> ApiResult<()> {
    let pid = integer(d, "patient_id")?;
    let day = past_day(d, "service_date")?;
    if let Some(p) = linked(c, d, "procedure_id", "procedures")?
        && !matches!(
            p["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        )
    {
        return Err(bad("Choose a current procedure"));
    }
    if let Some(a) = linked(c, d, "appointment_id", "appointments")?
        && (!active(&a) || timestamp(&a, "start")?.date() != day)
    {
        return Err(bad("Choose an appointment on the same date"));
    }
    if let Some(old) = linked(c, d, "legacy_id", "specialty_records")?
        && (old["record_type"] != "Prescription history"
            || old["service_date"] != d["service_date"]
            || list(c, "specialty_records")?
                .iter()
                .any(|s| s["supersedes_id"] == old["id"]))
    {
        return Err(conflict(
            "Choose a current prescription history note on this date",
        ));
    }
    if d["purpose"] == "record" {
        if !d["previous_id"].is_null() {
            return Err(bad("Choose a correction or renewal for an existing entry"));
        }
    } else {
        let before = current(c, pid, integer(d, "previous_id")?)?;
        if d["purpose"] == "renewal"
            && (!same(&d["medication"]["name"], &before["medication"]["name"])
                || date(&before, "service_date")? > day)
        {
            return Err(bad(
                "A renewal needs the same medication on or after its earlier date",
            ));
        }
        text(d, "reason")?;
    }
    if !d["template_id"].is_null() {
        let t = record(c, LIBRARY, integer(d, "template_id")?)?;
        if t["status"] != "active" || t["revision"] != d["template_revision"] {
            return Err(conflict(
                "Template changed. Review or detach the template before continuing.",
            ));
        }
    } else if !d["template_revision"].is_null() {
        return Err(bad("Choose a template for this version"));
    }
    directory::pharmacy(c, d)?;
    Ok(())
}
pub(super) async fn draft(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "prior_draft_id",
            "purpose",
            "previous_id",
            "reason",
            "source",
            "service_date",
            "provider",
            "medication",
            "pharmacy_id",
            "pharmacy_revision",
            "template_id",
            "template_revision",
            "procedure_id",
            "appointment_id",
            "legacy_id",
            "notes",
            "reviewer_id",
            "due_date",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, DRAFT, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let pid = integer(&v, "patient_id")?;
    let patient = record(&tx, "patients", pid)?;
    choice(&v, "purpose", &["record", "renewal", "correction"])?;
    choice(
        &v,
        "source",
        &["Patient report", "Outside record", "Practice simulation"],
    )?;
    let day = past_day(&v, "service_date")?;
    let due = canonical_day(text(&v, "due_date")?)?;
    if due < day {
        return Err(bad("Review date cannot be before the recorded date"));
    }
    let mut d = json!({"patient_id":pid,"status":"draft","prior_draft_id":v["prior_draft_id"],"previous_id":v["previous_id"],
        "purpose":text(&v,"purpose")?,"source":text(&v,"source")?,"service_date":day,
        "provider":line(&v,"provider",true)?,"medication":medication(&v["medication"])?,
        "notes":optional(&v,"notes")?,"reason":optional(&v,"reason")?,"reviewer":reviewer(&tx,&v)?,
        "due_date":due,"request_id":v["request_id"],"fingerprint":fingerprint});
    for key in [
        "pharmacy_id",
        "pharmacy_revision",
        "template_id",
        "template_revision",
        "procedure_id",
        "appointment_id",
        "legacy_id",
    ] {
        d[key] = v[key].clone();
    }
    if !d["prior_draft_id"].is_null() {
        let latest = editable(&tx, pid, integer(&d, "prior_draft_id")?)?;
        if latest["purpose"] != d["purpose"] || latest["previous_id"] != d["previous_id"] {
            return Err(bad("Keep the original purpose and linked history"));
        }
    }
    verify(&tx, &d)?;
    if pending(&tx, pid)?.iter().any(|other| {
        other["id"] != d["prior_draft_id"]
            && ((!d["previous_id"].is_null() && d["previous_id"] == other["previous_id"])
                || (same(&other["medication"]["name"], &d["medication"]["name"])
                    && other["service_date"] == d["service_date"]))
    }) {
        return Err(conflict(
            "An open review already covers this entry or medication and date",
        ));
    }
    d["pharmacy"] = directory::pharmacy(&tx, &d)?;
    d["chart_name"] = patient["name"].clone();
    let saved = create(&tx, DRAFT, d)?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(super) async fn discard(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["patient_id", "draft_id", "reason", "request_id", "confirm"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, DRAFT, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let d = editable(&tx, integer(&v, "patient_id")?, integer(&v, "draft_id")?)?;
    let out = create(
        &tx,
        DRAFT,
        json!({"patient_id":d["patient_id"],"status":"discarded","prior_draft_id":d["id"],"reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
