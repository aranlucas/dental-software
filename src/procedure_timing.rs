//! Procedure-derived draft timing, persisted recalculation locks and guarded saves.
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub(super) fn validate_lock(v: &Value) -> ApiResult<()> {
    if v.get("time_locked")
        .is_some_and(|value| !value.is_boolean())
    {
        return Err(bad("time_locked must be a boolean"));
    }
    Ok(())
}
fn locked(v: &Value) -> bool {
    v["time_locked"].as_bool().unwrap_or(true)
}
fn clinical_timing_permission() -> ApiResult<()> {
    if auth::current_actor().is_some_and(|a| !["admin", "clinician"].contains(&a.role.as_str())) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Procedure timing requires clinical permission".into(),
        ));
    }
    Ok(())
}
fn duration(v: &Value) -> ApiResult<chrono::Duration> {
    if v.get("start").is_some() {
        Ok(timestamp(v, "end")? - timestamp(v, "start")?)
    } else {
        chrono::Duration::try_minutes(integer(v, "duration_minutes")?)
            .ok_or_else(|| bad("Duration outside range"))
    }
}
fn timing_changed(v: &Value, prior: &Value) -> ApiResult<bool> {
    Ok(
        v["pattern"].as_str().unwrap_or("") != prior["pattern"].as_str().unwrap_or("")
            || v["pattern_secondary"].as_str().unwrap_or("")
                != prior["pattern_secondary"].as_str().unwrap_or("")
            || duration(v)? != duration(prior)?,
    )
}

/// Recalculation is a draft operation, not a background mutation of booked visits.
/// A reviewed source quote is mandatory at the saves which opt into or change automatic timing.
pub(super) fn validate_save(c: &Connection, v: &mut Value, prior: Option<&Value>) -> ApiResult<()> {
    if !v.is_object() {
        return Err(bad("Expected JSON object"));
    }
    validate_lock(v)?;
    let is_locked = locked(v);
    if v.get("time_locked").is_none() {
        v["time_locked"] = json!(true);
    }
    if !is_locked {
        let entering = prior.is_none_or(locked);
        if entering {
            clinical_timing_permission()?;
        }
        let changed = prior
            .map(|p| timing_changed(v, p))
            .transpose()?
            .unwrap_or(false);
        let has_procedures = v["procedure_ids"]
            .as_array()
            .is_some_and(|ids| !ids.is_empty());
        let selection_changed = prior.is_some_and(|p| v["procedure_ids"] != p["procedure_ids"]);
        let providers_changed = prior.is_some_and(|p| {
            ["provider", "secondary_provider"]
                .iter()
                .any(|key| v[*key].as_str().unwrap_or("") != p[*key].as_str().unwrap_or(""))
        });
        if has_procedures
            && (entering || changed || selection_changed || providers_changed)
            && v.get("timing_token").is_none()
        {
            return Err(conflict(
                "Automatic timing needs a current calculation; recalculate or lock the current timing",
            ));
        }
        if !has_procedures && !entering && changed {
            return Err(conflict(
                "Lock timing before changing its duration or provider marks without attached procedures",
            ));
        }
    }
    validate_request(c, v)
}

