//! Practice-owned code descriptions and mappings, with immutable revisions.
use super::*;
use serde::Deserialize;
pub(super) mod tools;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publish {
    code: String,
    expected_version_id: Option<i64>,
    description: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    medical_code: String,
    #[serde(default)]
    time_pattern: String,
    #[serde(default)]
    is_hygiene: bool,
    active: bool,
    reason: String,
}
pub(super) fn canonical(raw: &str, optional: bool) -> ApiResult<String> {
    let code = raw.trim().to_ascii_uppercase();
    if (!optional && code.is_empty())
        || code.len() > 24
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return Err(bad(
            "Codes require at most 24 ASCII letters, digits, dots or hyphens",
        ));
    }
    Ok(code)
}
fn latest<'a>(versions: &'a [Value], code: &str) -> Option<&'a Value> {
    versions
        .iter()
        .filter(|v| v["code"] == code)
        .max_by_key(|v| v["id"].as_i64().unwrap_or(0))
}
pub(super) async fn publish(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Publish>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let code = canonical(&q.code, false)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let versions = list(&tx, "procedure_catalog_versions")?;
    let prior = latest(&versions, &code);
    let entry = candidate(&q, prior)?.ok_or_else(|| conflict("No catalog change"))?;
    let value = store_entry(&tx, entry)?;
    tx.commit()?;
    Ok(Json(value))
}

fn candidate(q: &Publish, prior: Option<&Value>) -> ApiResult<Option<Value>> {
    let code = canonical(&q.code, false)?;
    let medical_code = canonical(&q.medical_code, true)?;
    procedure_timing::validate_pattern(&json!(q.time_pattern))?;
    if q.description.trim().is_empty()
        || q.description.len() > 500
        || q.category.len() > 100
        || q.reason.trim().is_empty()
        || q.reason.len() > 2000
    {
        return Err(bad(
            "Description (1–500), category (0–100), and reason (1–2000) required",
        ));
    }
    if prior.and_then(|v| v["id"].as_i64()) != q.expected_version_id {
        return Err(conflict("Catalog entry changed; reopen editor"));
    }
    if prior.is_some_and(|v| {
        v["description"] == q.description.trim()
            && v["category"] == q.category.trim()
            && v["medical_code"] == medical_code
            && v["time_pattern"].as_str().unwrap_or("") == q.time_pattern
            && v["is_hygiene"].as_bool().unwrap_or(false) == q.is_hygiene
            && v["active"] == q.active
    }) {
        return Ok(None);
    }
    Ok(Some(
        json!({"code":code,"description":q.description.trim(),"category":q.category.trim(),"medical_code":medical_code,"time_pattern":q.time_pattern,"is_hygiene":q.is_hygiene,"active":q.active,"revision":prior.and_then(|v|v["revision"].as_i64()).unwrap_or(0)+1,"previous_id":q.expected_version_id,"reason":q.reason.trim(),"actor":auth::actor_snapshot()}),
    ))
}

