//! Recall queues and atomic appointment scheduling, independent of reminder delivery.
use super::*;
use chrono::Months;
use std::collections::HashSet;

pub(super) fn defaults(v: &mut Value) {
    if let Some(fields) = v.as_object_mut() {
        for (k,x) in json!({"status":"due","revision":1,"interval_months":0,"procedure_ids":[],"appointment_id":null}).as_object().unwrap() {
            fields.entry(k.clone()).or_insert(x.clone());
        }
    }
}
pub(super) fn prepare_create(v: &mut Value) {
    if v.is_object() {
        v["status"] = json!("due");
        v["revision"] = json!(1);
        v["appointment_id"] = Value::Null;
        for key in [
            "completed_date",
            "next_recall_id",
            "previous_recall_id",
            "recare",
        ] {
            v.as_object_mut().unwrap().remove(key);
        }
    }
}
pub(super) fn validate(c: &Connection, v: &Value, id: i64) -> ApiResult<()> {
    text(v, "kind")?;
    date(v, "due_date")?;
    choice(v, "status", &["due", "scheduled", "completed", "disabled"])?;
    if !(0..=120).contains(&integer(v, "interval_months")?) {
        return Err(bad("Recall interval must be 0–120 months"));
    }
    if integer(v, "revision")? < 1 {
        return Err(bad("Invalid recall revision"));
    }
    let ids = v["procedure_ids"]
        .as_array()
        .filter(|ids| ids.len() <= 100)
        .ok_or_else(|| bad("Recall procedure IDs must be an array of at most 100"))?;
    if v["status"] == "due" {
        sequences::guard_assignment(c, v, None)?;
    }
    let mut seen = HashSet::new();
    for item in ids {
        let proc_id = item
            .as_i64()
            .ok_or_else(|| bad("Procedure IDs must be integers"))?;
        if !seen.insert(proc_id) {
            return Err(bad("Duplicate recall procedure"));
        }
        let p = record(c, "procedures", proc_id)?;
        if p["patient_id"] != v["patient_id"] {
            return Err(bad("Recall procedure belongs to another patient"));
        }
        if v["status"] != "completed"
            && !matches!(p["status"].as_str(), Some("planned" | "accepted"))
        {
            return Err(bad("Recall requires planned or accepted procedures"));
        }
    }
    if matches!(v["status"].as_str(), Some("due" | "scheduled")) {
        for other in list(c, "recalls")? {
            let status = other["status"].as_str().unwrap_or("due");
            if other["id"] != id
                && other["patient_id"] == v["patient_id"]
                && matches!(status, "due" | "scheduled")
                && text(&other, "kind")?.eq_ignore_ascii_case(text(v, "kind")?)
            {
                return Err(conflict(
                    "Patient already has an active recall of this type",
                ));
            }
        }
    }
    Ok(())
}
fn editable(c: &Connection, id: i64, body: &Value) -> ApiResult<Value> {
    let mut recall = record(c, "recalls", id)?;
    defaults(&mut recall);
    if integer(body, "revision")? != integer(&recall, "revision")? {
        return Err(conflict("Recall changed; reload before saving"));
    }
    if !matches!(recall["status"].as_str(), Some("due" | "disabled")) {
        return Err(conflict(
            "Change the linked appointment for a scheduled recall; completed recalls are immutable",
        ));
    }
    Ok(recall)
}
pub(super) async fn update_recall(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut patch);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut recall = editable(&tx, id, &patch)?;
    let before = recall.clone();
    for key in [
        "kind",
        "due_date",
        "interval_months",
        "procedure_ids",
        "status",
    ] {
        if let Some(value) = patch.get(key) {
            recall[key] = value.clone();
        }
    }
    choice(&recall, "status", &["due", "disabled"])?;
    recall["revision"] = json!(integer(&recall, "revision")? + 1);
    validate(&tx, &recall, id)?;
    recare::edited(&tx, &before, &mut recall)?;
    save(&tx, "recalls", id, &recall)?;
    audit(&tx, "update", "recalls", id)?;
    tx.commit()?;
    Ok(Json(recall))
}
pub(super) async fn schedule(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut body);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let recall = editable(&tx, id, &body)?;
    if recall["status"] != "due" {
        return Err(conflict("Enable the recall before scheduling"));
    }
    validate(&tx, &recall, id)?;
    let mut appointment = json!({"patient_id":recall["patient_id"],"start":body["start"],"end":body["end"],"provider":body["provider"],"secondary_provider":body.get("secondary_provider").cloned().unwrap_or(json!("")),"is_hygiene":body.get("is_hygiene").cloned().unwrap_or(json!(false)),"is_mirrored":body.get("is_mirrored").cloned().unwrap_or(json!(false)),"pattern":body.get("pattern").cloned().unwrap_or(json!("")),"pattern_secondary":body.get("pattern_secondary").cloned().unwrap_or(json!("")),"time_locked":body.get("time_locked").cloned().unwrap_or(json!(true)),"operatory":body["operatory"],"reason":format!("Recall: {}",text(&recall,"kind")?),"procedure_ids":recall["procedure_ids"],"recall_id":id});
    if let Some(token) = body.get("timing_token") {
        appointment["timing_token"] = token.clone();
    }
    procedure_timing::validate_save(&tx, &mut appointment, None)?;
    let appointment = insert(&tx, "appointments", appointment)?;
    let recall = attach(&tx, recall, &appointment)?;
    tx.commit()?;
    Ok(Json(json!({"recall":recall,"appointment":appointment})))
}
pub(super) fn attach(c: &Connection, mut recall: Value, appointment: &Value) -> ApiResult<Value> {
    let id = integer(&recall, "id")?;
    if recall["status"] != "due"
        || appointment["recall_id"] != id
        || appointment["patient_id"] != recall["patient_id"]
        || appointment["procedure_ids"] != recall["procedure_ids"]
    {
        return Err(conflict(
            "Select the current recall and its associated treatment",
        ));
    }
    recall["status"] = json!("scheduled");
    recall["appointment_id"] = appointment["id"].clone();
    recall["revision"] = json!(integer(&recall, "revision")? + 1);
    save(c, "recalls", id, &recall)?;
    audit(c, "schedule", "recalls", id)?;
    Ok(recall)
}
pub(super) fn appointment_updated(c: &Connection, appointment: &Value) -> ApiResult<()> {
    for mut recall in list(c, "recalls")? {
        defaults(&mut recall);
        if recall["status"] != "scheduled" || recall["appointment_id"] != appointment["id"] {
            continue;
        }
        let id = integer(&recall, "id")?;
        match appointment["status"].as_str() {
            Some("cancelled" | "broken") => {
                recall["status"] = json!("due");
                recall["appointment_id"] = Value::Null;
                recall["revision"] = json!(integer(&recall, "revision")? + 1);
                save(c, "recalls", id, &recall)?;
                audit(c, "appointment_cancelled", "recalls", id)?;
            }
            Some("completed") => {
                let completed = Local::now().date_naive();
                if recall["recare"].is_object() {
                    recare::advance(c, &mut recall, completed, &Value::Null, None)?;
                    continue;
                }
                recall["status"] = json!("completed");
                recall["completed_date"] = json!(completed.to_string());
                recall["revision"] = json!(integer(&recall, "revision")? + 1);
                save(c, "recalls", id, &recall)?;
                let months = integer(&recall, "interval_months")? as u32;
                if months > 0 {
                    let due = completed
                        .checked_add_months(Months::new(months))
                        .ok_or_else(|| bad("Next recall date outside supported range"))?;
                    let next = insert(
                        c,
                        "recalls",
                        json!({"patient_id":recall["patient_id"],"kind":recall["kind"],"due_date":due.to_string(),"interval_months":months,"previous_recall_id":id}),
                    )?;
                    recall["next_recall_id"] = next["id"].clone();
                    save(c, "recalls", id, &recall)?;
                }
                audit(c, "complete", "recalls", id)?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(value: ApiResult<T>) -> T {
        value.unwrap_or_else(|error| panic!("{}: {}", error.0, error.1))
    }
    #[tokio::test]
    async fn automatic_recall_timing_requires_a_current_preview_and_does_not_store_its_token() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let patient = ok(insert(
            &c,
            "patients",
            json!({"name":"Timed recall patient"}),
        ));
        let procedure = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":patient["id"],"code":"TIME","description":"Fictional recall timing","fee_cents":0,"time_pattern":"/XX/"}),
        ));
        let recall = ok(insert(
            &c,
            "recalls",
            json!({"patient_id":patient["id"],"kind":"Timed checkup","due_date":"2099-01-01","procedure_ids":[procedure["id"]]}),
        ));
        let id = recall["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let mut request = json!({"revision":1,"start":"2099-01-01T09:00","end":"2099-01-01T09:20","provider":"Dr. Morgan","operatory":"Room 1","pattern":"/XX/","time_locked":false});
        assert_eq!(
            schedule(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request.clone())
            )
            .await
            .expect_err("Automatic recall timing needs its source quote")
            .0,
            StatusCode::CONFLICT
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "recalls", id)), recall);
            assert!(ok(list(&c, "appointments")).is_empty());
        }
        let Json(preview) = ok(procedure_timing::preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(
                serde_json::from_value(
                    json!({"patient_id":patient["id"],"procedure_ids":[procedure["id"]]}),
                )
                .unwrap(),
            ),
        )
        .await);
        request["timing_token"] = preview["expected_token"].clone();
        let Json(booked) =
            ok(schedule(State(db.clone()), Path(id), HeaderMap::new(), Json(request)).await);
        assert_eq!(booked["appointment"]["time_locked"], false);
        assert_eq!(booked["appointment"]["pattern"], "/XX/");
        assert!(booked["appointment"].get("timing_token").is_none());
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn recall_shared_provider_booking_rechecks_conflicts_and_keeps_fields() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let patient = ok(insert(&c, "patients", json!({"name":"Recall patient"})));
        let other = ok(insert(&c, "patients", json!({"name":"Competing patient"})));
        let recall = ok(insert(
            &c,
            "recalls",
            json!({"patient_id":patient["id"],"kind":"Hygiene","due_date":"2099-01-01"}),
        ));
        let competing = ok(insert(
            &c,
            "appointments",
            json!({"patient_id":other["id"],"provider":"Alex RDH","operatory":"Room 2","start":"2099-01-01T09:00","end":"2099-01-01T10:00"}),
        ));
        let id = recall["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let request = |revision, start: &str, end: &str| json!({"revision":revision,"start":start,"end":end,"provider":"Dr. Morgan","secondary_provider":"Alex RDH","is_hygiene":true,"is_mirrored":true,"pattern":"XXXXXXXXX","pattern_secondary":"XXXXXXXXX","operatory":"Room 1"});
        assert_eq!(
            schedule(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(1, "2099-01-01T09:00", "2099-01-01T09:45"))
            )
            .await
            .expect_err("second provider already has an appointment")
            .0,
            StatusCode::CONFLICT
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "recalls", id)), recall);
            assert_eq!(ok(list(&c, "appointments")), vec![competing]);
        }
        let Json(booked) = ok(schedule(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(1, "2099-01-01T10:00", "2099-01-01T10:45")),
        )
        .await);
        let aid = booked["appointment"]["id"].as_i64().unwrap();
        assert_eq!(booked["appointment"]["secondary_provider"], "Alex RDH");
        assert_eq!(booked["appointment"]["is_hygiene"], true);
        assert_eq!(booked["appointment"]["is_mirrored"], true);
        assert_eq!(booked["appointment"]["pattern"], "XXXXXXXXX");
        assert_eq!(booked["appointment"]["pattern_secondary"], "XXXXXXXXX");
        let _ = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), aid)),
            HeaderMap::new(),
            Json(json!({"status":"cancelled","expected_appointment":booked["appointment"]})),
        )
        .await);
        let Json(rebooked) = ok(schedule(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(3, "2099-01-01T11:00", "2099-01-01T11:45")),
        )
        .await);
        for key in [
            "secondary_provider",
            "is_hygiene",
            "is_mirrored",
            "pattern",
            "pattern_secondary",
        ] {
            assert_eq!(rebooked["appointment"][key], booked["appointment"][key]);
        }
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn recall_booking_defaults_absent_secondary_fields_and_rejects_wrong_types() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let patient = ok(insert(&c, "patients", json!({"name":"Legacy recall"})));
        let recall = ok(insert(
            &c,
            "recalls",
            json!({"patient_id":patient["id"],"kind":"Checkup","due_date":"2099-01-01"}),
        ));
        let id = recall["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let request = json!({"revision":1,"start":"2099-01-01T09:00","end":"2099-01-01T09:45","provider":"Dr. Morgan","operatory":"Room 1"});
        for (key, value) in [
            ("secondary_provider", json!(5)),
            ("is_hygiene", json!("true")),
            ("is_mirrored", json!(null)),
            ("pattern", json!(null)),
            ("pattern_secondary", json!(false)),
            ("pattern", json!("XXXXXXXX")),
            ("pattern", json!(" XXXXXXXX")),
            ("pattern_secondary", json!("XXXXXXXXX")),
            ("time_locked", json!(null)),
            ("time_locked", json!("false")),
            ("time_locked", json!(0)),
        ] {
            let mut invalid = request.clone();
            invalid[key] = value;
            assert_eq!(
                schedule(State(db.clone()), Path(id), HeaderMap::new(), Json(invalid))
                    .await
                    .expect_err("explicit invalid field must not become a default")
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        let Json(booked) =
            ok(schedule(State(db.clone()), Path(id), HeaderMap::new(), Json(request)).await);
        assert_eq!(booked["appointment"]["secondary_provider"], "");
        assert_eq!(booked["appointment"]["is_hygiene"], false);
        assert_eq!(booked["appointment"]["is_mirrored"], false);
        assert_eq!(booked["appointment"]["pattern"], "");
        assert_eq!(booked["appointment"]["pattern_secondary"], "");
        assert_eq!(booked["appointment"]["time_locked"], true);
    }
}
