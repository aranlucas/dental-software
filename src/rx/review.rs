use super::*;
fn build(c: &Connection, v: &Value) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    let d = drafts::editable(c, pid, integer(v, "draft_id")?)?;
    let actor = auth::actor_snapshot().ok_or_else(|| bad("Sign in to review the entry"))?;
    if actor["id"] != d["reviewer"]["id"] {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the assigned reviewer can finalize this record. Reassign it first if needed."
                .into(),
        ));
    }
    drafts::verify(c, &d)?;
    let patient = record(c, "patients", pid)?;
    let context = medical::context(c, pid)?;
    let health = list(c, "health_reviews")?
        .into_iter()
        .rfind(|r| r["patient_id"] == pid);
    let active = medical::latest(c, pid)?
        .into_iter()
        .filter(|e| e["status"] == "active")
        .collect::<Vec<_>>();
    let mut warnings = Vec::new();
    for m in &active {
        if same(&m["title"], &d["medication"]["name"])
            && (m["category"] == "allergy" || m["category"] == "medication")
        {
            warnings.push(format!(
                "Same name on the {} list · entry #{}",
                text(m, "category")?,
                integer(m, "id")?
            ));
        }
    }
    let entries = list(c, HISTORY)?;
    for e in entries.iter().filter(|e| {
        e["patient_id"] == pid
            && e["status"] == "recorded"
            && e["id"] != d["previous_id"]
            && same(&e["medication"]["name"], &d["medication"]["name"])
    }) {
        if !entries.iter().any(|other| other["previous_id"] == e["id"]) {
            warnings.push(format!(
                "Same name in current prescription history · entry #{}",
                integer(e, "id")?
            ));
        }
    }
    let preference = directory::preferred(c, pid)?;
    if let Some(p) = &preference
        && !p["pharmacy"].is_null()
        && p["pharmacy"] != d["pharmacy"]
    {
        warnings.push("Selected pharmacy differs from the saved preference".to_owned());
    }
    let mut result = json!({"patient_id":pid,"chart_name":patient["name"],"dob":patient["dob"],"draft":d,"reviewer":actor,
        "health_review":health,"medical_alerts":patient["medical_alerts"],"medical_snapshot":context,
        "active_entries":active,"preference":preference,"warnings":warnings});
    result["digest"] = json!(sha256_hex(&result.to_string()));
    Ok(result)
}
pub(super) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "draft_id"])?;
    let c = lock(&db)?;
    let review = build(&c, &v)?;
    audit(&c, "review_rx_history", DRAFT, integer(&v, "draft_id")?)?;
    Ok(Json(review))
}
fn summary(m: &Value) -> String {
    ["name", "strength", "form"]
        .iter()
        .filter_map(|k| m[k].as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(super) async fn sign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "draft_id",
            "digest",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, HISTORY, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let ready = build(&tx, &v)?;
    if text(&v, "digest")? != ready["digest"] {
        return Err(conflict(
            "The chart, preference or medical review changed. Repeat the review.",
        ));
    }
    let note = if ready["warnings"] != json!([]) {
        text(&v, "note")?
    } else {
        optional(&v, "note")?
    };
    let d = &ready["draft"];
    if d["source"] == "Practice simulation" {
        for key in ["directions", "quantity"] {
            text(&d["medication"], key)?;
        }
    }
    let mut entry = json!({"draft_id":d["id"],"status":"recorded","description":summary(&d["medication"]),
         "medical_snapshot":ready["medical_snapshot"],"health_review_id":ready["health_review"]["id"],
         "medical_alerts":ready["medical_alerts"],"warnings":ready["warnings"],"review_note":note,
         "preferred_pharmacy":ready["preference"]["pharmacy"],"request_id":v["request_id"],"fingerprint":fingerprint});
    for key in [
        "patient_id",
        "service_date",
        "source",
        "purpose",
        "provider",
        "medication",
        "reason",
        "previous_id",
        "template_id",
        "template_revision",
        "pharmacy",
        "procedure_id",
        "appointment_id",
        "legacy_id",
        "notes",
    ] {
        entry[key] = d[key].clone();
    }
    let saved = create(&tx, HISTORY, entry)?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(super) async fn close(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "previous_id",
            "status",
            "service_date",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, HISTORY, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let prev = current(&tx, pid, integer(&v, "previous_id")?)?;
    choice(&v, "status", &["ended", "void"])?;
    let day = past_day(&v, "service_date")?;
    if day < date(&prev, "service_date")? {
        return Err(bad("Entry date cannot precede the original record"));
    }
    if drafts::pending(&tx, pid)?
        .iter()
        .any(|d| d["previous_id"] == prev["id"])
    {
        return Err(conflict(
            "Finish or discard the linked review before ending this entry",
        ));
    }
    let saved = create(
        &tx,
        HISTORY,
        json!({"patient_id":pid,"previous_id":prev["id"],"status":text(&v,"status")?,
        "purpose":"closure","description":prev["description"],"service_date":day,"reason":text(&v,"reason")?,
        "request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