fn store_entry(tx: &Connection, item: Value) -> ApiResult<Value> {
    let value = insert(tx, "procedure_catalog_versions", item)?;
    audit(
        tx,
        "procedure_catalog_published",
        "procedure_catalog_versions",
        integer(&value, "id")?,
    )?;
    Ok(value)
}
pub(super) fn prepare(c: &Connection, v: &mut Value) -> ApiResult<()> {
    let Some(selected) = v.get("catalog_version_id").cloned() else {
        return Ok(());
    };
    let id = selected
        .as_i64()
        .ok_or_else(|| bad("Catalog version must be an integer"))?;
    let version = record(c, "procedure_catalog_versions", id)?;
    let versions = list(c, "procedure_catalog_versions")?;
    if latest(&versions, text(&version, "code")?).and_then(|v| v["id"].as_i64()) != Some(id)
        || version["active"] != true
    {
        return Err(conflict(
            "Selected catalog version changed or is inactive; select again",
        ));
    }
    for key in ["code", "medical_code"] {
        if let Some(supplied) = v.get(key)
            && canonical(
                supplied
                    .as_str()
                    .ok_or_else(|| bad("Catalog codes must be text"))?,
                key == "medical_code",
            )? != version[key]
        {
            return Err(conflict(
                "Procedure code or medical mapping differs from selected catalog entry",
            ));
        }
        v[key] = version[key].clone();
    }
    if v.get("description").is_none() {
        v["description"] = version["description"].clone();
    }
    let pattern = version["time_pattern"].as_str().unwrap_or("");
    if v.get("time_pattern")
        .is_some_and(|supplied| supplied != pattern)
    {
        return Err(conflict(
            "Procedure timing differs from selected catalog entry",
        ));
    }
    v["time_pattern"] = json!(pattern);
    let is_hygiene = match version.get("is_hygiene") {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| bad("Catalog hygiene classification must be boolean"))?,
        None => false,
    };
    if v.get("is_hygiene")
        .is_some_and(|supplied| !supplied.is_boolean())
    {
        return Err(bad("Procedure hygiene classification must be boolean"));
    }
    if v.get("is_hygiene")
        .is_some_and(|supplied| supplied != is_hygiene)
    {
        return Err(conflict(
            "Procedure hygiene classification differs from selected catalog entry",
        ));
    }
    v["is_hygiene"] = json!(is_hygiene);
    v["time_pattern_source"] = json!({"version_id":id,"revision":version["revision"]});
    v.as_object_mut().unwrap().remove("catalog_version_id");
    v["catalog_source"] = json!({"version_id":id,"revision":version["revision"],"code":version["code"],"description":version["description"],"medical_code":version["medical_code"],"category":version["category"],"time_pattern":pattern,"is_hygiene":is_hygiene});
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> Db {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        Arc::new(Mutex::new(c))
    }
    fn request(previous: Option<i64>, medical: &str, active: bool) -> Publish {
        Publish {
            code: " fix ".into(),
            expected_version_id: previous,
            description: "Catalog description".into(),
            category: "General".into(),
            medical_code: medical.into(),
            time_pattern: String::new(),
            is_hygiene: false,
            active,
            reason: "Catalog fixture".into(),
        }
    }
    #[tokio::test]
    async fn hygiene_classification_revisions_snapshot_into_new_treatment_and_reject_mismatch() {
        let db = fixture();
        let mut initial = request(None, "", true);
        initial.time_pattern = "/X/".into();
        let first = ok(publish(State(db.clone()), HeaderMap::new(), Json(initial)).await).0;
        assert_eq!(first["is_hygiene"], false);
        let patient = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "patients",
                json!({"name":"Hygiene catalog fixture"}),
            ))
        };
        let draft = |version: &Value| json!({"patient_id":patient["id"],"catalog_version_id":version["id"],"fee_cents":0});
        let (_, Json(original)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(draft(&first)),
        )
        .await);
        assert_eq!(original["is_hygiene"], false);
        let mut changed = request(first["id"].as_i64(), "", true);
        changed.time_pattern = "/X/".into();
        changed.is_hygiene = true;
        let second = ok(publish(State(db.clone()), HeaderMap::new(), Json(changed)).await).0;
        assert_eq!(
            second["revision"], 2,
            "A classification-only change is a new version"
        );
        let (_, Json(current)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(draft(&second)),
        )
        .await);
        assert_eq!(current["is_hygiene"], true);
        assert_eq!(current["catalog_source"]["is_hygiene"], true);
        assert_eq!(current["time_pattern_source"]["version_id"], second["id"]);
        let mut mismatch = draft(&second);
        mismatch["is_hygiene"] = json!(false);
        assert_eq!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(mismatch)
            )
            .await
            .expect_err("Selected classification must match")
            .0,
            StatusCode::CONFLICT
        );
        for invalid in [Value::Null, json!("true"), json!(1)] {
            let mut malformed = draft(&second);
            malformed["is_hygiene"] = invalid;
            assert!(
                create(
                    State(db.clone()),
                    Path("procedures".into()),
                    HeaderMap::new(),
                    Json(malformed)
                )
                .await
                .is_err()
            );
        }
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "procedures", original["id"].as_i64().unwrap())),
            original
        );
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn missing_catalog_hygiene_defaults_false_but_explicit_nonbooleans_reject() {
        let value = json!({"code":"FIX","expected_version_id":null,"description":"Fictional","active":true,"reason":"Reviewed"});
        assert!(
            !serde_json::from_value::<Publish>(value.clone())
                .unwrap()
                .is_hygiene
        );
        for invalid in [Value::Null, json!("false"), json!(0)] {
            let mut malformed = value.clone();
            malformed["is_hygiene"] = invalid;
            assert!(serde_json::from_value::<Publish>(malformed).is_err());
        }
    }
    #[tokio::test]
    async fn revisions_preserve_procedure_snapshots_and_reject_stale_inactive_selection() {
        let db = fixture();
        let first = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(None, "med1", true)),
        )
        .await)
        .0;
        let patient = {
            let c = ok(lock(&db));
            ok(insert(&c, "patients", json!({"name":"Catalog fixture"})))
        };
        let payload = |version: &Value| json!({"patient_id":patient["id"],"catalog_version_id":version["id"],"fee_cents":10000});
        let (_, Json(procedure)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(payload(&first)),
        )
        .await);
        assert_eq!(procedure["medical_code"], "MED1");
        assert_eq!(procedure["description"], "Catalog description");
        assert_eq!(procedure["catalog_source"]["version_id"], first["id"]);
        let second = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(first["id"].as_i64(), "MED2", true)),
        )
        .await)
        .0;
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(payload(&first))
            )
            .await
            .is_err()
        );
        let mut mismatch = payload(&second);
        mismatch["medical_code"] = json!("OVERRIDE");
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(mismatch)
            )
            .await
            .is_err()
        );
        let inactive = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(second["id"].as_i64(), "MED2", false)),
        )
        .await)
        .0;
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(payload(&inactive))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(
                ok(record(
                    &c,
                    "procedures",
                    integer(&procedure, "id").unwrap_or(0)
                )),
                procedure
            );
            assert!(ok(list(&c, "ledger")).is_empty());
        }
        let (_,Json(next))=ok(create(State(db.clone()),Path("procedures".into()),HeaderMap::new(),Json(json!({"patient_id":patient["id"],"code":"MANUAL","description":"Free entry","fee_cents":100}))).await);
        assert!(next.get("catalog_source").is_none());
        let Json(changed) = ok(update(
            State(db.clone()),
            Path(("procedures".into(), integer(&procedure, "id").unwrap_or(0))),
            HeaderMap::new(),
            Json(json!({"medical_code":"MANUAL"})),
        )
        .await);
        assert!(changed["catalog_source"].is_null());
    }
    #[tokio::test]
    async fn canonical_codes_are_unique_and_invalid_entries_do_not_publish() {
        let db = fixture();
        for code in ["", "INVALID CODE", "🦷", "1234567890123456789012345"] {
            let mut q = request(None, "", true);
            q.code = code.into();
            assert!(
                publish(State(db.clone()), HeaderMap::new(), Json(q))
                    .await
                    .is_err()
            );
        }
        let mut q = request(None, "INVALID CODE", true);
        assert!(
            publish(State(db.clone()), HeaderMap::new(), Json(q))
                .await
                .is_err()
        );
        q = request(None, "", true);
        q.description = " ".into();
        assert!(
            publish(State(db.clone()), HeaderMap::new(), Json(q))
                .await
                .is_err()
        );
        let first = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(None, "", true)),
        )
        .await)
        .0;
        assert_eq!(first["code"], "FIX");
        let mut duplicate = request(None, "", true);
        duplicate.code = "FIX".into();
        assert!(
            publish(State(db.clone()), HeaderMap::new(), Json(duplicate))
                .await
                .is_err()
        );
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(first["id"].as_i64(), "", true))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "procedure_catalog_versions")).len(), 1);
    }

    #[tokio::test]
    async fn timing_revisions_snapshot_new_treatment_without_retiming_existing_visits() {
        let db = fixture();
        let mut q = request(None, "", true);
        q.time_pattern = "/X/".into();
        let first = ok(publish(State(db.clone()), HeaderMap::new(), Json(q)).await).0;
        let patient = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "patients",
                json!({"name":"Catalog timing fixture"}),
            ))
        };
        let payload = |v: &Value| json!({"patient_id":patient["id"],"catalog_version_id":v["id"],"fee_cents":0});
        let (_, Json(p)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(payload(&first)),
        )
        .await);
        assert_eq!(p["time_pattern"], "/X/");
        assert_eq!(p["time_pattern_source"]["version_id"], first["id"]);
        let timing_request = || {
            serde_json::from_value(json!({"patient_id":patient["id"],"procedure_ids":[p["id"]]}))
                .unwrap()
        };
        let reviewed = ok(procedure_timing::preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(timing_request()),
        )
        .await)
        .0;
        let mut q = request(first["id"].as_i64(), "", true);
        q.time_pattern = "/XX/".into();
        let second = ok(publish(State(db.clone()), HeaderMap::new(), Json(q)).await).0;
        let (_, Json(new)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(payload(&second)),
        )
        .await);
        assert_eq!(new["time_pattern"], "/XX/");
        assert_eq!(
            ok(procedure_timing::preview(
                State(db.clone()),
                HeaderMap::new(),
                Json(timing_request())
            )
            .await)
            .0,
            reviewed
        );
        let (_,Json(visit))=ok(create(State(db.clone()),Path("appointments".into()),HeaderMap::new(),Json(json!({"patient_id":patient["id"],"procedure_ids":[p["id"]],"start":"2099-03-01T09:00","end":"2099-03-01T09:15","pattern":reviewed["pattern"],"timing_token":reviewed["expected_token"]}))).await);
        assert_eq!(visit["pattern"], "/X/");
        assert!(visit.get("timing_token").is_none());
        let mut mismatch = payload(&second);
        mismatch["time_pattern"] = json!("X");
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(mismatch)
            )
            .await
            .is_err()
        );
        for pattern in [" x ", "X ", "ABC", "🦷"] {
            let mut q = request(second["id"].as_i64(), "", true);
            q.time_pattern = pattern.into();
            assert!(
                publish(State(db.clone()), HeaderMap::new(), Json(q))
                    .await
                    .is_err()
            );
        }
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "procedures", integer(&p, "id").unwrap_or(0))),
            p
        );
        assert_eq!(ok(list(&c, "procedure_catalog_versions")).len(), 2);
        assert!(ok(list(&c, "ledger")).is_empty());
    }

    #[tokio::test]
    async fn catalog_writes_are_immutable_atomic_and_compare_current_version() {
        let db = fixture();
        assert!(
            create(
                State(db.clone()),
                Path("procedure_catalog_versions".into()),
                HeaderMap::new(),
                Json(json!({}))
            )
            .await
            .is_err()
        );
        assert!(
            update(
                State(db.clone()),
                Path(("procedures".into(), 1)),
                HeaderMap::new(),
                Json(json!({"catalog_source":{}}))
            )
            .await
            .is_err()
        );
        let first = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(None, "", true)),
        )
        .await)
        .0;
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(None, "CHANGED", true))
            )
            .await
            .is_err()
        );
        assert!(
            update(
                State(db.clone()),
                Path((
                    "procedure_catalog_versions".into(),
                    integer(&first, "id").unwrap_or(0)
                )),
                HeaderMap::new(),
                Json(json!({"active":false}))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_catalog BEFORE INSERT ON audit WHEN NEW.action='procedure_catalog_published' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(first["id"].as_i64(), "CHANGED", true))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "procedure_catalog_versions")), vec![first]);
    }
}
