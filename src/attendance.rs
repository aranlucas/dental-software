//! Operational attendance is independent of appointment confirmation and billing.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    revision: i64,
    action: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    times: Option<Times>,
}
#[derive(Deserialize, serde::Serialize, Clone, Default)]
#[serde(deny_unknown_fields)]
struct Times {
    arrived_at: Option<String>,
    seated_at: Option<String>,
    dismissed_at: Option<String>,
}
fn times(v: &Value) -> Times {
    let get = |key| v[key].as_str().map(str::to_owned);
    Times {
        arrived_at: get("arrived_at"),
        seated_at: get("seated_at"),
        dismissed_at: get("dismissed_at"),
    }
}
fn validate_times(t: &Times) -> ApiResult<()> {
    let parse = |s: &Option<String>| -> ApiResult<Option<chrono::DateTime<Utc>>> {
        s.as_ref()
            .map(|v| {
                chrono::DateTime::parse_from_rfc3339(v)
                    .map(|d| d.with_timezone(&Utc))
                    .map_err(|_| bad("Attendance times require a timezone offset"))
            })
            .transpose()
    };
    let a = parse(&t.arrived_at)?;
    let s = parse(&t.seated_at)?;
    let d = parse(&t.dismissed_at)?;
    if (s.is_some() || d.is_some()) && a.is_none()
        || s.zip(a).is_some_and(|(s, a)| s < a)
        || d.zip(s.or(a)).is_some_and(|(d, s)| d < s)
    {
        return Err(bad("Arrival must precede seating and dismissal"));
    }
    if [a, s, d].into_iter().flatten().any(|t| t > Utc::now()) {
        return Err(bad("Attendance times cannot be in the future"));
    }
    Ok(())
}
fn persist(
    c: &Connection,
    appointment: &mut Value,
    next: Times,
    action: &str,
    reason: &str,
) -> ApiResult<()> {
    validate_times(&next)?;
    let before = times(appointment);
    let revision = appointment["attendance_revision"]
        .as_i64()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| bad("Attendance revision limit"))?;
    let actor = auth::actor_snapshot();
    insert(
        c,
        "attendance_events",
        json!({"patient_id":appointment["patient_id"],"appointment_id":appointment["id"],"revision":revision,"action":action,"reason":reason,"before":before,"after":next,"actor":actor}),
    )?;
    appointment["attendance_revision"] = json!(revision);
    for (key, value) in serde_json::to_value(next).unwrap().as_object().unwrap() {
        appointment[key] = value.clone();
    }
    Ok(())
}
pub(super) fn checkout(c: &Connection, a: &mut Value) -> ApiResult<()> {
    let id = integer(a, "id")?;
    let mut next = times(a);
    if a["status"] != "completed" || next.arrived_at.is_none() || next.dismissed_at.is_some() {
        return Err(conflict("This visit is no longer waiting for dismissal."));
    }
    next.dismissed_at = Some(Utc::now().to_rfc3339());
    persist(c, a, next, "dismiss", "Dismissed during visit checkout")?;
    save(c, "appointments", id, a)?;
    audit(c, "attendance", "appointments", id)
}
pub(super) fn portal_arrival(c: &Connection, a: &mut Value) -> ApiResult<()> {
    let mut next = times(a);
    if next.arrived_at.is_some() || next.dismissed_at.is_some() || a["status"] != "scheduled" {
        return Err(conflict("This appointment is no longer awaiting check-in"));
    }
    next.arrived_at = Some(Utc::now().to_rfc3339());
    persist(
        c,
        a,
        next,
        "arrive",
        "Patient checked in at the local kiosk",
    )
}

