//! Patient appointment index; visit dates reflect current scheduling, not prior reschedule dates.
use super::*;
use axum::extract::Query;
use serde::Deserialize;
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Filters {
    date_from: Option<String>,
    date_to: Option<String>,
    status: Option<String>,
    provider: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}
pub(super) async fn history(
    State(db): State<Db>,
    Path(id): Path<i64>,
    Query(q): Query<Filters>,
) -> ApiResult<Json<Value>> {
    let parse = |v: &Option<String>| -> ApiResult<Option<NaiveDate>> {
        v.as_ref()
            .map(|s| {
                NaiveDate::parse_from_str(s, "%Y-%m-%d")
                    .map_err(|_| bad("Invalid appointment-history date"))
            })
            .transpose()
    };
    let from = parse(&q.date_from)?;
    let to = parse(&q.date_to)?;
    if from.zip(to).is_some_and(|(a, b)| a > b) {
        return Err(bad("Start date must not follow end date"));
    }
    if q.status.as_ref().is_some_and(|s| {
        ![
            "scheduled",
            "arrived",
            "seated",
            "completed",
            "cancelled",
            "broken",
        ]
        .contains(&s.as_str())
    }) {
        return Err(bad("Invalid appointment status"));
    }
    let limit = q.limit.unwrap_or(25);
    if !(1..=200).contains(&limit) {
        return Err(bad("Limit must be 1–200"));
    }
    if q.provider.as_ref().is_some_and(|s| s.len() > 500) {
        return Err(bad("Provider filter is too long"));
    }
    let c = lock(&db)?;
    let p = record(&c, "patients", id)?;
    let mut visits = Vec::new();
    for mut a in list(&c, "appointments")? {
        defaults("appointments", &mut a);
        if a["patient_id"] != id {
            continue;
        }
        let day = timestamp(&a, "start")?.date();
        if from.is_some_and(|d| day < d)
            || to.is_some_and(|d| day > d)
            || q.status.as_ref().is_some_and(|s| a["status"] != *s)
            || q.provider
                .as_ref()
                .is_some_and(|s| !scheduling::has_provider(&a, s))
        {
            continue;
        }
        let fields = [
            "id",
            "patient_id",
            "start",
            "end",
            "reason",
            "provider",
            "secondary_provider",
            "is_hygiene",
            "is_mirrored",
            "pattern",
            "pattern_secondary",
            "time_locked",
            "operatory",
            "status",
            "confirmation",
            "arrived_at",
            "seated_at",
            "dismissed_at",
        ];
        let projected = fields
            .into_iter()
            .filter_map(|key| a.get(key).map(|v| (key.to_owned(), v.clone())))
            .collect::<serde_json::Map<_, _>>();
        visits.push(Value::Object(projected));
    }
    visits.sort_by(|a, b| {
        b["start"]
            .as_str()
            .cmp(&a["start"].as_str())
            .then(b["id"].as_i64().cmp(&a["id"].as_i64()))
    });
    audit(&c, "read_visits", "patients", id)?;
    let total = visits.len();
    let offset = q.offset.unwrap_or(0);
    Ok(Json(
        json!({"patient":{"id":id,"name":p["name"]},"total":total,"offset":offset,"limit":limit,"visits":visits.into_iter().skip(offset).take(limit).collect::<Vec<_>>()}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(result: ApiResult<T>) -> T {
        result.unwrap_or_else(|e| panic!("{}", e.1))
    }
    #[tokio::test]
    async fn history_is_patient_scoped_filtered_paginated_and_projected() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"History fixture"})));
        let other = ok(insert(&c, "patients", json!({"name":"Other fixture"})));
        let pid = p["id"].as_i64().unwrap();
        for n in 0..28 {
            let mut visit = ok(insert(
                &c,
                "appointments",
                json!({"patient_id":pid,"start":format!("2026-10-{:02}T09:00",n+1),"end":format!("2026-10-{:02}T10:00",n+1),"reason":"Fixture visit","provider":"Dentist A","operatory":"Room A","status":if n%2==0 {"scheduled"}else{"cancelled"},"private_extra":"SECRET_EXTRA","procedure_ids":[]}),
            ));
            if n % 2 == 0 {
                visit["status"] = json!("completed");
                ok(save(
                    &c,
                    "appointments",
                    visit["id"].as_i64().unwrap(),
                    &visit,
                ));
            }
        }
        ok(insert(
            &c,
            "appointments",
            json!({"patient_id":other["id"],"start":"2026-10-31T09:00","end":"2026-10-31T10:00","reason":"OTHER_SECRET","provider":"Dentist A","operatory":"Room A","status":"scheduled"}),
        ));
        let db = Arc::new(Mutex::new(c));
        let Json(first) =
            ok(history(State(db.clone()), Path(pid), Query(Filters::default())).await);
        assert_eq!(first["total"], 28);
        assert_eq!(first["visits"].as_array().unwrap().len(), 25);
        assert_eq!(first["visits"][0]["start"], "2026-10-28T09:00");
        assert!(!first.to_string().contains("SECRET"));
        assert!(!first.to_string().contains("procedure_ids"));
        let Json(last) = ok(history(
            State(db.clone()),
            Path(pid),
            Query(Filters {
                offset: Some(25),
                ..Default::default()
            }),
        )
        .await);
        assert_eq!(last["visits"].as_array().unwrap().len(), 3);
        let Json(filtered) = ok(history(
            State(db.clone()),
            Path(pid),
            Query(Filters {
                date_from: Some("2026-10-01".into()),
                date_to: Some("2026-10-03".into()),
                status: Some("completed".into()),
                provider: Some("Dentist A".into()),
                ..Default::default()
            }),
        )
        .await);
        assert_eq!(filtered["total"], 2);
        for q in [
            Filters {
                limit: Some(0),
                ..Default::default()
            },
            Filters {
                status: Some("invented".into()),
                ..Default::default()
            },
            Filters {
                date_from: Some("bad".into()),
                ..Default::default()
            },
            Filters {
                date_from: Some("2026-10-03".into()),
                date_to: Some("2026-10-01".into()),
                ..Default::default()
            },
        ] {
            assert!(
                history(State(db.clone()), Path(pid), Query(q))
                    .await
                    .is_err()
            );
        }
        assert!(
            history(State(db), Path(999999), Query(Filters::default()))
                .await
                .is_err()
        );
    }
}

