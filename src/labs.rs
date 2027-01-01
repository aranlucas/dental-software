//! Local laboratory case tracking; transitions do not transmit messages.
use super::*;
use std::collections::HashSet;

pub(super) fn defaults(k: &str, v: &mut Value) {
    let fields = match k {
        "laboratories" => json!({"phone":"","email":"","active":true}),
        "lab_cases" => {
            json!({"procedure_ids":[],"appointment_id":null,"instructions":"","document_ids":[]})
        }
        _ => json!({}),
    };
    if let Some(object) = v.as_object_mut() {
        for (k, value) in fields.as_object().unwrap() {
            object.entry(k.clone()).or_insert(value.clone());
        }
    }
}
fn links(c: &Connection, v: &Value, key: &str, collection: &str) -> ApiResult<()> {
    let ids = v[key]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("Linked record IDs must be an array of at most 100"))?;
    let mut seen = HashSet::new();
    for id in ids {
        let id = id
            .as_i64()
            .ok_or_else(|| bad("Linked IDs must be integers"))?;
        if !seen.insert(id) {
            return Err(bad("Duplicate linked record"));
        }
        let linked = record(c, collection, id)?;
        if linked["patient_id"] != v["patient_id"] {
            return Err(bad("Linked records must belong to the case patient"));
        }
    }
    Ok(())
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value, id: i64) -> ApiResult<()> {
    match k {
        "laboratories" => {
            let name = text(v, "name")?;
            optional_text(v, "phone")?;
            optional_text(v, "email")?;
            if v["active"].as_bool().is_none() {
                return Err(bad("Active must be boolean"));
            }
            if list(c, k)?.iter().any(|lab| {
                lab["id"] != id
                    && lab["name"]
                        .as_str()
                        .is_some_and(|other| other.trim().eq_ignore_ascii_case(name))
            }) {
                return Err(conflict("Laboratory name already exists"));
            }
        }
        "lab_cases" => {
            reference(c, v, "patient_id", "patients")?;
            reference(c, v, "laboratory_id", "laboratories")?;
            let lab = record(c, "laboratories", integer(v, "laboratory_id")?)?;
            if id == 0 && lab["active"] != true {
                return Err(bad("Select an active laboratory"));
            }
            text(v, "description")?;
            optional_text(v, "instructions")?;
            date(v, "due_date")?;
            links(c, v, "procedure_ids", "procedures")?;
            links(c, v, "document_ids", "documents")?;
            if !v["appointment_id"].is_null() {
                let appointment = record(c, "appointments", integer(v, "appointment_id")?)?;
                if appointment["patient_id"] != v["patient_id"] {
                    return Err(bad("Appointment belongs to another patient"));
                }
            }
            choice(
                v,
                "status",
                &["draft", "sent", "received", "delivered", "cancelled"],
            )?;
            if integer(v, "revision")? < 1 {
                return Err(bad("Revision must be positive"));
            }
        }
        _ => return Err(bad("Unknown laboratory collection")),
    }
    Ok(())
}
pub(super) fn event(status: &str, note: &str) -> Value {
    let actor = auth::current_actor();
    json!({"status":status,"note":note,"at":Utc::now().to_rfc3339(),"actor_id":actor.as_ref().map(|a|a.id),"actor_name":actor.as_ref().map(|a|a.name.clone())})
}
pub(super) async fn create_case(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    workflow::object(
        &v,
        &[
            "patient_id",
            "laboratory_id",
            "description",
            "due_date",
            "instructions",
            "appointment_id",
            "procedure_ids",
            "document_ids",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let lab = record(&tx, "laboratories", integer(&v, "laboratory_id")?)?;
    v["lab_snapshot"] = lab;
    v["status"] = json!("draft");
    v["revision"] = json!(1);
    v["history"] = json!([event("draft", "Created")]);
    let item = insert(&tx, "lab_cases", v)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
fn current(c: &Connection, id: i64, patch: &Value) -> ApiResult<Value> {
    let case = record(c, "lab_cases", id)?;
    if integer(patch, "revision")? != integer(&case, "revision")? {
        return Err(conflict("Lab case changed; reload before saving"));
    }
    if matches!(case["status"].as_str(), Some("delivered" | "cancelled")) {
        return Err(conflict("Closed lab cases are immutable"));
    }
    Ok(case)
}
pub(super) async fn update_case(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut patch);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut case = current(&tx, id, &patch)?;
    if case["slip_id"].is_i64() {
        return Err(conflict(
            "Revise the detailed work order to update this case",
        ));
    }
    if !matches!(case["status"].as_str(), Some("draft" | "sent")) {
        return Err(conflict("Only draft or sent lab cases can be edited"));
    }
    for key in ["due_date", "appointment_id", "document_ids", "instructions"] {
        if let Some(value) = patch.get(key) {
            case[key] = value.clone();
        }
    }
    validate(&tx, "lab_cases", &case, id)?;
    case["revision"] = json!(integer(&case, "revision")? + 1);
    let status = text(&case, "status")?.to_string();
    case["history"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid case history"))?
        .push(event(&status, "Metadata updated"));
    save(&tx, "lab_cases", id, &case)?;
    audit(&tx, "update", "lab_cases", id)?;
    tx.commit()?;
    Ok(Json(case))
}
pub(super) async fn case_status(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut patch);
    let status = text(&patch, "status")?;
    let note = patch["note"]
        .as_str()
        .filter(|n| n.len() <= 20000)
        .ok_or_else(|| bad("Transition note must be text, at most 20,000 bytes"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut case = current(&tx, id, &patch)?;
    if case["slip_id"].is_i64() {
        return Err(conflict(
            "Record hand-offs and quality review in the detailed case",
        ));
    }
    if !matches!(
        (text(&case, "status")?, status),
        ("draft", "sent" | "cancelled")
            | ("sent", "received" | "cancelled")
            | ("received", "delivered" | "cancelled")
    ) {
        return Err(conflict("Invalid laboratory case transition"));
    }
    case["status"] = json!(status);
    case["revision"] = json!(integer(&case, "revision")? + 1);
    case["history"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid case history"))?
        .push(event(status, note));
    save(&tx, "lab_cases", id, &case)?;
    audit(&tx, &format!("lab_{status}"), "lab_cases", id)?;
    tx.commit()?;
    Ok(Json(case))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Db, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Test"})));
        let lab = ok(insert(&c, "laboratories", json!({"name":"Demo lab"})));
        (
            Arc::new(Mutex::new(c)),
            json!({"patient_id":p["id"],"laboratory_id":lab["id"],"description":"Crown","due_date":"2030-01-01"}),
        )
    }
    #[tokio::test]
    async fn lifecycle_revision_snapshot_and_no_ledger() {
        let (db, v) = fixture();
        let (_, Json(created)) =
            ok(create_case(State(db.clone()), HeaderMap::new(), Json(v)).await);
        let id = created["id"].as_i64().unwrap();
        assert!(
            case_status(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"status":"delivered","note":""}))
            )
            .await
            .is_err()
        );
        let _ = ok(update_case(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"instructions":"Shade A"})),
        )
        .await);
        assert!(
            update_case(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"instructions":"Stale"}))
            )
            .await
            .is_err()
        );
        for (revision, status) in [(2, "sent"), (3, "received"), (4, "delivered")] {
            let _ = ok(case_status(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":revision,"status":status,"note":"Tracked locally"})),
            )
            .await);
        }
        assert!(
            update_case(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":5,"instructions":"Cannot change"}))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        let mut lab = ok(record(
            &c,
            "laboratories",
            created["laboratory_id"].as_i64().unwrap(),
        ));
        lab["name"] = json!("Renamed lab");
        ok(save(&c, "laboratories", lab["id"].as_i64().unwrap(), &lab));
        let final_case = ok(record(&c, "lab_cases", id));
        assert_eq!(final_case["lab_snapshot"]["name"], "Demo lab");
        assert_eq!(final_case["history"].as_array().unwrap().len(), 5);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn linked_procedures_and_appointments_must_match_patient() {
        let (db, v) = fixture();
        let (p, proc, appt, doc) = {
            let c = ok(lock(&db));
            let p = ok(insert(&c, "patients", json!({"name":"Other"})));
            let proc = ok(insert(
                &c,
                "procedures",
                json!({"patient_id":p["id"],"code":"DEMO","description":"Demo","fee_cents":0}),
            ));
            let appt = ok(insert(
                &c,
                "appointments",
                json!({"patient_id":p["id"],"start":"2030-01-01T09:00","end":"2030-01-01T10:00"}),
            ));
            let doc = ok(insert(
                &c,
                "documents",
                json!({"patient_id":p["id"],"name":"Example.pdf","media_type":"application/pdf"}),
            ));
            (p, proc, appt, doc)
        };
        for (key, value) in [
            ("procedure_ids", json!([proc["id"]])),
            ("appointment_id", appt["id"].clone()),
            ("document_ids", json!([doc["id"]])),
        ] {
            let mut bad = v.clone();
            bad[key] = value;
            assert!(
                create_case(State(db.clone()), HeaderMap::new(), Json(bad))
                    .await
                    .is_err()
            );
        }
        let mut good = v;
        good["patient_id"] = p["id"].clone();
        good["procedure_ids"] = json!([proc["id"]]);
        assert!(
            create_case(State(db), HeaderMap::new(), Json(good))
                .await
                .is_ok()
        );
    }
}