// Preserve legacy status entry points while recording their operational changes.
pub(super) fn status_changed(
    c: &Connection,
    appointment: &mut Value,
    prior_status: &Value,
) -> ApiResult<()> {
    if appointment["status"] == *prior_status {
        return Ok(());
    }
    let mut next = times(appointment);
    let now = Utc::now().to_rfc3339();
    match appointment["status"].as_str() {
        Some("arrived") if next.arrived_at.is_none() => next.arrived_at = Some(now),
        Some("seated") if next.seated_at.is_none() => {
            if next.arrived_at.is_none() {
                return Err(bad("Record arrival before seating"));
            }
            next.seated_at = Some(now);
        }
        _ => return Ok(()),
    }
    let action = appointment["status"].as_str().unwrap().to_owned();
    persist(
        c,
        appointment,
        next,
        &action,
        "Recorded through appointment status",
    )
}
pub(super) async fn change(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Change>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if q.revision < 0 || q.reason.len() > 2000 {
        return Err(bad("Invalid revision or reason"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut a = record(&tx, "appointments", id)?;
    defaults("appointments", &mut a);
    if a["attendance_revision"].as_i64().unwrap_or(0) != q.revision {
        return Err(conflict("Attendance changed; reload before editing"));
    }
    let mut next = times(&a);
    let now = Utc::now().to_rfc3339();
    if q.action != "correct" && q.times.is_some() {
        return Err(bad("Manual times require the correction action"));
    }
    if q.action != "correct"
        && ["cancelled", "broken"].contains(&a["status"].as_str().unwrap_or(""))
    {
        return Err(conflict("Cancelled or broken appointments cannot check in"));
    }
    match q.action.as_str() {
        "arrive" if next.arrived_at.is_none() && a["status"] != "completed" => {
            next.arrived_at = Some(now)
        }
        "seat"
            if next.arrived_at.is_some()
                && next.seated_at.is_none()
                && next.dismissed_at.is_none()
                && a["status"] != "completed" =>
        {
            next.seated_at = Some(now)
        }
        "dismiss" if next.arrived_at.is_some() && next.dismissed_at.is_none() => {
            next.dismissed_at = Some(now)
        }
        "correct" => {
            if q.reason.trim().is_empty() {
                return Err(bad("Attendance correction requires a reason"));
            }
            next = q
                .times
                .ok_or_else(|| bad("Provide all corrected attendance times; null clears a time"))?;
        }
        _ => {
            return Err(conflict(
                "Attendance action is invalid for the current visit state",
            ));
        }
    }
    persist(&tx, &mut a, next, &q.action, q.reason.trim())?;
    save(&tx, "appointments", id, &a)?;
    audit(&tx, "attendance", "appointments", id)?;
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
    async fn attendance_is_revisioned_correctable_and_never_posts_treatment() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Waiting patient"})));
        let a = ok(insert(
            &c,
            "appointments",
            json!({"patient_id":p["id"],"start":"2026-10-12T09:00","end":"2026-10-12T10:00"}),
        ));
        let id = a["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let request = |revision, action: &str| Change {
            revision,
            action: action.into(),
            reason: String::new(),
            times: None,
        };
        assert!(
            change(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(0, "seat"))
            )
            .await
            .is_err()
        );
        let Json(arrived) = ok(change(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(0, "arrive")),
        )
        .await);
        assert_eq!(arrived["status"], "scheduled");
        assert_eq!(arrived["confirmation"], "unconfirmed");
        assert!(
            change(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(request(0, "seat"))
            )
            .await
            .is_err()
        );
        let Json(seated) = ok(change(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(1, "seat")),
        )
        .await);
        assert_eq!(seated["arrived_at"], arrived["arrived_at"]);
        let Json(dismissed) = ok(change(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request(2, "dismiss")),
        )
        .await);
        assert!(dismissed["dismissed_at"].is_string());
        let corrected = Change {
            revision: 3,
            action: "correct".into(),
            reason: "Wrong visit selected".into(),
            times: Some(Times::default()),
        };
        let Json(cleared) = ok(change(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(corrected),
        )
        .await);
        assert!(cleared["arrived_at"].is_null());
        assert_eq!(cleared["attendance_revision"], 4);
        let c = ok(lock(&db));
        let history = ok(list(&c, "attendance_events"));
        assert_eq!(history.len(), 4);
        assert_eq!(history[3]["before"]["arrived_at"], arrived["arrived_at"]);
        assert_eq!(ok(record(&c, "appointments", id))["status"], "scheduled");
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn time_order_and_future_values_are_rejected() {
        assert!(
            validate_times(&Times {
                arrived_at: None,
                seated_at: Some("2020-01-01T10:00:00Z".into()),
                dismissed_at: None
            })
            .is_err()
        );
        assert!(
            validate_times(&Times {
                arrived_at: Some("2099-01-01T10:00:00Z".into()),
                ..Times::default()
            })
            .is_err()
        );
        assert!(
            validate_times(&Times {
                arrived_at: Some("2020-01-01T11:00:00Z".into()),
                seated_at: Some("2020-01-01T10:00:00Z".into()),
                dismissed_at: None
            })
            .is_err()
        );
    }
}
