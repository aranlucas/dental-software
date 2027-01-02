//! Audited corrections to a patient's coverage metadata.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Details {
    subscriber_name: String,
    subscriber_id: String,
    relationship: String,
    priority: i64,
    effective_date: String,
    end_date: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    expected: Value,
    reason: String,
    details: Details,
    #[serde(default)]
    acknowledged_claim_ids: Vec<i64>,
}
pub(super) async fn revise(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Revision>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if q.reason.trim().is_empty() || q.reason.len() > 2000 {
        return Err(bad("A correction reason of 1–2000 bytes is required"));
    }
    for value in [&q.details.subscriber_name, &q.details.subscriber_id] {
        if value.trim().is_empty() || value.len() > 500 {
            return Err(bad("Subscriber fields require 1–500 bytes"));
        }
    }
    for s in [&q.details.effective_date, &q.details.end_date] {
        if !s.is_empty() {
            canonical_day(s)?;
        }
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let old = record(&tx, "enrollments", id)?;
    if old != q.expected {
        return Err(conflict(
            "Enrollment changed; reload before correcting coverage",
        ));
    }
    let mut next = old.clone();
    next["subscriber_name"] = json!(q.details.subscriber_name.trim());
    next["subscriber_id"] = json!(q.details.subscriber_id.trim());
    next["relationship"] = json!(q.details.relationship);
    next["priority"] = json!(q.details.priority);
    next["effective_date"] = json!(q.details.effective_date);
    next["end_date"] = json!(q.details.end_date);
    if next == old {
        return Err(bad("Change at least one coverage field"));
    }
    finance::validate(&tx, "enrollments", &next, id)?;
    let affected = outside_claims(&tx, id, &next)?;
    let mut expected_ids: Vec<_> = affected.iter().filter_map(|c| c["id"].as_i64()).collect();
    expected_ids.sort_unstable();
    let mut acknowledged = q.acknowledged_claim_ids;
    acknowledged.sort_unstable();
    if acknowledged != expected_ids {
        return Err(conflict(
            "Review and acknowledge every submitted or received claim outside the corrected coverage dates",
        ));
    }
    let revised = apply(&tx, old, next, &q.reason, &affected)?;
    tx.commit()?;
    Ok(Json(revised))
}

fn outside_claims(c: &Connection, id: i64, next: &Value) -> ApiResult<Vec<Value>> {
    let mut affected = Vec::new();
    for claim in patient_records(c, "claims", integer(next, "patient_id")?)?
        .into_iter()
        .filter(|c| c["enrollment_id"] == id && c["status"] != "void")
    {
        if !finance::coverage_contains(next, date(&claim, "service_date")?)? {
            if matches!(claim["status"].as_str(), Some("draft" | "ready")) {
                return Err(conflict(&format!(
                    "Resolve or void pending claim #{} before excluding its service date from coverage",
                    claim["id"]
                )));
            }
            affected.push(claim);
        }
    }
    Ok(affected)
}
fn apply(
    c: &Connection,
    old: Value,
    mut next: Value,
    reason: &str,
    affected: &[Value],
) -> ApiResult<Value> {
    let id = integer(&old, "id")?;
    let revision = old["revision"]
        .as_i64()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| bad("Revision limit"))?;
    next["revision"] = json!(revision);
    next["updated_at"] = json!(Utc::now().to_rfc3339());
    let actor = auth::actor_snapshot();
    insert(
        c,
        "enrollment_revisions",
        json!({"patient_id":old["patient_id"],"enrollment_id":id,"revision":revision,"before":old,"after":next,"reason":reason.trim(),"actor":actor,"affected_claims":affected}),
    )?;
    save(c, "enrollments", id, &next)?;
    audit(c, "revise_coverage", "enrollments", id)?;
    Ok(next)
}

