//! Clinical reviews, signed examinations, addenda and referral follow-up.
use super::*;
use workflow::{check_revision, linked, object, on_patient, optional, past_day};

pub(super) const RECORDS: &[&str] = &[
    "health_reviews",
    "examinations",
    "exam_addenda",
    "referrals",
    "treatment_cases",
    cases::decisions::RECEIPT,
    cases::decisions::REVIEW,
    "specialty_records",
];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/care/health", post(health))
        .route("/api/care/exams", post(exam))
        .route("/api/care/exams/{id}/addenda", post(addendum))
        .route("/api/care/referrals", post(referral))
        .route("/api/care/referrals/{id}/progress", post(progress))
        .route("/api/care/specialty", post(specialty))
        .route(
            "/case-handout.js",
            asset("text/javascript", include_str!("../static/case-handout.js")),
        )
        .route(
            "/case-handout.css",
            asset("text/css", include_str!("../static/case-handout.css")),
        )
        .route(
            "/api/care/cases/{id}/handout",
            post(cases::handout::handout),
        )
        .route(
            "/api/care/decisions/{id}/evidence",
            post(cases::decisions::evidence),
        )
        .route(
            "/api/care/decisions/{id}/review",
            post(cases::decisions::countersign),
        )
        .route(
            "/case-ink.js",
            asset("text/javascript", include_str!("../static/case-ink.js")),
        )
        .route(
            "/case-ink.css",
            asset("text/css", include_str!("../static/case-ink.css")),
        )
        .route("/api/care/cases", post(cases::propose))
        .route(
            "/api/care/cases/{id}/estimate",
            post(case_estimates::change),
        )
        .route("/api/care/cases/{id}/decision", post(cases::decide))
        .route(
            "/api/care/procedures/{id}/reconsider",
            post(cases::reconsider),
        )
}

type Created = ApiResult<(StatusCode, Json<Value>)>;

pub(super) fn current_review(c: &Connection, v: &Value) -> ApiResult<Option<Value>> {
    let review = list(c, "health_reviews")?
        .into_iter()
        .rev()
        .find(|r| r["patient_id"] == v["patient_id"]);
    if review.as_ref().map(|r| &r["id"]).unwrap_or(&Value::Null) != &v["health_review_id"] {
        return Err(conflict(
            "Health history changed. Reload and review the current record.",
        ));
    }
    Ok(review)
}