fn snapshot(v: &Value) -> Value {
    let mut v = v.clone();
    // Newly supported optional assignments must not manufacture changes on old rows.
    scheduling::defaults("appointments", &mut v);
    let fields = [
        "patient_id",
        "start",
        "end",
        "reason",
        "provider",
        "secondary_provider",
        "is_hygiene",
        "is_mirrored",
        "pattern",
        "pattern_secondary",
        "time_locked",
        "operatory",
        "status",
        "confirmation",
        "arrived_at",
        "seated_at",
        "dismissed_at",
        "completed_at",
    ];
    Value::Object(
        fields
            .into_iter()
            .filter_map(|key| v.get(key).map(|value| (key.to_owned(), value.clone())))
            .collect(),
    )
}
pub(super) fn record_change(
    c: &Connection,
    id: i64,
    before: &Value,
    after: &Value,
) -> ApiResult<()> {
    let prior = if before.get("id").is_none() {
        Value::Null
    } else {
        snapshot(before)
    };
    let next = snapshot(after);
    // Keep the link date when care moves to a different time. An attachment
    // to an existing appointment can be much later than its creation.
    let attached = |v: &Value| {
        v["procedure_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let previous = if prior.is_null() || !active(before) {
        Default::default()
    } else {
        attached(before)
    };
    let added = if active(after) {
        attached(after)
            .difference(&previous)
            .copied()
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    if prior == next && added.is_empty() {
        return Ok(());
    }
    let actor = auth::actor_snapshot();
    let mut event = json!({"appointment_id":id,"patient_id":after["patient_id"],"recorded_at":Utc::now().to_rfc3339(),"actor":actor,"kind":if prior.is_null(){"created"}else{"changed"},"before":prior,"after":next});
    if !added.is_empty() {
        event["services_added"] = json!(added);
    }
    c.execute(
        "INSERT INTO appointment_changes(appointment_id,patient_id,data) VALUES(?,?,?)",
        params![id, integer(after, "patient_id")?, event.to_string()],
    )?;
    Ok(())
}
pub(super) async fn changes(
    State(db): State<Db>,
    Path((patient_id, id)): Path<(i64, i64)>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    record(&c, "patients", patient_id)?;
    let appointment = record(&c, "appointments", id)?;
    if appointment["patient_id"] != patient_id {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Appointment not found for this patient".into(),
        ));
    }
    let mut query=c.prepare("SELECT id,data FROM appointment_changes WHERE appointment_id=? AND patient_id=? ORDER BY id DESC")?;
    let rows = query.query_map(params![id, patient_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut events = Vec::new();
    for row in rows {
        let (id, raw) = row?;
        let mut value: Value =
            serde_json::from_str(&raw).map_err(|_| bad("Stored appointment change is invalid"))?;
        // Service identifiers are private to financial and clinical reports.
        if let Some(fields) = value.as_object_mut() {
            fields.remove("services_added");
        }
        value["id"] = json!(id);
        events.push(value);
    }
    audit(&c, "read_visit_changes", "appointments", id)?;
    Ok(Json(
        json!({"patient_id":patient_id,"appointment_id":id,"includes_creation":events.iter().any(|v|v["kind"]=="created"),"events":events}),
    ))
}

#[cfg(test)]
mod change_tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    #[tokio::test]
    async fn history_tracks_provider_patterns_and_legacy_defaults_do_not_create_changes() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(
            &c,
            "patients",
            json!({"name":"Pattern history fixture"}),
        ));
        let pid = p["id"].as_i64().unwrap();
        let a = ok(insert(
            &c,
            "appointments",
            json!({"patient_id":pid,"start":"2099-01-01T09:00","end":"2099-01-01T10:00","provider":"Dentist","secondary_provider":"Hygienist","operatory":"Room"}),
        ));
        let id = a["id"].as_i64().unwrap();
        c.execute("UPDATE records SET data=json_remove(data,'$.pattern','$.pattern_secondary','$.time_locked') WHERE kind='appointments' AND id=?", [id]).unwrap();
        let mut legacy = ok(record(&c, "appointments", id));
        scheduling::defaults("appointments", &mut legacy);
        assert_eq!(legacy["time_locked"], true);
        ok(save(&c, "appointments", id, &legacy));
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM appointment_changes WHERE appointment_id=?",
                [id],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        legacy["pattern"] = json!("XXXXXX//////");
        legacy["pattern_secondary"] = json!("//////XXXXXX");
        legacy["time_locked"] = json!(false);
        ok(validate(&c, "appointments", &legacy, id));
        ok(save(&c, "appointments", id, &legacy));
        let db = Arc::new(Mutex::new(c));
        let Json(index) =
            ok(history(State(db.clone()), Path(pid), Query(Filters::default())).await);
        assert_eq!(index["visits"][0]["pattern"], "XXXXXX//////");
        assert_eq!(index["visits"][0]["pattern_secondary"], "//////XXXXXX");
        assert_eq!(index["visits"][0]["time_locked"], false);
        let Json(recorded) = ok(changes(State(db), Path((pid, id))).await);
        assert_eq!(recorded["events"].as_array().unwrap().len(), 2);
        for key in ["pattern", "pattern_secondary"] {
            assert_eq!(recorded["events"][0]["before"][key], "");
            assert_eq!(recorded["events"][0]["after"][key], legacy[key]);
        }
        assert_eq!(recorded["events"][0]["before"]["time_locked"], true);
        assert_eq!(recorded["events"][0]["after"]["time_locked"], false);
    }
    #[tokio::test]
    async fn changes_preserve_old_times_skip_noops_and_rollback_with_visit() {
        let mut c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Change fixture"})));
        let pid = p["id"].as_i64().unwrap();
        let mut a = ok(insert(
            &c,
            "appointments",
            json!({"patient_id":pid,"start":"2026-10-01T09:00","end":"2026-10-01T10:00","provider":"A","operatory":"A","reason":"Fixture","status":"scheduled"}),
        ));
        let id = a["id"].as_i64().unwrap();
        ok(save(&c, "appointments", id, &a));
        assert_eq!(
            c.query_row("SELECT count(*) FROM appointment_changes", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        a["start"] = json!("2026-10-02T09:00");
        a["end"] = json!("2026-10-02T10:00");
        {
            let tx = c.transaction().unwrap();
            ok(save(&tx, "appointments", id, &a));
            tx.commit().unwrap();
        }
        c.execute_batch("CREATE TRIGGER fail_visit BEFORE UPDATE ON records WHEN NEW.kind='appointments' BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        {
            let tx = c.transaction().unwrap();
            let mut failed = a.clone();
            failed["status"] = json!("cancelled");
            assert!(save(&tx, "appointments", id, &failed).is_err());
        }
        assert_eq!(ok(record(&c, "appointments", id)), a);
        assert_eq!(
            c.query_row("SELECT count(*) FROM appointment_changes", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert!(
            c.execute("UPDATE appointment_changes SET patient_id=999", [])
                .is_err()
        );
        assert!(c.execute("DELETE FROM appointment_changes", []).is_err());
        let db = Arc::new(Mutex::new(c));
        let Json(history) = ok(changes(State(db.clone()), Path((pid, id))).await);
        assert_eq!(history["includes_creation"], true);
        assert_eq!(history["events"][0]["before"]["start"], "2026-10-01T09:00");
        assert_eq!(history["events"][0]["after"]["start"], "2026-10-02T09:00");
        assert!(changes(State(db), Path((pid + 1, id))).await.is_err());
    }
}
