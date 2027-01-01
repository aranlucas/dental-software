//! Immutable patient statement snapshots, built from the allocation-aware account.
use super::*;

pub(super) async fn create(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    let patient_id = integer(&v, "patient_id")?;
    let as_of = if v.get("as_of").is_some() {
        date(&v, "as_of")?
    } else {
        Local::now().date_naive()
    };
    if as_of > Local::now().date_naive() {
        return Err(bad("Statement date cannot be in the future"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let statement = capture(&tx, patient_id, as_of)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(statement)))
}

pub(super) fn capture(tx: &Connection, patient_id: i64, as_of: NaiveDate) -> ApiResult<Value> {
    cycles::individual(tx, patient_id, as_of)?;
    let patient = record(tx, "patients", patient_id)?;
    if list(tx, "collection_events")?
        .iter()
        .rfind(|e| e["patient_id"] == patient_id)
        .is_some_and(|e| e["hold"] == true)
    {
        return Err(conflict(
            "This account is on statement hold. Review the hold in Collections first.",
        ));
    }
    let mut recipient = json!({});
    for field in [
        "name",
        "address",
        "address2",
        "city",
        "region",
        "postal_code",
    ] {
        recipient[field] = patient[field].clone();
    }
    let summary = accounts::summary(tx, patient_id, as_of)?;
    let statement = insert(
        tx,
        "statements",
        json!({"patient_id":patient_id,"as_of":as_of.to_string(),"recipient":recipient,"account":summary,"status":"saved"}),
    )?;
    Ok(statement)
}

pub(super) fn validate(v: &Value) -> ApiResult<()> {
    date(v, "as_of")?;
    if !v["account"].is_object() || !v["recipient"].is_object() {
        return Err(bad("Statement requires an account and recipient snapshot"));
    }
    choice(v, "status", &["saved"])
}
