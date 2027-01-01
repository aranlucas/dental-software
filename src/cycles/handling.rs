//! Printing and outside handoff require a fresh recipient and financial check.
use super::*;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/cycles/check", post(check))
        .route("/api/cycles/record", post(record_event))
}
pub(super) fn withdrawn(c: &Connection) -> ApiResult<BTreeSet<i64>> {
    list(c, EVENT)?
        .iter()
        .filter(|r| r["status"] == "withdrawn")
        .map(|r| integer(r, "copy_id"))
        .collect()
}
pub(super) fn covered(v: &Value) -> ApiResult<BTreeSet<i64>> {
    let mut ids = BTreeSet::from([integer(v, "patient_id")?]);
    for id in v["member_ids"].as_array().into_iter().flatten() {
        ids.insert(
            id.as_i64()
                .ok_or_else(|| bad("Check the saved household."))?,
        );
    }
    Ok(ids)
}
pub(crate) fn individual(c: &Connection, pid: i64, as_of: NaiveDate) -> ApiResult<()> {
    let stopped = withdrawn(c)?;
    for copy in list(c, COPY)? {
        if copy["as_of"] == as_of.to_string()
            && !stopped.contains(&integer(&copy, "id")?)
            && covered(&copy)?.contains(&pid)
        {
            return Err(conflict(
                "A family statement already covers this account on that date. Review its history first.",
            ));
        }
    }
    Ok(())
}
fn validate(c: &Connection, book: &Book, v: &Value, action: &str) -> ApiResult<Vec<Value>> {
    let items = v["items"]
        .as_array()
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or_else(|| bad("Select one to fifty statements."))?;
    let mut latest = BTreeMap::new();
    for e in list(c, EVENT)? {
        latest.insert(integer(&e, "copy_id")?, e);
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let office = documents::stationery(c)?;
    for item in items {
        object(item, &["copy_id", "last_id"])?;
        let id = integer(item, "copy_id")?;
        if !seen.insert(id) {
            return Err(bad("Select each copy once."));
        }
        let copy = record(c, COPY, id)?;
        let old = latest.get(&id).unwrap_or(&Value::Null);
        if item["last_id"] != old["id"]
            || matches!(old["status"].as_str(), Some("withdrawn" | "delivered"))
        {
            return Err(conflict(
                "A statement was already handled. Review the latest status.",
            ));
        }
        if action != "withdrawn" {
            if action == "printed" && old["status"] == "printed" {
                return Err(conflict("Printing was already recorded."));
            }
            let head = integer(&copy, "patient_id")?;
            let r = book.row(head)?;
            if !matches!(r["status"].as_str(), Some("ready" | "later"))
                || book.evidence(&r)? != copy["evidence"]
                || copy["notice_rule_id"] != r["notice"]["rule_id"]
                || covered(&copy)?
                    .iter()
                    .any(|pid| book.latest_family.get(pid) != Some(&id))
                || copy["snapshot"]["office"] != office
                || copy["digest"] != sha256_hex(&copy["snapshot"].to_string())
            {
                return Err(conflict(
                    "The household, account, contact permissions, reminder or statement changed. Withdraw this copy and review a fresh cycle.",
                ));
            }
        }
        out.push(copy);
    }
    Ok(out)
}
async fn check(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["items"])?;
    let c = lock(&db)?;
    let book = Book::load(&c, Local::now().date_naive())?;
    let docs = validate(&c, &book, &v, "preview")?;
    let mut snapshots = Vec::new();
    for d in docs {
        audit(&c, "review_family_statement", COPY, integer(&d, "id")?)?;
        snapshots.push(json!({"id":d["id"],"digest":d["digest"],"snapshot":d["snapshot"]}));
    }
    Ok(Json(json!({"copies":snapshots})))
}
async fn record_event(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["items", "status", "note", "request_id", "confirm"])?;
    choice(&v, "status", &["printed", "delivered", "withdrawn"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, LOG, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let notes = text(&v, "note")?;
    if notes.chars().count() > 500 {
        return Err(bad("Use a handling note of up to 500 characters."));
    }
    let book = Book::load(&tx, Local::now().date_naive())?;
    let docs = validate(&tx, &book, &v, text(&v, "status")?)?;
    let change = create(
        &tx,
        LOG,
        json!({"items":v["items"],"status":v["status"],"note":notes,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    for copy in docs {
        create(
            &tx,
            EVENT,
            json!({"patient_id":copy["patient_id"],"copy_id":copy["id"],"batch_id":copy["batch_id"],"change_id":change["id"],"status":v["status"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(change))
}