pub(super) fn validate_pattern(value: &Value) -> ApiResult<()> {
    let pattern = value
        .as_str()
        .ok_or_else(|| bad("Procedure timing must be text"))?;
    if pattern.len() > 288 || !pattern.bytes().all(|b| matches!(b, b'X' | b'/')) {
        return Err(bad(
            "Procedure timing accepts at most 288 X or / symbols, each five minutes",
        ));
    }
    Ok(())
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Preview {
    patient_id: i64,
    procedure_ids: Vec<i64>,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    secondary_provider: String,
}

fn combine(patterns: &[&str]) -> ApiResult<String> {
    let mut leading = 0;
    let mut trailing = 0;
    let mut work = String::new();
    for pattern in patterns {
        let prefix = pattern.bytes().take_while(|b| *b == b'/').count();
        leading = leading.max(prefix);
        if prefix == pattern.len() {
            continue;
        }
        let suffix = pattern.bytes().rev().take_while(|b| *b == b'/').count();
        trailing = trailing.max(suffix);
        work.push_str(&pattern[prefix..pattern.len() - suffix]);
        if leading + work.len() + trailing > 288 {
            return Err(bad("Combined procedure timing exceeds 24 hours"));
        }
    }
    if leading + work.len() + trailing > 288 {
        return Err(bad("Combined procedure timing exceeds 24 hours"));
    }
    Ok(format!(
        "{}{}{}",
        "/".repeat(leading),
        work,
        "/".repeat(trailing)
    ))
}

fn quote(c: &Connection, q: &Preview) -> ApiResult<Value> {
    let patient = record(c, "patients", q.patient_id)?;
    if q.provider.len() > 500 || q.secondary_provider.len() > 500 {
        return Err(bad("Timing provider names must be at most 500 bytes"));
    }
    let primary = if q.provider.trim().is_empty() {
        patient["primary_provider"].as_str().unwrap_or("").trim()
    } else {
        q.provider.trim()
    };
    let hygiene = if q.secondary_provider.trim().is_empty() {
        primary
    } else {
        q.secondary_provider.trim()
    };
    if q.procedure_ids.is_empty() || q.procedure_ids.len() > 100 {
        return Err(bad("Select 1–100 procedures to preview timing"));
    }
    let resolver = provider_timing::Resolver::new(c)?;
    let mut seen = std::collections::HashSet::new();
    let mut sources = Vec::new();
    for id in &q.procedure_ids {
        if !seen.insert(id) {
            return Err(bad("Duplicate procedure in timing preview"));
        }
        let p = record(c, "procedures", *id)?;
        if p["patient_id"] != q.patient_id {
            return Err(bad("Procedure belongs to another patient"));
        }
        if !matches!(
            p["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        ) {
            return Err(bad(
                "Only planned, accepted or completed treatment has schedulable timing",
            ));
        }
        let base = p.get("time_pattern").cloned().unwrap_or(json!(""));
        validate_pattern(&base)?;
        let is_hygiene = p["is_hygiene"].as_bool().unwrap_or(false);
        let mut source = resolver.resolve(
            if is_hygiene { hygiene } else { primary },
            text(&p, "code")?,
            base.as_str().unwrap(),
        )?;
        validate_pattern(&source["time_pattern"])?;
        if source["time_pattern"] == "" {
            return Err(bad(&format!(
                "Procedure {} has no timing in its {}; configure timing or lock the visit for manual timing",
                p["code"].as_str().unwrap_or(""),
                if source["source"] == "provider_override" {
                    "provider override"
                } else {
                    "saved base timing"
                }
            )));
        }
        source["procedure_id"] = json!(id);
        source["code"] = p["code"].clone();
        source["status"] = p["status"].clone();
        source["base_time_pattern"] = base;
        source["is_hygiene"] = json!(is_hygiene);
        source["catalog_version_id"] = p["time_pattern_source"]["version_id"].clone();
        source["timing_revision"] = json!(p["timing_revision"].as_i64().unwrap_or(0));
        sources.push(source);
    }
    let patterns = sources
        .iter()
        .map(|s| s["time_pattern"].as_str().unwrap())
        .collect::<Vec<_>>();
    let pattern = combine(&patterns)?;
    let mut result = json!({"patient_id":q.patient_id,"procedure_ids":q.procedure_ids,"duration_minutes":pattern.len()*5,"pattern":pattern,"sources":sources});
    // A comparison token, not a credential. The complete quote is recomputed inside the save transaction.
    result["expected_token"] = json!(format!(
        "{:x}",
        Sha256::digest(result.to_string().as_bytes())
    ));
    Ok(result)
}

pub(super) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Preview>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    Ok(Json(quote(&c, &q)?))
}

/// Used only at an explicit appointment/queue save boundary, before validation/history.
pub(super) fn validate_request(c: &Connection, v: &mut Value) -> ApiResult<()> {
    let Some(token) = v.get("timing_token") else {
        return Ok(());
    };
    clinical_timing_permission()?;
    let token = token
        .as_str()
        .filter(|s| s.len() == 64)
        .ok_or_else(|| bad("A valid timing preview token is required"))?;
    let procedure_ids = v["procedure_ids"]
        .as_array()
        .ok_or_else(|| bad("Procedure IDs are required for timing"))?
        .iter()
        .map(|id| {
            id.as_i64()
                .ok_or_else(|| bad("Procedure IDs must be integers"))
        })
        .collect::<ApiResult<Vec<_>>>()?;
    let current = quote(
        c,
        &Preview {
            patient_id: integer(v, "patient_id")?,
            procedure_ids,
            provider: v["provider"].as_str().unwrap_or("").into(),
            secondary_provider: v["secondary_provider"].as_str().unwrap_or("").into(),
        },
    )?;
    if current["expected_token"] != token {
        return Err(conflict(
            "Procedure timing changed; preview the latest timing before saving",
        ));
    }
    let duration = if v.get("start").is_some() {
        let duration = timestamp(v, "end")? - timestamp(v, "start")?;
        if duration != chrono::Duration::minutes(integer(&current, "duration_minutes")?) {
            return Err(conflict(
                "Visit duration differs from the reviewed procedure timing",
            ));
        }
        duration.num_minutes()
    } else {
        integer(v, "duration_minutes")?
    };
    if v["pattern"] != current["pattern"] || current["duration_minutes"] != duration {
        return Err(conflict(
            "Visit timing differs from the preview; recalculate or use manual timing",
        ));
    }
    v.as_object_mut().unwrap().remove("timing_token");
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    expected: Value,
    time_pattern: String,
    #[serde(default, deserialize_with = "present_bool")]
    is_hygiene: Option<bool>,
}
fn present_bool<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<bool>, D::Error> {
    bool::deserialize(deserializer).map(Some)
}
pub(super) async fn edit(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Edit>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    validate_pattern(&json!(q.time_pattern))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut procedure = record(&tx, "procedures", id)?;
    defaults("procedures", &mut procedure);
    if auth::visible_snapshot(&procedure) != q.expected {
        return Err(conflict("Treatment changed; reopen timing before saving"));
    }
    if !matches!(procedure["status"].as_str(), Some("planned" | "accepted")) {
        return Err(conflict(
            "Only planned or accepted treatment timing can be edited",
        ));
    }
    let before = procedure["time_pattern"].as_str().unwrap_or("").to_string();
    let before_is_hygiene = procedure["is_hygiene"].as_bool().unwrap_or(false);
    let is_hygiene = q.is_hygiene.unwrap_or(before_is_hygiene);
    if before == q.time_pattern && before_is_hygiene == is_hygiene {
        return Err(conflict("No procedure timing change"));
    }
    let revision = procedure["timing_revision"]
        .as_i64()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| bad("Timing revision limit"))?;
    let mut history = procedure["timing_history"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if history.len() >= 1000 {
        return Err(bad("Timing history limit"));
    }
    history.push(json!({"revision":revision,"before":before,"after":q.time_pattern,"before_is_hygiene":before_is_hygiene,"after_is_hygiene":is_hygiene,"previous_source":procedure["time_pattern_source"],"at":Utc::now().to_rfc3339(),"actor":auth::current_actor().map(|a|json!({"id":a.id,"name":a.name,"role":a.role}))}));
    procedure["time_pattern"] = json!(q.time_pattern);
    procedure["is_hygiene"] = json!(is_hygiene);
    procedure["time_pattern_source"] = Value::Null;
    procedure["timing_revision"] = json!(revision);
    procedure["timing_history"] = json!(history);
    validate(&tx, "procedures", &procedure, id)?;
    save(&tx, "procedures", id, &procedure)?;
    audit(&tx, "procedure_timing_changed", "procedures", id)?;
    tx.commit()?;
    Ok(Json(procedure))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Db, i64, Vec<i64>) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let patient = ok(insert(&c, "patients", json!({"name":"Timing fixture"})));
        let pid = integer(&patient, "id").unwrap_or(0);
        let mut ids = Vec::new();
        for (code, pattern) in [("ONE", "//X/X/"), ("TWO", "/XX///")] {
            let p = ok(insert(
                &c,
                "procedures",
                json!({"patient_id":pid,"code":code,"description":"Fictional care","fee_cents":10000,"time_pattern":pattern}),
            ));
            ids.push(integer(&p, "id").unwrap_or(0));
        }
        (Arc::new(Mutex::new(c)), pid, ids)
    }
    async fn patch_visit(db: &Db, visit: &Value, mut patch: Value) -> ApiResult<Json<Value>> {
        patch["expected_appointment"] = visit.clone();
        update(
            State(db.clone()),
            Path(("appointments".into(), ok(integer(visit, "id")))),
            HeaderMap::new(),
            Json(patch),
        )
        .await
    }
    async fn override_time(
        db: &Db,
        provider: i64,
        code: &str,
        pattern: Value,
        prior: Option<i64>,
    ) -> Value {
        ok(provider_timing::publish(State(db.clone()), HeaderMap::new(), Json(serde_json::from_value(json!({"provider_id":provider,"code":code,"time_pattern":pattern,"expected_version_id":prior,"reason":"Fixture timing"})).unwrap())).await).0
    }
    #[tokio::test]
    async fn provider_and_hygiene_sources_follow_the_draft_and_guard_source_changes() {
        let (db, pid, ids) = fixture();
        let providers = {
            let c = ok(lock(&db));
            let mut patient = ok(record(&c, "patients", pid));
            patient["primary_provider"] = json!("Dentist A");
            ok(save(&c, "patients", pid, &patient));
            let mut p = ok(record(&c, "procedures", ids[1]));
            p["is_hygiene"] = json!(true);
            // Treatment's assigned provider is not the appointment timing lookup provider.
            p["provider"] = json!("Dentist B");
            ok(save(&c, "procedures", ids[1], &p));
            ["Dentist A", "Dentist B", "Hygienist"].map(|name| {
                ok(insert(
                    &c,
                    "providers",
                    json!({"name":name,"abbreviation":name}),
                ))
            })
        };
        let a = ok(integer(&providers[0], "id"));
        let b = ok(integer(&providers[1], "id"));
        let h = ok(integer(&providers[2], "id"));
        override_time(&db, a, "ONE", json!("/X/"), None).await;
        let bv = override_time(&db, b, "ONE", json!("/XXX/"), None).await;
        override_time(&db, h, "TWO", json!("//XX/"), None).await;
        let q = |provider: &str| Preview {
            patient_id: pid,
            procedure_ids: ids.clone(),
            provider: provider.into(),
            secondary_provider: "Hygienist".into(),
        };
        let first = ok(preview(State(db.clone()), HeaderMap::new(), Json(q(""))).await).0;
        assert_eq!(first["pattern"], "//XXX/");
        assert_eq!(first["sources"][0]["provider_id"], a);
        assert_eq!(first["sources"][1]["provider_id"], h);
        assert_eq!(first["sources"][1]["is_hygiene"], true);
        let (_, Json(visit)) = ok(create(State(db.clone()),Path("appointments".into()),HeaderMap::new(),Json(json!({"patient_id":pid,"procedure_ids":ids,"provider":"Dentist A","secondary_provider":"Hygienist","is_hygiene":false,"start":"2099-03-01T10:00","end":"2099-03-01T10:30","time_locked":false,"pattern":first["pattern"],"timing_token":first["expected_token"]}))).await);
        let reassigned_role = ok(patch_visit(&db, &visit, json!({"is_hygiene":true})).await).0;
        assert_eq!(reassigned_role["pattern"], visit["pattern"]);
        for patch in [
            json!({"provider":"Dentist B"}),
            json!({"provider":"Dentist B","timing_token":first["expected_token"]}),
        ] {
            assert_eq!(
                patch_visit(&db, &reassigned_role, patch)
                    .await
                    .err()
                    .unwrap()
                    .0,
                StatusCode::CONFLICT
            );
        }
        let second = ok(preview(State(db.clone()), HeaderMap::new(), Json(q("Dentist B"))).await).0;
        assert_eq!(second["pattern"], "//XXXXX/");
        let moved = ok(patch_visit(&db,&reassigned_role,json!({"provider":"Dentist B","end":"2099-03-01T10:40","pattern":second["pattern"],"timing_token":second["expected_token"]})).await).0;
        let changed = override_time(&db, b, "ONE", json!("X"), bv["id"].as_i64()).await;
        override_time(&db, b, "ONE", json!("/XXX/"), changed["id"].as_i64()).await;
        assert_eq!(
            patch_visit(
                &db,
                &moved,
                json!({"timing_token":second["expected_token"]})
            )
            .await
            .err()
            .unwrap()
            .0,
            StatusCode::CONFLICT
        );
        let retained =
            ok(patch_visit(&db, &moved, json!({"reason":"Retain booked timing"})).await).0;
        assert_eq!(retained["pattern"], moved["pattern"]);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "appointments")), vec![retained]);
        assert!(ok(list(&c, "ledger")).is_empty());
        assert_eq!(
            ok(record(&c, "procedures", ids[1]))["provider"],
            "Dentist B"
        );
    }
    #[tokio::test]
    async fn override_empty_is_not_inheritance_and_hygiene_edits_are_guarded() {
        let (db, pid, ids) = fixture();
        let provider = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "providers",
                json!({"name":"Dr. Morgan","abbreviation":"DM"}),
            ))
        };
        let provider_id = ok(integer(&provider, "id"));
        let q = || Preview {
            patient_id: pid,
            procedure_ids: vec![ids[0]],
            provider: "Dr. Morgan".into(),
            ..Preview::default()
        };
        let base = ok(preview(State(db.clone()), HeaderMap::new(), Json(q())).await).0;
        let empty = override_time(&db, provider_id, "ONE", json!(""), None).await;
        assert!(
            preview(State(db.clone()), HeaderMap::new(), Json(q()))
                .await
                .err()
                .unwrap()
                .1
                .contains("provider override")
        );
        let removed =
            override_time(&db, provider_id, "ONE", Value::Null, empty["id"].as_i64()).await;
        let inherited = ok(preview(State(db.clone()), HeaderMap::new(), Json(q())).await).0;
        assert_eq!(base["pattern"], inherited["pattern"]);
        assert_ne!(base["expected_token"], inherited["expected_token"]);
        assert_eq!(
            inherited["sources"][0]["override_version_id"],
            removed["id"]
        );
        assert_eq!(inherited["sources"][0]["source"], "procedure_base");
        let before = {
            let c = ok(lock(&db));
            ok(record(&c, "procedures", ids[0]))
        };
        assert!(
            update(
                State(db.clone()),
                Path(("procedures".into(), ids[0])),
                HeaderMap::new(),
                Json(json!({"is_hygiene":true}))
            )
            .await
            .is_err()
        );
        let changed = ok(edit(
            State(db.clone()),
            Path(ids[0]),
            HeaderMap::new(),
            Json(Edit {
                expected: before.clone(),
                time_pattern: before["time_pattern"].as_str().unwrap().into(),
                is_hygiene: Some(true),
            }),
        )
        .await)
        .0;
        assert_eq!(changed["is_hygiene"], true);
        assert_eq!(changed["timing_history"][0]["before_is_hygiene"], false);
        assert_eq!(changed["timing_history"][0]["after_is_hygiene"], true);
        assert_ne!(
            ok(preview(State(db.clone()), HeaderMap::new(), Json(q())).await).0["expected_token"],
            inherited["expected_token"]
        );
        for invalid in [json!(null), json!("true"), json!(1)] {
            assert!(
                serde_json::from_value::<Edit>(
                    json!({"expected":changed,"time_pattern":"X","is_hygiene":invalid})
                )
                .is_err()
            );
        }
        let detached = ok(update(
            State(db.clone()),
            Path(("procedures".into(), ids[0])),
            HeaderMap::new(),
            Json(json!({"code":"NEW"})),
        )
        .await)
        .0;
        assert_eq!(detached["is_hygiene"], false);
        assert!(detached["time_pattern_source"].is_null());
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn automatic_timing_requires_a_current_quote_but_legacy_manual_timing_stays_locked() {
        let (db, pid, ids) = fixture();
        let payload = json!({"patient_id":pid,"start":"2099-03-01T10:00","end":"2099-03-01T10:50","procedure_ids":ids,"pattern":"//X/XXX///","secondary_provider":"Hygiene"});
        for flag in [json!(null), json!("false"), json!(0), json!(false)] {
            let mut invalid = payload.clone();
            invalid["time_locked"] = flag;
            assert!(
                create(
                    State(db.clone()),
                    Path("appointments".into()),
                    HeaderMap::new(),
                    Json(invalid)
                )
                .await
                .is_err()
            );
        }
        let (_, Json(manual)) = ok(create(
            State(db.clone()),
            Path("appointments".into()),
            HeaderMap::new(),
            Json(payload),
        )
        .await);
        assert_eq!(manual["time_locked"], true);
        assert!(
            patch_visit(&db, &manual, json!({"time_locked":false}))
                .await
                .is_err()
        );
        let reviewed = ok(preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(Preview {
                patient_id: pid,
                procedure_ids: ids.clone(),
                ..Preview::default()
            }),
        )
        .await)
        .0;
        let automatic = ok(patch_visit(&db, &manual, json!({"time_locked":false,"timing_token":reviewed["expected_token"],"pattern_secondary":"XXXXXXXXXX"})).await).0;
        assert_eq!(automatic["time_locked"], false);
        assert_eq!(automatic["pattern_secondary"], "XXXXXXXXXX");
        assert!(automatic.get("timing_token").is_none());
        for patch in [
            json!({"procedure_ids":[ids[1],ids[0]]}),
            json!({"pattern":"XXXXXXXXXX"}),
            json!({"pattern_secondary":"//////////"}),
            json!({"end":"2099-03-01T10:50:01"}),
        ] {
            let e = patch_visit(&db, &automatic, patch).await.err().unwrap();
            assert_eq!(e.0, StatusCode::CONFLICT);
            assert!(e.1.contains("current calculation"));
        }
        let locked = ok(patch_visit(&db,&automatic,json!({"time_locked":true,"end":"2099-03-01T11:00","pattern":"","pattern_secondary":""})).await).0;
        assert_eq!(locked["time_locked"], true);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "appointments")), vec![locked]);
        assert!(ok(list(&c, "ledger")).is_empty());
        assert_eq!(
            c.query_row("SELECT count(*) FROM appointment_changes", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            3
        );
    }
    #[tokio::test]
    async fn saved_automatic_timing_can_move_after_source_changes_without_silent_retiming() {
        let (db, pid, ids) = fixture();
        let reviewed = ok(preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(Preview {
                patient_id: pid,
                procedure_ids: ids.clone(),
                ..Preview::default()
            }),
        )
        .await)
        .0;
        let payload = json!({"patient_id":pid,"start":"2099-03-01T10:00:30","end":"2099-03-01T10:50:30","procedure_ids":ids,"pattern":reviewed["pattern"],"secondary_provider":"Hygiene","time_locked":false,"timing_token":reviewed["expected_token"]});
        let (_, Json(visit)) = ok(create(
            State(db.clone()),
            Path("appointments".into()),
            HeaderMap::new(),
            Json(payload),
        )
        .await);
        let before = {
            let c = ok(lock(&db));
            ok(record(&c, "procedures", ids[0]))
        };
        let _ = ok(edit(
            State(db.clone()),
            Path(ids[0]),
            HeaderMap::new(),
            Json(Edit {
                is_hygiene: None,
                expected: before,
                time_pattern: "/X/".into(),
            }),
        )
        .await);
        let moved = ok(patch_visit(&db,&visit,json!({"start":"2099-03-02T11:00:30","end":"2099-03-02T11:50:30","reason":"Follow-up visit"})).await).0;
        assert_eq!(moved["pattern"], visit["pattern"]);
        assert_eq!(moved["time_locked"], false);
        let stale = patch_visit(
            &db,
            &moved,
            json!({"timing_token":reviewed["expected_token"]}),
        )
        .await
        .err()
        .unwrap();
        assert_eq!(stale.0, StatusCode::CONFLICT);
        let current = ok(preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(Preview {
                patient_id: pid,
                procedure_ids: ids.clone(),
                ..Preview::default()
            }),
        )
        .await)
        .0;
        let resized = ok(patch_visit(&db,&moved,json!({"end":"2099-03-02T11:35:30","pattern":current["pattern"],"pattern_secondary":"XXXXXXX","timing_token":current["expected_token"]})).await).0;
        assert_eq!(resized["pattern"], "/XXX///");
        assert_eq!(resized["time_locked"], false);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "appointments")), vec![resized]);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn removing_all_procedures_preserves_automatic_timing_until_manual_mode_is_chosen() {
        let (db, pid, ids) = fixture();
        let reviewed = ok(preview(
            State(db.clone()),
            HeaderMap::new(),
            Json(Preview {
                patient_id: pid,
                procedure_ids: ids.clone(),
                ..Preview::default()
            }),
        )
        .await)
        .0;
        let (_, Json(visit)) = ok(create(State(db.clone()),Path("appointments".into()),HeaderMap::new(),Json(json!({"patient_id":pid,"start":"2099-03-01T10:00","end":"2099-03-01T10:50","procedure_ids":ids,"pattern":reviewed["pattern"],"time_locked":false,"timing_token":reviewed["expected_token"]}))).await);
        let empty = ok(patch_visit(&db, &visit, json!({"procedure_ids":[]})).await).0;
        assert_eq!(empty["pattern"], visit["pattern"]);
        assert_eq!(empty["end"], visit["end"]);
        assert_eq!(empty["time_locked"], false);
        for patch in [
            json!({"end":"2099-03-01T11:00","pattern":""}),
            json!({"pattern":"XXXXXXXXXX"}),
        ] {
            let error = patch_visit(&db, &empty, patch).await.err().unwrap();
            assert_eq!(error.0, StatusCode::CONFLICT);
            assert!(error.1.contains("Lock timing"));
        }
        let locked = ok(patch_visit(
            &db,
            &empty,
            json!({"time_locked":true,"end":"2099-03-01T11:00","pattern":""}),
        )
        .await)
        .0;
        let waiting = ok(patch_visit(&db, &locked, json!({"time_locked":false})).await).0;
        assert_eq!(waiting["time_locked"], false);
        assert_eq!(waiting["end"], locked["end"]);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "appointments")), vec![waiting]);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn combination_shares_outer_time_but_keeps_internal_gaps_and_order() {
        for (input, expected) in [
            (vec!["//X/X/", "/XX///"], "//X/XXX///"),
            (vec!["/XX///", "//X/X/"], "//XXX/X///"),
            (vec!["////", "/X/"], "////X/"),
            (vec!["//", "////"], "////"),
            (vec!["X"], "X"),
            (vec!["/X/X//"], "/X/X//"),
        ] {
            assert_eq!(ok(combine(&input)), expected);
        }
        assert_eq!(ok(combine(&[&"/".repeat(288)])).len(), 288);
        assert!(combine(&[&"X".repeat(288), "X"]).is_err());
        assert!(combine(&["X", &"/".repeat(288)]).is_err());
        for invalid in [
            json!(null),
            json!(5),
            json!("x"),
            json!(" X"),
            json!("X "),
            json!("XX\n"),
            json!("🦷"),
            json!("X".repeat(289)),
        ] {
            assert!(validate_pattern(&invalid).is_err());
        }
    }
    #[tokio::test]
    async fn reviewed_timing_is_read_only_and_stale_or_different_drafts_do_not_save() {
        let (db, pid, ids) = fixture();
        let q = || Preview {
            patient_id: pid,
            procedure_ids: ids.clone(),
            ..Preview::default()
        };
        let reviewed = ok(preview(State(db.clone()), HeaderMap::new(), Json(q())).await).0;
        assert_eq!(reviewed["pattern"], "//X/XXX///");
        assert_eq!(reviewed["duration_minutes"], 50);
        let payload = || json!({"patient_id":pid,"start":"2099-03-01T10:00","end":"2099-03-01T10:50","procedure_ids":ids,"pattern":reviewed["pattern"],"timing_token":reviewed["expected_token"]});
        let mut wrong_duration = payload();
        wrong_duration["end"] = json!("2099-03-01T10:55");
        assert!(
            create(
                State(db.clone()),
                Path("appointments".into()),
                HeaderMap::new(),
                Json(wrong_duration)
            )
            .await
            .is_err()
        );
        let mut wrong_pattern = payload();
        wrong_pattern["pattern"] = json!("XXXXXXXXXX");
        assert!(
            create(
                State(db.clone()),
                Path("appointments".into()),
                HeaderMap::new(),
                Json(wrong_pattern)
            )
            .await
            .is_err()
        );
        let (_, Json(visit)) = ok(create(
            State(db.clone()),
            Path("appointments".into()),
            HeaderMap::new(),
            Json(payload()),
        )
        .await);
        assert!(visit.get("timing_token").is_none());
        let before = {
            let c = ok(lock(&db));
            ok(record(&c, "procedures", ids[0]))
        };
        let changed = ok(edit(
            State(db.clone()),
            Path(ids[0]),
            HeaderMap::new(),
            Json(Edit {
                is_hygiene: None,
                expected: before.clone(),
                time_pattern: "/X/".into(),
            }),
        )
        .await)
        .0;
        assert_eq!(changed["timing_revision"], 1);
        assert_eq!(changed["timing_history"][0]["before"], "//X/X/");
        assert_eq!(changed["timing_history"][0]["after"], "/X/");
        let restored = ok(edit(
            State(db.clone()),
            Path(ids[0]),
            HeaderMap::new(),
            Json(Edit {
                is_hygiene: None,
                expected: changed,
                time_pattern: "//X/X/".into(),
            }),
        )
        .await)
        .0;
        assert_eq!(restored["timing_revision"], 2);
        let failure = update(
            State(db.clone()),
            Path(("appointments".into(), integer(&visit, "id").unwrap_or(0))),
            HeaderMap::new(),
            Json(json!({"expected_appointment":visit,"timing_token":reviewed["expected_token"]})),
        )
        .await
        .err()
        .unwrap();
        assert_eq!(failure.0, StatusCode::CONFLICT);
        assert!(failure.1.contains("changed"));
        assert!(
            edit(
                State(db.clone()),
                Path(ids[0]),
                HeaderMap::new(),
                Json(Edit {
                    is_hygiene: None,
                    expected: before,
                    time_pattern: "X".into()
                })
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "appointments")), vec![visit]);
        assert!(ok(list(&c, "ledger")).is_empty());
        assert_eq!(
            c.query_row("SELECT count(*) FROM appointment_changes", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[tokio::test]
    async fn missing_other_patient_duplicate_and_unschedulable_treatment_are_rejected() {
        let (db, pid, ids) = fixture();
        let (missing, other_pid) = {
            let c = ok(lock(&db));
            let missing = ok(insert(
                &c,
                "procedures",
                json!({"patient_id":pid,"code":"MISSING","description":"No timing","fee_cents":0}),
            ));
            let other = ok(insert(&c, "patients", json!({"name":"Other"})));
            (
                integer(&missing, "id").unwrap_or(0),
                integer(&other, "id").unwrap_or(0),
            )
        };
        for q in [
            Preview {
                patient_id: pid,
                procedure_ids: vec![],
                ..Preview::default()
            },
            Preview {
                patient_id: pid,
                procedure_ids: vec![ids[0], ids[0]],
                ..Preview::default()
            },
            Preview {
                patient_id: pid,
                procedure_ids: vec![missing],
                ..Preview::default()
            },
            Preview {
                patient_id: other_pid,
                procedure_ids: ids.clone(),
                ..Preview::default()
            },
        ] {
            assert!(
                preview(State(db.clone()), HeaderMap::new(), Json(q))
                    .await
                    .is_err()
            );
        }
        let c = ok(lock(&db));
        let mut p = ok(record(&c, "procedures", ids[0]));
        p["status"] = json!("declined");
        ok(save(&c, "procedures", ids[0], &p));
        assert!(
            quote(
                &c,
                &Preview {
                    patient_id: pid,
                    procedure_ids: ids,
                    ..Preview::default()
                }
            )
            .is_err()
        );
        assert!(ok(list(&c, "appointments")).is_empty());
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn timing_edit_is_guarded_atomic_and_cannot_change_completed_treatment() {
        let (db, _, ids) = fixture();
        let before = {
            let c = ok(lock(&db));
            ok(record(&c, "procedures", ids[0]))
        };
        assert!(
            update(
                State(db.clone()),
                Path(("procedures".into(), ids[0])),
                HeaderMap::new(),
                Json(json!({"time_pattern":"X"}))
            )
            .await
            .is_err()
        );
        for key in ["time_pattern_source", "timing_revision", "timing_history"] {
            let mut patch = json!({});
            patch[key] = json!({});
            assert!(
                update(
                    State(db.clone()),
                    Path(("procedures".into(), ids[0])),
                    HeaderMap::new(),
                    Json(patch)
                )
                .await
                .is_err()
            );
        }
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_timing BEFORE INSERT ON audit WHEN NEW.action='procedure_timing_changed' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            edit(
                State(db.clone()),
                Path(ids[0]),
                HeaderMap::new(),
                Json(Edit {
                    is_hygiene: None,
                    expected: before.clone(),
                    time_pattern: "X".into()
                })
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(record(&c, "procedures", ids[0])), before);
            c.execute_batch("DROP TRIGGER fail_timing;").unwrap();
        }
        let completed = ok(complete(State(db.clone()), Path(ids[0]), HeaderMap::new()).await).0;
        assert!(
            edit(
                State(db.clone()),
                Path(ids[0]),
                HeaderMap::new(),
                Json(Edit {
                    is_hygiene: None,
                    expected: completed,
                    time_pattern: "X".into()
                })
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "ledger")).len(), 1);
    }
}
