//! Staff-recorded contact outcomes. This module never sends messages.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outcome {
    revision: i64,
    expected_start: String,
    confirmation: String,
    channel: String,
    note: String,
}
pub(super) fn record_change(
    c: &Connection,
    a: &mut Value,
    previous: &Value,
    channel: &str,
    note: &str,
) -> ApiResult<()> {
    let revision = a["confirmation_revision"]
        .as_i64()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| bad("Confirmation revision limit"))?;
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let event = insert(
        c,
        "confirmation_events",
        json!({"patient_id":a["patient_id"],"appointment_id":a["id"],"appointment_start":a["start"],"revision":revision,"previous":previous,"confirmation":a["confirmation"],"channel":channel,"note":note,"actor":actor,"delivery_status":"not_sent_by_application"}),
    )?;
    a["confirmation_revision"] = json!(revision);
    a["confirmation_updated_at"] = event["created_at"].clone();
    audit(c, "confirmation", "appointments", integer(a, "id")?)
}
pub(super) async fn record_outcome(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Outcome>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if q.revision < 0
        || !["unconfirmed", "contacted", "confirmed", "declined"].contains(&q.confirmation.as_str())
        || ![
            "phone",
            "in_person",
            "email",
            "text",
            "other",
            "status_only",
        ]
        .contains(&q.channel.as_str())
        || q.note.trim().is_empty()
        || q.note.len() > 2000
    {
        return Err(bad(
            "Select a confirmation outcome/channel and provide a note up to 2000 bytes",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut a = record(&tx, "appointments", id)?;
    defaults("appointments", &mut a);
    if a["confirmation_revision"].as_i64().unwrap_or(0) != q.revision
        || a["start"] != q.expected_start
    {
        return Err(conflict(
            "Appointment time or confirmation changed; reload before recording contact",
        ));
    }
    if ["completed", "cancelled", "broken"].contains(&a["status"].as_str().unwrap_or("")) {
        return Err(conflict("This visit is no longer awaiting confirmation"));
    }
    let previous = a
        .get("confirmation")
        .cloned()
        .unwrap_or(json!("unconfirmed"));
    a["confirmation"] = json!(q.confirmation);
    record_change(&tx, &mut a, &previous, &q.channel, q.note.trim())?;
    save(&tx, "appointments", id, &a)?;
    tx.commit()?;
    Ok(Json(a))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    #[tokio::test]
    async fn contact_attempts_are_revisioned_and_preserve_visit_and_attendance() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(
            &c,
            "patients",
            json!({"name":"Confirmation fixture"}),
        ));
        let a = ok(insert(
            &c,
            "appointments",
            json!({"patient_id":p["id"],"start":"2026-10-12T09:00","end":"2026-10-12T10:00"}),
        ));
        let id = a["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let request = |revision, confirmation: &str| Outcome {
            revision,
            expected_start: "2026-10-12T09:00".into(),
            confirmation: confirmation.into(),
            channel: "phone".into(),
            note: "Staff reports phone call".into(),
        };
        let Json(contacted) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(0, "contacted")),
        )
        .await);
        assert_eq!(contacted["confirmation_revision"], 1);
        assert_eq!(contacted["status"], "scheduled");
        assert!(contacted["arrived_at"].is_null());
        assert!(
            record_outcome(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(0, "confirmed"))
            )
            .await
            .is_err()
        );
        let Json(again) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(1, "contacted")),
        )
        .await);
        assert_eq!(again["confirmation_revision"], 2);
        let Json(declined) = ok(record_outcome(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(2, "declined")),
        )
        .await);
        assert_eq!(declined["status"], "scheduled");
        let c = ok(lock(&db));
        let events = ok(list(&c, "confirmation_events"));
        assert_eq!(events.len(), 3);
        assert_eq!(events[0]["previous"], "unconfirmed");
        assert_eq!(events[2]["delivery_status"], "not_sent_by_application");
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn moving_confirmed_visits_resets_confirmation_with_history() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Reschedule fixture"})));
        let a = ok(insert(
            &c,
            "appointments",
            json!({"patient_id":p["id"],"start":"2026-10-12T09:00","end":"2026-10-12T10:00","confirmation":"confirmed"}),
        ));
        let id = a["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let Json(moved) = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), id)),
            HeaderMap::new(),
            Json(json!({"start":"2026-10-13T09:00","end":"2026-10-13T10:00","expected_appointment":a})),
        )
        .await);
        assert_eq!(moved["confirmation"], "unconfirmed");
        assert_eq!(moved["confirmation_revision"], 1);
        let c = ok(lock(&db));
        let events = ok(list(&c, "confirmation_events"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["previous"], "confirmed");
        assert_eq!(events[0]["appointment_start"], "2026-10-13T09:00");
    }
    #[tokio::test]
    async fn moved_or_cancelled_visits_and_bad_outcomes_reject_contact() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Moved fixture"})));
        let a = ok(insert(
            &c,
            "appointments",
            json!({"patient_id":p["id"],"start":"2026-10-13T09:00","end":"2026-10-13T10:00"}),
        ));
        let id = a["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let request = || Outcome {
            revision: 0,
            expected_start: "2026-10-12T09:00".into(),
            confirmation: "confirmed".into(),
            channel: "phone".into(),
            note: "Test".into(),
        };
        assert!(
            record_outcome(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request())
            )
            .await
            .is_err()
        );
        let mut q = request();
        q.expected_start = "2026-10-13T09:00".into();
        q.note = " ".into();
        assert!(
            record_outcome(State(db.clone()), Path(id), HeaderMap::new(), Json(q))
                .await
                .is_err()
        );
        let _ = ok(super::super::update(
            State(db.clone()),
            Path(("appointments".into(), id)),
            HeaderMap::new(),
            Json(json!({"status":"cancelled","expected_appointment":a})),
        )
        .await);
        let mut q = request();
        q.expected_start = "2026-10-13T09:00".into();
        assert!(
            record_outcome(State(db.clone()), Path(id), HeaderMap::new(), Json(q))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert!(ok(list(&c, "confirmation_events")).is_empty());
    }
}
