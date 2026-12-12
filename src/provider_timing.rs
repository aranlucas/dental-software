//! Versioned provider/code timing templates, resolved at draft calculation time.
use super::*;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publish {
    provider_id: i64,
    code: String,
    expected_version_id: Option<i64>,
    #[serde(deserialize_with = "nullable_pattern")]
    time_pattern: Option<String>,
    reason: String,
}

fn nullable_pattern<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer)
}

fn canonical_code(code: &str) -> ApiResult<String> {
    let code = code.trim().to_ascii_uppercase();
    if code.is_empty()
        || code.len() > 24
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return Err(bad(
            "Codes require 1–24 ASCII letters, digits, dots or hyphens",
        ));
    }
    Ok(code)
}

fn latest<'a>(versions: &'a [Value], provider_id: i64, code: &str) -> Option<&'a Value> {
    versions
        .iter()
        .filter(|v| v["provider_id"] == provider_id && v["code"] == code)
        .max_by_key(|v| v["id"].as_i64().unwrap_or(0))
}

pub(super) fn validate(c: &Connection, v: &Value) -> ApiResult<()> {
    reference(c, v, "provider_id", "providers")?;
    let code = text(v, "code")?;
    if canonical_code(code)? != code {
        return Err(bad("Provider timing code must be canonical"));
    }
    if integer(v, "revision")? < 1 {
        return Err(bad("Invalid provider timing revision"));
    }
    let pattern = v
        .get("time_pattern")
        .ok_or_else(|| bad("Provider timing requires an explicit pattern or null"))?;
    if !pattern.is_null() {
        procedure_timing::validate_pattern(pattern)?;
    }
    let reason = text(v, "reason")?;
    if reason.len() > 2000 {
        return Err(bad("Reason must be at most 2000 bytes"));
    }
    Ok(())
}

