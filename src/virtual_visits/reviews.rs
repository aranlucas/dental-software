//! Append-only consultation outcomes. These never change the appointment,
//! replace a progress note, complete a procedure or post to the ledger.
use super::*;
use workflow::{optional, signed_attempt};
pub(crate) const REVIEW: &str = "virtual_visit_reviews";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/virtual/review", post(review))
        .route(
            "/virtual-reviews.js",
            asset(
                "text/javascript",
                include_str!("../../static/virtual-reviews.js"),
            ),
        )
        .route(
            "/virtual-figures.js",
            asset(
                "text/javascript",
                include_str!("../../static/virtual-figures.js"),
            ),
        )
}
fn line<'a>(v: &'a Value, key: &str) -> ApiResult<&'a str> {
    let value = text(v, key)?;
    if value.len() > 4000 {
        return Err(bad("Use up to 4,000 bytes in each consultation field."));
    }
    Ok(value)
}
fn last(c: &Connection, pid: i64, room: i64) -> ApiResult<Option<Value>> {
    Ok(lookups::patient_records(c, REVIEW, pid)?
        .into_iter()
        .filter(|r| r["visit_id"] == room)
        .max_by_key(|r| r["id"].as_i64()))
}
fn source(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    duplicates::consolidation::working(c, pid)?;
    let base = on_patient(c, pid, EVENT, id)?;
    if base["event"] != "invited" {
        return Err(bad("Choose the original invitation."));
    }
    let live = c
        .query_row(
            "SELECT body FROM temp.virtual_rooms WHERE id=?",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if let Some(raw) = live {
        if active(c, &from_db(&raw)?)? {
            return Err(conflict(
                "End the virtual visit before signing its outcome.",
            ));
        }
        c.execute("DELETE FROM temp.virtual_rooms WHERE id=?", [id])?;
    }
    let events = lookups::patient_records(c, EVENT, pid)?;
    let related: Vec<_> = events.iter().filter(|r| r["visit_id"] == id).collect();
    let admitted = related.iter().any(|r| r["event"] == "admitted");
    let visit = on_patient(c, pid, "appointments", integer(&base, "appointment_id")?)?;
    Ok(
        json!({"visit_id":id,"appointment_id":base["appointment_id"],"provider":base["provider"],"scheduled_for":base["scheduled_for"],
        "host_name":base["host_name"],"admitted":admitted,"visit_current":visit["start"]==base["scheduled_for"]&&visit["provider"]==base["provider"],
        "events":related.iter().map(|r|r["id"].clone()).collect::<Vec<_>>()}),
    )
}
fn details(c: &Connection, v: &Value, src: &Value, pid: i64) -> ApiResult<Value> {
    let outcome = text(v, "outcome")?;
    choice(
        v,
        "outcome",
        &["consulted", "interrupted", "reschedule", "no_contact"],
    )?;
    if outcome == "consulted" && src["admitted"] != true {
        return Err(bad(
            "A completed consultation requires an admitted visitor.",
        ));
    }
    if outcome == "no_contact" && src["admitted"] == true {
        return Err(bad("This visit has an admission. Review the outcome."));
    }
    let review = line(v, "summary")?;
    let note_id = if v["note_id"].is_null() {
        Value::Null
    } else {
        let note = on_patient(c, pid, "signed_notes", integer(v, "note_id")?)?;
        if note["appointment_id"] != src["appointment_id"] || src["visit_current"] != true {
            return Err(bad("Choose a signed note for this appointment."));
        }
        note["id"].clone()
    };
    let next = if v["follow"] == true {
        let day = canonical_day(text(v, "due")?)?;
        if day < Local::now().date_naive() {
            return Err(bad("Choose today or later for follow-up."));
        }
        let owner = clinical_links::owner(c, integer(v, "owner_id")?)?;
        json!({"due":day,"owner":owner,"instructions":line(v,"instructions")?})
    } else {
        if v["follow"] != false
            || !v["owner_id"].is_null()
            || !optional(v, "due")?.is_empty()
            || !optional(v, "instructions")?.is_empty()
        {
            return Err(bad("Clear unused follow-up details or request follow-up."));
        }
        Value::Null
    };
    Ok(json!({"outcome":outcome,"summary":review,"note_id":note_id,"follow_up":next}))
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let op = text(&v, "operation")?;
    let mut keys = vec![
        "patient_id",
        "visit_id",
        "previous_id",
        "operation",
        "confirm",
        "request_id",
    ];
    match op {
        "sign" | "correct" => {
            keys.extend([
                "summary",
                "outcome",
                "note_id",
                "follow",
                "due",
                "owner_id",
                "instructions",
            ]);
            if op == "correct" {
                keys.push("reason");
            }
        }
        "complete" => keys.push("reason"),
        _ => return Err(bad("Choose a review action.")),
    }
    object(&v, &keys)?;
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "visit_id")?;
    let mut c = lock(&db)?;
    available_staff(&c, &h)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(item) = prior {
        return Ok(Json(item));
    }
    let src = source(&tx, pid, id)?;
    let current = last(&tx, pid, id)?;
    let prev = current
        .as_ref()
        .map(|r| r["id"].clone())
        .unwrap_or(Value::Null);
    if prev != v["previous_id"] || (op == "sign") != current.is_none() {
        return Err(conflict("The review changed. Refresh before signing."));
    }
    let reason = if op == "sign" {
        ""
    } else {
        line(&v, "reason")?
    };
    let review = if op == "complete" {
        let earlier = current
            .as_ref()
            .filter(|r| r["review"]["follow_up"].is_object() && r["operation"] != "complete")
            .ok_or_else(|| conflict("There is no outstanding follow-up for this review."))?;
        earlier["review"].clone()
    } else {
        details(&tx, &v, &src, pid)?
    };
    let item = create(
        &tx,
        REVIEW,
        json!({"patient_id":pid,"visit_id":id,"appointment_id":src["appointment_id"],"source":src,
       "previous_id":prev,"operation":op,"reason":reason,"review":review,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
