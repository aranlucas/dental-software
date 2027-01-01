//! Review possible duplicates before chart registration and never copy
//! contact preferences, notes or history into an existing chart.
use super::*;
fn snapshot(c: &Connection, item: &Value) -> ApiResult<Value> {
    if item["status"] == "closed" {
        return Err(conflict("Reopen the inquiry first."));
    }
    let contact = &item["details"]["contact"];
    let links = sources::assignments(c)?;
    let mut picks = patient_matches::for_inquiry(c, contact)?;
    for p in &mut picks {
        let pid = integer(p, "id")?;
        let record = record(c, "patients", pid)?;
        p["source"] = links
            .get(&pid)
            .filter(|r| r["status"] == "active")
            .map(|r| r["source_id"].clone())
            .unwrap_or_default();
        p["latest_link"] = links.get(&pid).map(|r| r["id"].clone()).unwrap_or_default();
        p["identity"] = json!(sha256_hex(
            &json!([
                record["name"],
                record["dob"],
                record["phone"],
                record["home_phone"],
                record["mobile_phone"],
                record["work_phone"],
                record["email"],
                record["guarantor_id"]
            ])
            .to_string()
        ));
    }
    let can_assign = if let Some(id) = item["details"]["source"]["version_id"].as_i64() {
        match sources::active(c, id) {
            Ok(_) => true,
            Err(e) if e.0.is_client_error() => false,
            Err(e) => return Err(e),
        }
    } else {
        false
    };
    let mut result = json!({"hold":holds::preview(c,item)?,"id":item["id"],"revision":item["revision"],"can_assign":can_assign,"candidates":picks});
    result["digest"] = json!(sha256_hex(&json!([item, result]).to_string()));
    Ok(result)
}
pub(super) async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["id", "revision"])?;
    let c = lock(&db)?;
    let item = current(&c, &v)?;
    Ok(Json(snapshot(&c, &item)?))
}
fn select_patient(c: &Connection, info: &Value, report: &Value, v: &Value) -> ApiResult<Value> {
    let candidates = report["candidates"].as_array().unwrap();
    if !v["patient_id"].is_null() {
        let id = integer(v, "patient_id")?;
        let entry = candidates
            .iter()
            .find(|x| x["id"] == id)
            .ok_or_else(|| bad("Choose a chart in the reviewed list."))?;
        if !matches!(entry["status"].as_str(), Some("prospective" | "active")) {
            return Err(conflict("Review the chart status before linking."));
        }
        if entry["reasons"]
            .as_array()
            .is_some_and(|r| r.iter().any(|k| k == "different_birthdate"))
        {
            return Err(conflict(
                "Correct the birth date discrepancy before linking.",
            ));
        }
        if !v["new_status"].is_null() {
            return Err(bad("The existing chart will keep its status."));
        }
        return record(c, "patients", id);
    }
    if !candidates.is_empty() && v["different_person"] != true {
        return Err(bad(
            "Review all possible duplicates and verify this is a different person.",
        ));
    }
    if !matches!(v["new_status"].as_str(), Some("prospective" | "active")) {
        return Err(bad("Choose an active or prospective chart."));
    }
    let p = &info["contact"];
    if p["dob"] == "" {
        return Err(bad("Record a verified date of birth on the inquiry first."));
    }
    insert(
        c,
        "patients",
        json!({"name":p["name"],"phone":p["phone"],"email":p["email"],"dob":p["dob"],"status":v["new_status"]}),
    )
}
pub(super) fn appointment(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    object(v, &["start", "minutes", "provider", "operatory", "reason"])?;
    let start = timestamp(v, "start")?;
    let duration = integer(v, "minutes")?;
    if text(v, "start")? != start.format("%Y-%m-%dT%H:%M").to_string()
        || start <= Local::now().naive_local()
        || !(5..=480).contains(&duration)
        || duration % 5 != 0
    {
        return Err(bad(
            "Choose a future start and 5–480 minutes in steps of five.",
        ));
    }
    let end = start
        .checked_add_signed(chrono::Duration::minutes(duration))
        .filter(|end| end.date() == start.date())
        .ok_or_else(|| bad("Keep the appointment on the same day."))?;
    let mut visit = json!({"patient_id":pid,"provider":compact(v,"provider",true,200)?,"operatory":compact(v,"operatory",true,200)?,"reason":compact(v,"reason",true,300)?,
        "start":start.format("%Y-%m-%dT%H:%M").to_string(),"end":end.format("%Y-%m-%dT%H:%M").to_string(),"time_locked":true});
    defaults("appointments", &mut visit);
    procedure_timing::validate_save(c, &mut visit, None)?;
    insert(c, "appointments", visit)
}
pub(super) async fn register(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "id",
            "revision",
            "digest",
            "patient_id",
            "new_status",
            "different_person",
            "assign_source",
            "hold_action",
            "appointment",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, old) = signed_attempt(&tx, MATCH, &v)?;
    if let Some(r) = old {
        return Ok(Json(r));
    }
    let mut item = current(&tx, &v)?;
    let report = snapshot(&tx, &item)?;
    if report["digest"] != v["digest"] {
        return Err(conflict(
            "The patient search, referral source or inquiry changed. Review possible duplicates again.",
        ));
    }
    let note = compact(&v, "note", true, 500)?;
    let p = select_patient(&tx, &item["details"], &report, &v)?;
    let pid = integer(&p, "id")?;
    let source = if v["assign_source"]
        .as_bool()
        .ok_or_else(|| bad("Choose how to handle the referral source."))?
    {
        if report["can_assign"] != true {
            return Err(conflict("Review the current source before assigning it."));
        }
        let version = integer(&item["details"]["source"], "version_id")?;
        if let Some(prior) = sources::assignments(&tx)?.get(&pid)
            && prior["status"] == "active"
        {
            return Err(conflict(
                "The patient already has a source. Leave it in place or correct it in Referral sources.",
            ));
        }
        let previous = report["candidates"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["id"] == pid))
            .map(|x| &x["latest_link"]);
        let input = json!({"source_version_id":version,"patient_name":p["name"],"last_id":previous,
           "referred_on":item["received_on"],"note":format!("Reviewed at registration from inquiry #{}",item["id"]),
           "request_id":format!("registration-{}",fingerprint)});
        sources::link(&tx, pid, &input, &fingerprint)?
    } else {
        Value::Null
    };
    holds::register(&tx, &item, &report, &v, note)?;
    let visit = if v["appointment"].is_null() {
        Value::Null
    } else {
        appointment(&tx, pid, &v["appointment"])?
    };
    let saved = create(
        &tx,
        MATCH,
        json!({"patient_id":pid,"inquiry_id":item["id"],"created_chart":v["patient_id"].is_null(),
        "registered_on":Local::now().date_naive(),"appointment_id":visit["id"],"link_id":source["id"],
        "candidate_count":report["candidates"].as_array().unwrap().len(),"review":report["digest"],
        "request_id":v["request_id"],"fingerprint":fingerprint,"note":note}),
    )?;
    let event = json!({"status":"registered","action":"register","registration_id":saved["id"],"note":note,"previous_date":item["next_on"]});
    item["next_on"] = Value::Null;
    item["registration_id"] = saved["id"].clone();
    transition(&tx, INQUIRY, &mut item, event)?;
    tx.commit()?;
    Ok(Json(saved))
}