pub(super) async fn publish(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Publish>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let code = canonical_code(&q.code)?;
    if let Some(pattern) = &q.time_pattern {
        procedure_timing::validate_pattern(&json!(pattern))?;
    }
    if q.reason.trim().is_empty() || q.reason.len() > 2000 {
        return Err(bad("A reason of at most 2000 bytes is required"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut provider = record(&tx, "providers", q.provider_id)?;
    defaults("providers", &mut provider);
    if q.time_pattern.is_some() && provider["active"] != true {
        return Err(conflict("Activate the provider before setting timing"));
    }
    let versions = list(&tx, "provider_timing_versions")?;
    let prior = latest(&versions, q.provider_id, &code);
    if prior.and_then(|v| v["id"].as_i64()) != q.expected_version_id {
        return Err(conflict("Provider timing changed; reopen the editor"));
    }
    let pattern = json!(q.time_pattern);
    if prior.is_some_and(|v| v["time_pattern"] == pattern) || (prior.is_none() && pattern.is_null())
    {
        return Err(conflict("No provider timing change"));
    }
    let revision = prior
        .and_then(|v| v["revision"].as_i64())
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| bad("Provider timing revision limit"))?;
    let value = insert(
        &tx,
        "provider_timing_versions",
        json!({"provider_id":q.provider_id,"code":code,"time_pattern":pattern,"revision":revision,"previous_id":q.expected_version_id,"reason":q.reason.trim(),"actor":auth::current_actor().map(|a|json!({"id":a.id,"name":a.name,"role":a.role}))}),
    )?;
    audit(
        &tx,
        "provider_timing_published",
        "provider_timing_versions",
        integer(&value, "id")?,
    )?;
    tx.commit()?;
    Ok(Json(value))
}

/// One provider/rule snapshot for a complete procedure quote.
pub(super) struct Resolver {
    providers: HashMap<String, Value>,
    latest_versions: HashMap<(i64, String), Value>,
}

impl Resolver {
    pub(super) fn new(c: &Connection) -> ApiResult<Self> {
        let mut providers = HashMap::new();
        for provider in list(c, "providers")? {
            if let Some(name) = provider["name"].as_str() {
                providers.entry(name.to_owned()).or_insert(provider);
            }
        }
        let mut latest_versions: HashMap<(i64, String), Value> = HashMap::new();
        for version in list(c, "provider_timing_versions")? {
            let (Some(provider_id), Some(code)) =
                (version["provider_id"].as_i64(), version["code"].as_str())
            else {
                continue;
            };
            let entry = latest_versions.entry((provider_id, code.to_owned()));
            match entry {
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(version);
                }
                std::collections::hash_map::Entry::Occupied(mut entry) => {
                    if version["id"].as_i64().unwrap_or(0)
                        >= entry.get()["id"].as_i64().unwrap_or(0)
                    {
                        entry.insert(version);
                    }
                }
            }
        }
        Ok(Self {
            providers,
            latest_versions,
        })
    }

    /// Select an exact configured provider's latest override without changing treatment.
    /// A null tombstone inherits the saved base; an empty override stays explicitly empty.
    pub(super) fn resolve(
        &self,
        provider_name: &str,
        code: &str,
        base_pattern: &str,
    ) -> ApiResult<Value> {
        procedure_timing::validate_pattern(&json!(base_pattern))?;
        let provider = self.providers.get(provider_name.trim());
        // Legacy manual codes remain usable even when they do not fit catalog syntax.
        let code = code.trim().to_ascii_uppercase();
        let selected = provider
            .and_then(|p| p["id"].as_i64())
            .and_then(|id| self.latest_versions.get(&(id, code)));
        let override_pattern = selected.and_then(|v| v["time_pattern"].as_str());
        let pattern = override_pattern.unwrap_or(base_pattern);
        procedure_timing::validate_pattern(&json!(pattern))?;
        Ok(
            json!({"provider_id":provider.map(|p|p["id"].clone()),"provider_name":provider.map(|p|p["name"].clone()),"override_version_id":selected.map(|v|v["id"].clone()),"override_revision":selected.map(|v|v["revision"].clone()),"source":if override_pattern.is_some(){"provider_override"}else{"procedure_base"},"time_pattern":pattern}),
        )
    }
}

#[cfg(test)]
fn resolve(
    c: &Connection,
    provider_name: &str,
    code: &str,
    base_pattern: &str,
) -> ApiResult<Value> {
    Resolver::new(c)?.resolve(provider_name, code, base_pattern)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(value: ApiResult<T>) -> T {
        value.unwrap_or_else(|e| panic!("{}: {}", e.0, e.1))
    }
    fn fixture() -> (Db, i64, i64) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let a = ok(insert(
            &c,
            "providers",
            json!({"name":"Dr A","abbreviation":"A"}),
        ));
        let b = ok(insert(
            &c,
            "providers",
            json!({"name":"Hyg B","abbreviation":"B"}),
        ));
        (
            Arc::new(Mutex::new(c)),
            ok(integer(&a, "id")),
            ok(integer(&b, "id")),
        )
    }
    fn request(provider_id: i64, expected: Option<i64>, pattern: Value) -> Publish {
        serde_json::from_value(json!({"provider_id":provider_id,"code":" fix ","expected_version_id":expected,"time_pattern":pattern,"reason":"Reviewed timing"})).unwrap()
    }
    #[tokio::test]
    async fn provider_overrides_resolve_dynamically_and_empty_differs_from_inherit() {
        let (db, a, b) = fixture();
        let first = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(a, None, json!("/XX/"))),
        )
        .await)
        .0;
        let _ = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(b, None, json!("XX/"))),
        )
        .await);
        {
            let c = ok(lock(&db));
            let selected = ok(resolve(&c, " Dr A ", "fix", "X"));
            assert_eq!(selected["provider_id"], a);
            assert_eq!(selected["time_pattern"], "/XX/");
            assert_eq!(selected["source"], "provider_override");
            assert_eq!(ok(resolve(&c, "Hyg B", "FIX", "X"))["time_pattern"], "XX/");
            assert_eq!(ok(resolve(&c, "Dr A", "OTHER", "X"))["time_pattern"], "X");
            for name in ["", "Unknown", "dr a"] {
                let unresolved = ok(resolve(&c, name, "FIX", "X"));
                assert!(unresolved["provider_id"].is_null());
                assert!(unresolved["provider_name"].is_null());
                assert_eq!(unresolved["time_pattern"], "X");
            }
        }
        let empty = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(a, first["id"].as_i64(), json!(""))),
        )
        .await)
        .0;
        {
            let c = ok(lock(&db));
            let selected = ok(resolve(&c, "Dr A", "FIX", "X"));
            assert_eq!(selected["time_pattern"], "");
            assert_eq!(selected["source"], "provider_override");
        }
        let inherited = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(a, empty["id"].as_i64(), Value::Null)),
        )
        .await)
        .0;
        let c = ok(lock(&db));
        let selected = ok(resolve(&c, "Dr A", "FIX", "X"));
        assert_eq!(selected["time_pattern"], "X");
        assert_eq!(selected["source"], "procedure_base");
        assert_eq!(selected["override_version_id"], inherited["id"]);
        assert_eq!(selected["override_revision"], 3);
        assert_eq!(
            ok(record(
                &c,
                "provider_timing_versions",
                first["id"].as_i64().unwrap()
            )),
            first
        );
        assert!(ok(list(&c, "procedures")).is_empty());
        assert!(ok(list(&c, "appointments")).is_empty());
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn publication_guards_stale_noop_inactive_and_rolls_back_with_audit() {
        let (db, a, _) = fixture();
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(a, None, Value::Null))
            )
            .await
            .is_err()
        );
        let first = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(a, None, json!("/X/"))),
        )
        .await)
        .0;
        assert_eq!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(a, None, json!("XX")))
            )
            .await
            .expect_err("Stale expected version")
            .0,
            StatusCode::CONFLICT
        );
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(a, first["id"].as_i64(), json!("/X/")))
            )
            .await
            .is_err()
        );
        for pattern in ["x", " X", "X\n", "🦷", &"X".repeat(289)] {
            assert!(
                publish(
                    State(db.clone()),
                    HeaderMap::new(),
                    Json(request(a, first["id"].as_i64(), json!(pattern)))
                )
                .await
                .is_err()
            );
        }
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_provider_timing BEFORE INSERT ON audit WHEN NEW.action='provider_timing_published' BEGIN SELECT RAISE(ABORT,'fixture rollback'); END;").unwrap();
        }
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(a, first["id"].as_i64(), json!("XX")))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(
                ok(list(&c, "provider_timing_versions")),
                vec![first.clone()]
            );
            c.execute_batch("DROP TRIGGER fail_provider_timing;")
                .unwrap();
            let mut provider = ok(record(&c, "providers", a));
            provider["active"] = json!(false);
            ok(save(&c, "providers", a, &provider));
        }
        assert!(
            publish(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(a, first["id"].as_i64(), json!("XX")))
            )
            .await
            .is_err()
        );
        let tombstone = ok(publish(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(a, first["id"].as_i64(), Value::Null)),
        )
        .await)
        .0;
        assert_eq!(tombstone["revision"], 2);
        assert!(tombstone["time_pattern"].is_null());
    }
    #[test]
    fn publication_requires_explicit_nullable_string_and_rejects_unknown_fields() {
        let value =
            json!({"provider_id":1,"code":"FIX","expected_version_id":null,"reason":"Reviewed"});
        assert!(serde_json::from_value::<Publish>(value.clone()).is_err());
        for pattern in [json!(false), json!(5), json!([]), json!({})] {
            let mut invalid = value.clone();
            invalid["time_pattern"] = pattern;
            assert!(serde_json::from_value::<Publish>(invalid).is_err());
        }
        let mut unknown = value;
        unknown["time_pattern"] = Value::Null;
        unknown["revision"] = json!(2);
        assert!(serde_json::from_value::<Publish>(unknown).is_err());
    }
}
