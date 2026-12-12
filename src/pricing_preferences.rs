//! Versioned practice defaults for the explicit new-treatment pricing workflow.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publish {
    expected_version_id: Option<i64>,
    fee_mode: String,
    use_medical_fees: bool,
    provider_source: String,
    default_provider_id: Option<i64>,
    default_clinic_id: Option<i64>,
    reason: String,
}
fn latest(c: &Connection) -> ApiResult<Option<Value>> {
    Ok(list(c, "pricing_preference_versions")?
        .into_iter()
        .max_by_key(|v| v["id"].as_i64().unwrap_or(0)))
}
pub(super) fn current(c: &Connection) -> ApiResult<Value> {
    Ok(latest(c)?.unwrap_or(json!({"id":null,"revision":0,"fee_mode":"manual","use_medical_fees":false,"provider_source":"first_provider","default_provider_id":null,"default_clinic_id":null})))
}
pub(super) async fn publish(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Publish>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if !["manual", "schedule"].contains(&q.fee_mode.as_str())
        || !["first_provider", "patient_primary", "practice_default"]
            .contains(&q.provider_source.as_str())
    {
        return Err(bad("Invalid pricing defaults"));
    }
    if q.reason.trim().is_empty() || q.reason.len() > 2000 {
        return Err(bad("Reason required, up to 2000 bytes"));
    }
    if q.provider_source == "practice_default" && q.default_provider_id.is_none() {
        return Err(bad("Select a practice pricing provider"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(id) = q.default_provider_id {
        record(&tx, "providers", id)?;
    }
    if let Some(id) = q.default_clinic_id {
        record(&tx, "clinics", id)?;
    }
    let prior = current(&tx)?;
    if prior["id"].as_i64() != q.expected_version_id {
        return Err(conflict("Pricing defaults changed; reopen the editor"));
    }
    let mut next = json!({"fee_mode":q.fee_mode,"use_medical_fees":q.use_medical_fees,"provider_source":q.provider_source,"default_provider_id":q.default_provider_id,"default_clinic_id":q.default_clinic_id});
    if !prior["id"].is_null()
        && next
            .as_object()
            .unwrap()
            .iter()
            .all(|(key, value)| &prior[key] == value)
    {
        return Err(conflict("No pricing preference change"));
    }
    next["previous_id"] = prior["id"].clone();
    next["revision"] = json!(prior["revision"].as_i64().unwrap_or(0) + 1);
    next["reason"] = json!(q.reason.trim());
    next["actor"] =
        json!(auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role})));
    let event = insert(&tx, "pricing_preference_versions", next)?;
    audit(
        &tx,
        "pricing_preferences_published",
        "pricing_preference_versions",
        integer(&event, "id")?,
    )?;
    tx.commit()?;
    Ok(Json(event))
}
pub(super) fn context(c: &Connection, patient: Option<&Value>) -> ApiResult<Value> {
    let preferences = current(c)?;
    let providers = list(c, "providers")?;
    let primary = patient
        .and_then(|p| p["primary_provider"].as_str())
        .unwrap_or("")
        .trim();
    let matches: Vec<_> = providers
        .iter()
        .filter(|p| {
            p["name"]
                .as_str()
                .is_some_and(|s| !primary.is_empty() && s.trim() == primary)
        })
        .collect();
    let practice = preferences["default_provider_id"]
        .as_i64()
        .and_then(|id| providers.iter().find(|p| p["id"] == id));
    let (selected, source) = match preferences["provider_source"].as_str() {
        Some("patient_primary") if matches.len() == 1 => (Some(matches[0]), "patient_primary"),
        Some("patient_primary" | "practice_default") if practice.is_some() => {
            (practice, "practice_default")
        }
        _ => (providers.first(), "first_provider"),
    };
    Ok(
        json!({"version_id":preferences["id"],"fee_mode":preferences["fee_mode"],"use_medical_fees":preferences["use_medical_fees"],"clinic_id":preferences["default_clinic_id"],"provider_id":selected.map(|p|&p["id"]),"provider_source":source}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Db, Value, Value, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let a = ok(insert(
            &c,
            "providers",
            json!({"name":"First","abbreviation":"F"}),
        ));
        let b = ok(insert(
            &c,
            "providers",
            json!({"name":"Primary","abbreviation":"P"}),
        ));
        let clinic = ok(insert(&c, "clinics", json!({"name":"Clinic"})));
        (Arc::new(Mutex::new(c)), a, b, clinic)
    }
    fn request(provider: i64, clinic: i64) -> Publish {
        Publish {
            expected_version_id: None,
            fee_mode: "schedule".into(),
            use_medical_fees: true,
            provider_source: "patient_primary".into(),
            default_provider_id: Some(provider),
            default_clinic_id: Some(clinic),
            reason: "Practice defaults".into(),
        }
    }
    #[tokio::test]
    async fn defaults_resolve_patient_primary_then_practice_then_first_without_writes() {
        let (db, a, b, clinic) = fixture();
        {
            let c = ok(lock(&db));
            let d = ok(context(&c, None));
            assert_eq!(d["fee_mode"], "manual");
            assert_eq!(d["provider_id"], a["id"]);
        }
        let event = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(
                a["id"].as_i64().unwrap(),
                clinic["id"].as_i64().unwrap(),
            )),
        )
        .await)
        .0;
        {
            let c = ok(lock(&db));
            let p = json!({"primary_provider":"Primary"});
            let d = ok(context(&c, Some(&p)));
            assert_eq!(d["provider_id"], b["id"]);
            assert_eq!(d["provider_source"], "patient_primary");
            assert_eq!(d["clinic_id"], clinic["id"]);
            assert_eq!(d["fee_mode"], "schedule");
            assert_eq!(d["use_medical_fees"], true);
            assert_eq!(d.as_object().unwrap().len(), 6);
            let unknown = json!({"primary_provider":"Unknown"});
            assert_eq!(ok(context(&c, Some(&unknown)))["provider_id"], a["id"]);
            assert!(ok(list(&c, "procedures")).is_empty());
        }
        let mut q = request(a["id"].as_i64().unwrap(), clinic["id"].as_i64().unwrap());
        q.expected_version_id = event["id"].as_i64();
        q.default_provider_id = None;
        let _ = ok(publish(State(db.clone()), HeaderMap::new(), Json(q)).await);
        let c = ok(lock(&db));
        assert_eq!(ok(context(&c, None))["provider_source"], "first_provider");
    }
    #[tokio::test]
    async fn revisions_are_guarded_and_audit_failure_rolls_back() {
        let (db, a, _, clinic) = fixture();
        let provider = a["id"].as_i64().unwrap();
        let clinic = clinic["id"].as_i64().unwrap();
        assert!(
            create(
                State(db.clone()),
                Path("pricing_preference_versions".into()),
                HeaderMap::new(),
                Json(json!({}))
            )
            .await
            .is_err()
        );
        let mut invalid = request(provider, clinic);
        invalid.default_provider_id = Some(999999);
        assert!(
            publish(State(db.clone()), HeaderMap::new(), Json(invalid))
                .await
                .is_err()
        );
        let event = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(provider, clinic)),
        )
        .await)
        .0;
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(provider, clinic))
            )
            .await
            .is_err()
        );
        assert!(
            update(
                State(db.clone()),
                Path((
                    "pricing_preference_versions".into(),
                    event["id"].as_i64().unwrap()
                )),
                HeaderMap::new(),
                Json(json!({"fee_mode":"manual"}))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_preferences BEFORE INSERT ON audit WHEN NEW.action='pricing_preferences_published' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        let mut next = request(provider, clinic);
        next.expected_version_id = event["id"].as_i64();
        next.fee_mode = "manual".into();
        assert!(
            publish(State(db.clone()), HeaderMap::new(), Json(next))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "pricing_preference_versions")), vec![event]);
    }
}
