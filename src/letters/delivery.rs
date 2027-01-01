use super::*;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/letters/check", post(check))
        .route("/api/letters/action", post(update))
}
pub(super) fn finished(c: &Connection) -> ApiResult<BTreeSet<i64>> {
    list(c, EVENT)?
        .iter()
        .map(|v| integer(v, "letter_id"))
        .collect()
}
pub(super) fn selected(c: &Connection, v: &Value, check_delivery: bool) -> ApiResult<Vec<Value>> {
    let closed = finished(c)?;
    let ids = v["letter_ids"]
        .as_array()
        .filter(|r| !r.is_empty() && r.len() <= 50)
        .ok_or_else(|| bad("Select 1–50 prepared letters."))?;
    let mut seen = BTreeSet::new();
    let mut batch = None;
    let mut rows = Vec::new();
    for value in ids {
        let id = value
            .as_i64()
            .filter(|id| seen.insert(*id))
            .ok_or_else(|| bad("Select each letter once."))?;
        let item = record(c, LETTER, id)?;
        if closed.contains(&id) {
            return Err(conflict(
                "A letter has already been delivered or withdrawn.",
            ));
        }
        let k = integer(&item, "batch_id")?;
        if batch.is_some_and(|prior| prior != k) {
            return Err(bad("Choose letters from one batch."));
        }
        batch = Some(k);
        rows.push(item);
    }
    if check_delivery {
        let ctx = merge::Context::load(c)?;
        for row in &rows {
            let original = &row["copy"];
            let patient = record(c, "patients", integer(row, "patient_id")?)?;
            let mut copy = ctx.copy(
                &patient,
                &row["draft"],
                &original["author"],
                date(original, "issued")?,
            )?;
            copy["digest"] = original["digest"].clone();
            if &copy != original {
                return Err(conflict(
                    "The destination, patient, appointment or practice information has changed. Withdraw the old copy and prepare another.",
                ));
            }
        }
    }
    Ok(rows)
}
async fn check(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["letter_ids"])?;
    let c = lock(&db)?;
    let data = selected(&c, &v, true)?;
    for r in &data {
        audit(&c, "preview_prepared_letter", LETTER, integer(r, "id")?)?;
    }
    Ok(Json(
        json!({"copies":data.iter().map(|r|&r["copy"]).collect::<Vec<_>>()}),
    ))
}
async fn update(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["letter_ids", "action", "note", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, earlier) = signed_attempt(&tx, RELEASE, &v)?;
    if let Some(out) = earlier {
        return Ok(Json(out));
    }
    choice(&v, "action", &["delivered", "void"])?;
    let sending = v["action"] == "delivered";
    let note = value(&v, "note", 500, true)?;
    let items = selected(&tx, &v, sending)?;
    let release = create(
        &tx,
        RELEASE,
        json!({"request_id":v["request_id"],"fingerprint":fp,"count":items.len(),"action":v["action"]}),
    )?;
    for item in items {
        let pid = &item["patient_id"];
        let copy = &item["copy"];
        let communication = if sending {
            let channel = if copy["method"] == "hand" {
                "in_person"
            } else {
                "letter"
            };
            let entry = create(
                &tx,
                "communications",
                json!({"patient_id":pid,"direction":"outbound","channel":channel,"subject":copy["subject"],"outcome":"delivered",
        "body":format!("Prepared practice correspondence #{} recorded as delivered outside Enamel.",item["id"]),"letter_id":item["id"],"delivery":"staff_recorded"}),
            )?;
            entry["id"].clone()
        } else {
            Value::Null
        };
        create(
            &tx,
            EVENT,
            json!({"patient_id":pid,"letter_id":item["id"],"release_id":release["id"],"action":v["action"],"note":note,"communication_id":communication}),
        )?;
    }
    tx.commit()?;
    Ok(Json(release))
}