/// Stage an inclusive coverage end using exactly the same validation, claims
/// and immutable correction history as the individual coverage editor.
pub(crate) fn shorten(
    c: &Connection,
    old: &Value,
    through: NaiveDate,
    reason: &str,
) -> ApiResult<Vec<Value>> {
    let id = integer(old, "id")?;
    if through < date(old, "effective_date")?
        || (old["end_date"].as_str().is_some_and(|s| !s.is_empty())
            && through >= date(old, "end_date")?)
    {
        return Err(bad(
            "Choose an earlier coverage end on or after the enrollment start.",
        ));
    }
    let mut next = old.clone();
    next["end_date"] = json!(through);
    finance::validate(c, "enrollments", &next, id)?;
    let affected = outside_claims(c, id, &next)?;
    apply(c, old.clone(), next, reason, &affected)?;
    Ok(affected)
}

pub(super) fn validate(v: &Value) -> ApiResult<()> {
    if integer(v, "revision")? < 1 || integer(v, "enrollment_id")? < 1 {
        return Err(bad("Invalid enrollment history revision"));
    }
    Ok(())
}
pub(super) async fn history(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let current = record(&c, "enrollments", id)?;
    let mut events: Vec<_> = list(&c, "enrollment_revisions")?
        .into_iter()
        .filter(|e| e["enrollment_id"] == id)
        .collect();
    events.sort_by_key(|e| e["revision"].as_i64().unwrap_or(0));
    let initial = events
        .first()
        .map(|e| e["before"].clone())
        .unwrap_or_else(|| current.clone());
    events.reverse();
    Ok(Json(
        json!({"current":current,"initial":initial,"events":events}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PriorityItem {
    enrollment_id: i64,
    priority: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Priorities {
    patient_id: i64,
    expected: Vec<Value>,
    priorities: Vec<PriorityItem>,
    reason: String,
}
pub(super) async fn reorder(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Priorities>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if q.reason.trim().is_empty() || q.reason.len() > 2000 {
        return Err(bad("A priority-change reason of 1–2000 bytes is required"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    record(&tx, "patients", q.patient_id)?;
    let mut current: Vec<_> = list(&tx, "enrollments")?
        .into_iter()
        .filter(|e| e["patient_id"] == q.patient_id)
        .collect();
    current.sort_by_key(|e| e["id"].as_i64());
    let mut expected = q.expected;
    expected.sort_by_key(|e| e["id"].as_i64());
    if current.is_empty() || current != expected {
        return Err(conflict(
            "The patient's coverage list changed; reload before reordering",
        ));
    }
    let mut priorities = std::collections::HashMap::new();
    for item in q.priorities {
        if item.priority < 1
            || priorities
                .insert(item.enrollment_id, item.priority)
                .is_some()
        {
            return Err(bad("Provide each enrollment once with a positive priority"));
        }
    }
    if priorities.len() != current.len()
        || current
            .iter()
            .any(|e| !priorities.contains_key(&e["id"].as_i64().unwrap()))
    {
        return Err(bad("Include exactly this patient's full enrollment list"));
    }
    let now = Utc::now().to_rfc3339();
    let mut changes = Vec::new();
    let mut result = Vec::new();
    for old in current {
        let id = integer(&old, "id")?;
        let mut next = old.clone();
        next["priority"] = json!(priorities[&id]);
        if next != old {
            next["revision"] = json!(
                old["revision"]
                    .as_i64()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or_else(|| bad("Revision limit"))?
            );
            next["updated_at"] = json!(now);
            // Intermediate priorities exist only inside this transaction; validate the final set below.
            save(&tx, "enrollments", id, &next)?;
            changes.push(json!({"before":old,"after":next}));
        }
        result.push(next);
    }
    if changes.is_empty() {
        return Err(bad("Change at least one priority"));
    }
    for e in &result {
        finance::validate(&tx, "enrollments", e, integer(e, "id")?)?;
    }
    let actor = auth::actor_snapshot();
    let batch = insert(
        &tx,
        "enrollment_priority_changes",
        json!({"patient_id":q.patient_id,"changes":changes,"reason":q.reason.trim(),"actor":actor}),
    )?;
    for change in &changes {
        let next = &change["after"];
        let id = integer(next, "id")?;
        insert(
            &tx,
            "enrollment_revisions",
            json!({"patient_id":q.patient_id,"enrollment_id":id,"revision":next["revision"],"before":change["before"],"after":next,"reason":q.reason.trim(),"actor":actor,"affected_claims":[],"priority_change_id":batch["id"]}),
        )?;
        audit(&tx, "reorder_coverage", "enrollments", id)?;
    }
    tx.commit()?;
    Ok(Json(json!({"enrollments":result,"priority_change":batch})))
}
pub(super) fn validate_priority_change(v: &Value) -> ApiResult<()> {
    if !v["changes"].as_array().is_some_and(|a| !a.is_empty()) {
        return Err(bad("Priority changes required"));
    }
    text(v, "reason")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn details(e: &Value) -> Details {
        serde_json::from_value(json!({"subscriber_name":e["subscriber_name"],"subscriber_id":e["subscriber_id"],"relationship":e["relationship"],"priority":e["priority"],"effective_date":e["effective_date"],"end_date":e["end_date"]})).unwrap()
    }
    fn fixture() -> (Db, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Coverage fixture"})));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Fixture","plan_name":"Example"}),
        ));
        let e = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_name":"Example","subscriber_id":"OLD","effective_date":"2020-01-01"}),
        ));
        (Arc::new(Mutex::new(c)), e)
    }
    #[tokio::test]
    async fn corrections_preserve_claim_snapshot_and_duplicate_protection() {
        let (db, e) = fixture();
        let id = e["id"].as_i64().unwrap();
        let procedure = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "procedures",
                json!({"patient_id":e["patient_id"],"code":"FIX","description":"Fictional procedure","fee_cents":10000}),
            ))
        };
        let _ = ok(super::super::complete(
            State(db.clone()),
            Path(procedure["id"].as_i64().unwrap()),
            HeaderMap::new(),
        )
        .await);
        let payload = json!({"patient_id":e["patient_id"],"enrollment_id":id,"procedure_ids":[procedure["id"]]});
        let (_, Json(claim)) =
            ok(
                finance::create_claim(State(db.clone()), HeaderMap::new(), Json(payload.clone()))
                    .await,
            );
        let mut d = details(&e);
        d.subscriber_id = "CORRECTED".into();
        d.end_date = Local::now().date_naive().to_string();
        let Json(changed) = ok(revise(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Revision {
                acknowledged_claim_ids: vec![],
                expected: e.clone(),
                reason: "Correct payer member number and record coverage end".into(),
                details: d,
            }),
        )
        .await);
        assert_eq!(changed["revision"], 1);
        assert_eq!(changed["patient_id"], e["patient_id"]);
        assert_eq!(changed["plan_id"], e["plan_id"]);
        assert!(
            finance::create_claim(State(db.clone()), HeaderMap::new(), Json(payload))
                .await
                .is_err()
        );
        let mut stale = details(&e);
        stale.subscriber_name = "Other".into();
        assert!(
            revise(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(Revision {
                    acknowledged_claim_ids: vec![],
                    expected: e.clone(),
                    reason: "Stale".into(),
                    details: stale
                })
            )
            .await
            .is_err()
        );
        let Json(h) = ok(history(State(db.clone()), Path(id)).await);
        assert_eq!(h["initial"], e);
        assert_eq!(h["events"][0]["after"], changed);
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "claims", claim["id"].as_i64().unwrap()))["enrollment_snapshot"],
            e
        );
    }
    #[tokio::test]
    async fn invalid_overlap_noop_and_audit_failure_leave_coverage_unchanged() {
        let (db, e) = fixture();
        let id = e["id"].as_i64().unwrap();
        {
            let c = ok(lock(&db));
            let mut other = e.clone();
            other["priority"] = json!(2);
            other["subscriber_id"] = json!("SECOND");
            ok(insert(&c, "enrollments", other));
        }
        for kind in ["noop", "priority", "date", "reason"] {
            let mut d = details(&e);
            let mut reason = "Correction".to_string();
            match kind {
                "priority" => d.priority = 2,
                "date" => d.end_date = "2019-01-01".into(),
                "reason" => {
                    reason.clear();
                    d.subscriber_id = "NEW".into()
                }
                _ => (),
            };
            assert!(
                revise(
                    State(db.clone()),
                    Path(id),
                    HeaderMap::new(),
                    Json(Revision {
                        acknowledged_claim_ids: vec![],
                        expected: e.clone(),
                        reason,
                        details: d
                    })
                )
                .await
                .is_err(),
                "{kind}"
            );
        }
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_coverage BEFORE INSERT ON audit WHEN NEW.action='revise_coverage' BEGIN SELECT RAISE(ABORT,'fixture rollback'); END;").unwrap();
        }
        let mut d = details(&e);
        d.subscriber_id = "NEW".into();
        assert!(
            revise(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(Revision {
                    acknowledged_claim_ids: vec![],
                    expected: e.clone(),
                    reason: "Rollback check".into(),
                    details: d
                })
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "enrollments", id)), e);
        assert!(ok(list(&c, "enrollment_revisions")).is_empty());
    }
    #[tokio::test]
    async fn replacement_enrollment_aliases_and_retrospective_claim_acknowledgement() {
        let (db, e) = fixture();
        let id = e["id"].as_i64().unwrap();
        let today = Local::now().date_naive();
        let yesterday = today.pred_opt().unwrap();
        let earlier = yesterday.pred_opt().unwrap();
        let p = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "procedures",
                json!({"patient_id":e["patient_id"],"code":"FIX","description":"Alias fixture","fee_cents":1000}),
            ))
        };
        let _ = ok(super::super::complete(
            State(db.clone()),
            Path(p["id"].as_i64().unwrap()),
            HeaderMap::new(),
        )
        .await);
        let(_,Json(claim))=ok(finance::create_claim(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":e["patient_id"],"enrollment_id":id,"procedure_ids":[p["id"]],"service_date":yesterday.to_string()}))).await);
        let mut d = details(&e);
        d.subscriber_id = "NEW".into();
        d.end_date = yesterday.to_string();
        let Json(changed) = ok(revise(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(Revision {
                expected: e.clone(),
                details: d,
                reason: "Correction and coverage end".into(),
                acknowledged_claim_ids: vec![],
            }),
        )
        .await);
        let replacement = {
            let c = ok(lock(&db));
            let mut v = e.clone();
            v["subscriber_id"] = json!("NEW");
            v["effective_date"] = json!(today.to_string());
            ok(insert(&c, "enrollments", v))
        };
        assert!(finance::create_claim(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":e["patient_id"],"enrollment_id":replacement["id"],"procedure_ids":[p["id"]],"service_date":today.to_string()}))).await.is_err());
        let request = |ids: Vec<i64>| {
            let mut d = details(&changed);
            d.end_date = earlier.to_string();
            Revision {
                expected: changed.clone(),
                details: d,
                reason: "Retroactive termination; payer follow-up required".into(),
                acknowledged_claim_ids: ids,
            }
        };
        let cid = claim["id"].as_i64().unwrap();
        assert!(
            revise(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(vec![cid]))
            )
            .await
            .is_err()
        );
        for status in ["ready", "submitted"] {
            let _ = ok(finance::claim_status(
                State(db.clone()),
                Path(cid),
                HeaderMap::new(),
                Json(json!({"status":status})),
            )
            .await);
        }
        assert!(
            revise(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(vec![]))
            )
            .await
            .is_err()
        );
        let _ = ok(revise(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(vec![cid])),
        )
        .await);
        let Json(history) = ok(history(State(db.clone()), Path(id)).await);
        assert_eq!(history["events"][0]["affected_claims"][0]["id"], cid);
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "claims", cid))["status"], "submitted");
        assert_eq!(ok(record(&c, "claims", cid))["enrollment_snapshot"], e);
    }
    fn priority_fixture() -> (Db, Vec<Value>) {
        let (db, e) = fixture();
        let records = {
            let c = ok(lock(&db));
            let mut next = e.clone();
            next["subscriber_id"] = json!("SECOND");
            next["priority"] = json!(2);
            let second = ok(insert(&c, "enrollments", next));
            let mut historic = e.clone();
            historic["effective_date"] = json!("2018-01-01");
            historic["end_date"] = json!("2019-12-31");
            let historic = ok(insert(&c, "enrollments", historic));
            vec![e, second, historic]
        };
        (db, records)
    }
    fn swap_request(records: &[Value]) -> Priorities {
        Priorities {
            patient_id: records[0]["patient_id"].as_i64().unwrap(),
            expected: records.to_vec(),
            priorities: records
                .iter()
                .enumerate()
                .map(|(i, e)| PriorityItem {
                    enrollment_id: e["id"].as_i64().unwrap(),
                    priority: if i == 0 {
                        2
                    } else if i == 1 {
                        1
                    } else {
                        e["priority"].as_i64().unwrap()
                    },
                })
                .collect(),
            reason: "Reorder primary and secondary coverage".into(),
        }
    }
    #[tokio::test]
    async fn atomic_priority_swap_preserves_claim_and_unmodified_history() {
        let (db, records) = priority_fixture();
        let e = &records[0];
        let p = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "procedures",
                json!({"patient_id":e["patient_id"],"code":"FIX","description":"Priority fixture","fee_cents":1000}),
            ))
        };
        let _ = ok(super::super::complete(
            State(db.clone()),
            Path(p["id"].as_i64().unwrap()),
            HeaderMap::new(),
        )
        .await);
        let(_,Json(claim))=ok(finance::create_claim(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":e["patient_id"],"enrollment_id":e["id"],"procedure_ids":[p["id"]]}))).await);
        let Json(result) = ok(reorder(
            State(db.clone()),
            HeaderMap::new(),
            Json(swap_request(&records)),
        )
        .await);
        let c = ok(lock(&db));
        let first = ok(record(&c, "enrollments", e["id"].as_i64().unwrap()));
        assert_eq!(first["priority"], 2);
        assert_eq!(first["revision"], 1);
        assert_eq!(
            ok(record(
                &c,
                "enrollments",
                records[1]["id"].as_i64().unwrap()
            ))["priority"],
            1
        );
        assert_eq!(
            ok(record(
                &c,
                "enrollments",
                records[2]["id"].as_i64().unwrap()
            )),
            records[2]
        );
        let events = ok(list(&c, "enrollment_revisions"));
        assert_eq!(events.len(), 2);
        for event in events {
            assert_eq!(event["priority_change_id"], result["priority_change"]["id"]);
        }
        assert_eq!(
            ok(record(&c, "claims", claim["id"].as_i64().unwrap())),
            claim
        );
    }
    #[tokio::test]
    async fn priority_batch_rejects_stale_incomplete_conflicting_and_rolls_back() {
        let (db, records) = priority_fixture();
        for kind in [
            "stale",
            "missing",
            "duplicate",
            "foreign",
            "overlap",
            "negative",
        ] {
            let mut q = swap_request(&records);
            match kind {
                "stale" => q.expected[0]["subscriber_id"] = json!("STALE"),
                "missing" => {
                    q.priorities.pop();
                }
                "duplicate" => q.priorities[1].enrollment_id = q.priorities[0].enrollment_id,
                "foreign" => q.patient_id = 99999,
                "overlap" => q.priorities[1].priority = 2,
                _ => q.priorities[0].priority = 0,
            }
            assert!(
                reorder(State(db.clone()), HeaderMap::new(), Json(q))
                    .await
                    .is_err(),
                "{kind}"
            );
            let c = ok(lock(&db));
            for e in &records {
                assert_eq!(ok(record(&c, "enrollments", e["id"].as_i64().unwrap())), *e)
            }
            assert!(ok(list(&c, "enrollment_priority_changes")).is_empty());
        }
        {
            let c = ok(lock(&db));
            c.execute_batch(&format!("CREATE TRIGGER fail_priority_audit BEFORE INSERT ON audit WHEN NEW.action='reorder_coverage' AND NEW.entity_id={} BEGIN SELECT RAISE(ABORT,'fixture rollback'); END;",records[1]["id"])).unwrap();
        }
        assert!(
            reorder(
                State(db.clone()),
                HeaderMap::new(),
                Json(swap_request(&records))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        for e in &records {
            assert_eq!(ok(record(&c, "enrollments", e["id"].as_i64().unwrap())), *e)
        }
        assert!(ok(list(&c, "enrollment_revisions")).is_empty());
        assert!(ok(list(&c, "enrollment_priority_changes")).is_empty());
    }
}