async fn health(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "health_review_id",
            "reviewed_on",
            "allergies",
            "medications",
            "conditions",
            "notes",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let item = add_review(&tx, &v, None)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(super) fn add_review(c: &Connection, v: &Value, intake_id: Option<i64>) -> ApiResult<Value> {
    let day = past_day(v, "reviewed_on")?;
    if let Some(last) = current_review(c, v)?
        && day < date(&last, "reviewed_on")?
    {
        return Err(bad("The review cannot predate the latest health review"));
    }
    workflow::create(
        c,
        "health_reviews",
        json!({
            "patient_id":v["patient_id"], "previous_id":v["health_review_id"],"reviewed_on":day,"intake_id":intake_id,
            "allergies":text(v,"allergies")?,"medications":text(v,"medications")?,
            "conditions":text(v,"conditions")?,"notes":optional(v,"notes")?
        }),
    )
}

async fn exam(State(db): State<Db>, headers: HeaderMap, Json(mut v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "health_review_id",
            "appointment_id",
            "exam_date",
            "exam_type",
            "vital_id",
            "subjective",
            "objective",
            "assessment",
            "plan",
            "attest",
            "finding_ids",
            "medical_snapshot",
        ],
    )?;
    normalize(&mut v);
    let day = past_day(&v, "exam_date")?;
    choice(
        &v,
        "exam_type",
        &[
            "Comprehensive",
            "Periodic",
            "Limited",
            "Emergency",
            "Postoperative",
            "Consultation",
        ],
    )?;
    if v["attest"] != true {
        return Err(bad("Review and attest before signing the examination"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let patient_id = integer(&v, "patient_id")?;
    let review = current_review(&tx, &v)?;
    let medical_snapshot = medical::checked(&tx, patient_id, &v)?;
    let vital_reading = vitals::for_exam(&tx, &v, day)?;
    if let Some(visit) = linked(&tx, &v, "appointment_id", "appointments")?
        && (!active(&visit) || timestamp(&visit, "start")?.date() != day)
    {
        return Err(bad(
            "Choose a visit on the exam date that was not cancelled or broken",
        ));
    }
    let mut findings = Vec::new();
    if let Some(ids) = v.get("finding_ids") {
        let ids = ids
            .as_array()
            .filter(|a| a.len() <= 100)
            .ok_or_else(|| bad("Choose up to 100 findings"))?;
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            let id = id
                .as_i64()
                .filter(|i| seen.insert(*i))
                .ok_or_else(|| bad("Expected distinct finding IDs"))?;
            let finding = on_patient(&tx, patient_id, "tooth_findings", id)?;
            if date(&finding, "observed_date")? > day {
                return Err(bad(
                    "A selected finding was recorded after the examination date",
                ));
            }
            findings.push(id);
        }
    }
    let item = workflow::create(
        &tx,
        "examinations",
        json!({
            "patient_id":patient_id,"exam_date":day,"exam_type":v["exam_type"],"vital_id":v["vital_id"],"vital_reading":vital_reading, "appointment_id":v["appointment_id"],
            "health_review_id":review.map(|r|r["id"].clone()),"medical_snapshot":medical_snapshot,"finding_ids":findings,
            "subjective":text(&v,"subjective")?,"objective":text(&v,"objective")?,
            "assessment":text(&v,"assessment")?,"plan":text(&v,"plan")?,"status":"signed"
        }),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

async fn addendum(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["patient_id", "body"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    on_patient(&tx, integer(&v, "patient_id")?, "examinations", id)?;
    let item = workflow::create(
        &tx,
        "exam_addenda",
        json!({"patient_id":v["patient_id"],"exam_id":id,"body":text(&v,"body")?}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

fn tooth(v: &Value) -> ApiResult<&str> {
    let value = optional(v, "tooth")?;
    if !value.is_empty() && !teeth::universal(value) {
        return Err(bad("Use a Universal tooth identifier"));
    }
    Ok(value)
}

async fn referral(State(db): State<Db>, headers: HeaderMap, Json(mut v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "exam_id",
            "direction",
            "source_version_id",
            "contact",
            "specialty",
            "phone",
            "tooth",
            "reason",
            "due_date",
        ],
    )?;
    normalize(&mut v);
    choice(&v, "direction", &["outgoing", "incoming"])?;
    let due = canonical_day(text(&v, "due_date")?)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    linked(&tx, &v, "exam_id", "examinations")?;
    let directory = sources::clinical(&tx, &v)?;
    let item = workflow::create(
        &tx,
        "referrals",
        json!({
            "patient_id":v["patient_id"],"exam_id":v["exam_id"],"direction":v["direction"],"directory":directory,
            "contact":text(&v,"contact")?, "phone":optional(&v,"phone")?, "specialty":text(&v,"specialty")?,
            "tooth":tooth(&v)?,"reason":text(&v,"reason")?,"due_date":due,"status":"open","events":[]
        }),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

async fn progress(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["patient_id", "revision", "status", "note", "due_date"],
    )?;
    normalize(&mut v);
    choice(
        &v,
        "status",
        &[
            "contacted",
            "scheduled",
            "report received",
            "closed",
            "cancelled",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = on_patient(&tx, integer(&v, "patient_id")?, "referrals", id)?;
    check_revision(&item, &v)?;
    if matches!(item["status"].as_str(), Some("closed" | "cancelled")) {
        return Err(conflict("Referral has already been closed"));
    }
    let due = canonical_day(text(&v, "due_date")?)?;
    let event = json!({"status":v["status"],"note":text(&v,"note")?,"previous_due_date":item["due_date"],"due_date":due});
    item["due_date"] = json!(due);
    workflow::transition(&tx, "referrals", &mut item, event)?;
    tx.commit()?;
    Ok(Json(item))
}

// Historical documentation only. No prescribing, device control or clinical calculations.
async fn specialty(State(db): State<Db>, headers: HeaderMap, Json(mut v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "record_type",
            "service_date",
            "tooth",
            "description",
            "reference",
            "notes",
            "supersedes_id",
        ],
    )?;
    normalize(&mut v);
    choice(
        &v,
        "record_type",
        &[
            "Implant",
            "Orthodontic visit",
            "Prescription history",
            "Vital signs",
            "Prosthesis",
        ],
    )?;
    let day = past_day(&v, "service_date")?;
    let tooth = tooth(&v)?;
    if v["record_type"] == "Implant" && tooth.is_empty() {
        return Err(bad("An implant requires a tooth"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = linked(&tx, &v, "supersedes_id", "specialty_records")?
        && (prior["record_type"] != v["record_type"]
            || list(&tx, "specialty_records")?
                .iter()
                .any(|r| r["supersedes_id"] == prior["id"]))
    {
        return Err(conflict(
            "Select the latest record of the same type to correct",
        ));
    }
    let item = workflow::create(
        &tx,
        "specialty_records",
        json!({
            "patient_id":v["patient_id"],"record_type":v["record_type"],"service_date":day,"tooth":tooth,
            "description":text(&v,"description")?, "reference":text(&v,"reference")?,"notes":optional(&v,"notes")?,
            "supersedes_id":v["supersedes_id"]
        }),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
