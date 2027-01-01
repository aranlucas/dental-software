//! Manually entered product notices for a fictional practice. No manufacturer
//! feed or outbound messaging. Closing the review never releases stock.
use super::*;
use workflow::{check_revision, create, object, optional, past_day, signed_attempt};
mod trace;
const NOTICE: &str = "product_notices";
const REVIEW: &str = "notice_reviews";
pub(super) const RECORDS: &[&str] = &[NOTICE, REVIEW];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/notices.js",
            asset("text/javascript", include_str!("../static/notices.js")),
        )
        .route(
            "/notices.css",
            asset("text/css", include_str!("../static/notices.css")),
        )
        .route("/api/notices/view", get(view))
        .route("/api/notices/preview", post(preview))
        .route("/api/notices/open", post(open))
        .route("/api/notices/review", post(review))
        .route("/api/notices/status", post(status))
}

pub(super) fn blocked(c: &Connection, lot: &Value) -> ApiResult<bool> {
    Ok(list(c, NOTICE)?
        .iter()
        .any(|n| n["status"] == "open" && trace::stock(&n["scope"], lot)))
}
async fn view(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let sources = trace::Sources::load(&c)?;
    let mut items = list(&c, NOTICE)?;
    for n in &mut items {
        n["trace"] = sources.build(n)?;
        n["reviews"] = json!(
            sources
                .reviews
                .iter()
                .filter(|r| r["notice_id"] == n["id"])
                .collect::<Vec<_>>()
        );
    }
    audit(&c, "read_product_notices", NOTICE, 0)?;
    Ok(Json(json!(items)))
}
fn required_line<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    let value = text(v, k)?;
    if value.len() > 200 || value.chars().any(char::is_control) {
        return Err(bad("Use a short single line for each identifier"));
    }
    Ok(value)
}
fn codes(v: &Value, k: &str, limit: usize) -> ApiResult<Vec<String>> {
    let source = v[k]
        .as_array()
        .ok_or_else(|| bad("Supply a list of identifiers"))?;
    if source.len() > 25 {
        return Err(bad("Use at most 25 lot numbers and 25 serial numbers"));
    }
    let mut out = Vec::<String>::new();
    for s in source {
        let code = s.as_str().unwrap_or("").trim();
        if code.is_empty() || code.len() > limit || code.chars().any(char::is_control) {
            return Err(bad("Enter each lot or serial number on its own short line"));
        }
        if out.iter().any(|x| x.eq_ignore_ascii_case(code)) {
            return Err(bad("Remove duplicate lot or serial numbers"));
        }
        out.push(code.to_owned());
    }
    Ok(out)
}
fn owner(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "owner_id")?;
    team::directory(c)?
        .into_iter()
        .find(|s| s["id"] == id && (s["role"] == "admin" || s["role"] == "clinician"))
        .ok_or_else(|| bad("Choose an active clinical or administrative reviewer"))
}
fn future(v: &Value, key: &str) -> ApiResult<NaiveDate> {
    let due = canonical_day(text(v, key)?)?;
    if due < Local::now().date_naive() {
        return Err(bad("Choose today or later for follow-up"));
    }
    Ok(due)
}
fn draft(c: &Connection, v: &Value) -> ApiResult<(Value, Value)> {
    object(
        v,
        &[
            "reference",
            "issuer",
            "received",
            "details",
            "owner_id",
            "due_date",
            "item_id",
            "batches",
            "manufacturer",
            "serials",
        ],
    )?;
    let reference = required_line(v, "reference")?;
    let issuer = required_line(v, "issuer")?;
    if list(c, NOTICE)?.iter().any(|n| {
        ["reference", "issuer"].iter().all(|k| {
            n[*k]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(v[*k].as_str().unwrap_or("").trim()))
        })
    }) {
        return Err(conflict(
            "A notice with this issuer and reference already exists",
        ));
    }
    let manufacturer = optional(v, "manufacturer")?;
    if !manufacturer.is_empty() {
        required_line(v, "manufacturer")?;
    }
    let item = if v["item_id"].is_null() {
        Value::Null
    } else {
        record(c, "supply_items", integer(v, "item_id")?)?
    };
    let batches = codes(v, "batches", if item.is_null() { 200 } else { 120 })?;
    let serials = codes(v, "serials", 200)?;
    if batches.is_empty() && serials.is_empty() {
        return Err(bad("Enter a lot or serial number"));
    }
    if !item.is_null() && batches.is_empty() {
        return Err(bad("Choose lot numbers for an inventory item"));
    }
    if manufacturer.is_empty() && (item.is_null() || !serials.is_empty()) {
        return Err(bad(
            "Enter the manufacturer for device-only or serial matching",
        ));
    }
    let scope = json!({"item_id":item["id"],"sku":item["sku"],"name":item["name"],
        "batches":batches,"manufacturer":manufacturer,"serials":serials});
    let n = json!({"scope":scope,"reference":reference,"issuer":issuer,"received":past_day(v,"received")?,
        "details":text(v,"details")?,"owner":owner(c,v)?,"due_date":future(v,"due_date")?,
        "status":"open","events":[]});
    let mut trace = trace::Sources::load(c)?.build(&n)?;
    trace["digest"] = json!(sha256_hex(
        &json!([n, trace, auth::actor_snapshot()]).to_string()
    ));
    Ok((n, trace))
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let (n, trace) = draft(&c, &v)?;
    audit(&c, "preview_product_notice", NOTICE, 0)?;
    Ok(Json(json!({"notice":n,"trace":trace})))
}
fn check_digest(trace: &Value, v: &Value) -> ApiResult<()> {
    if trace["digest"] != text(v, "digest")? {
        return Err(conflict(
            "Trace or review changed. Refresh and review the affected records again.",
        ));
    }
    Ok(())
}
fn hold(c: &Connection, n: &Value, trace: &Value) -> ApiResult<()> {
    for lot in trace["holds"]
        .as_array()
        .ok_or_else(|| bad("Missing hold trace"))?
        .iter()
        .filter(|l| l["held"] != true)
    {
        create(
            c,
            "supply_holds",
            json!({"item_id":n["scope"]["item_id"],"batch":lot["batch"],
             "held":true,"reason":format!("Product notice · {} · {}",text(n,"issuer")?,text(n,"reference")?),
             "previous_id":lot["last_id"],"notice_id":n["id"]}),
        )?;
    }
    Ok(())
}
async fn open(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["notice", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, NOTICE, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let (mut n, trace) = draft(&tx, &v["notice"])?;
    check_digest(&trace, &v)?;
    n["request_id"] = v["request_id"].clone();
    n["fingerprint"] = json!(fingerprint);
    n["at_open"] = trace["groups"].clone();
    n["opening_stock"] = trace["lots"].clone();
    let saved = create(&tx, NOTICE, n)?;
    hold(&tx, &saved, &trace)?;
    tx.commit()?;
    Ok(Json(saved))
}
fn current(c: &Connection, v: &Value) -> ApiResult<(Value, Value)> {
    let n = record(c, NOTICE, integer(v, "notice_id")?)?;
    check_revision(&n, v)?;
    let trace = trace::Sources::load(c)?.build(&n)?;
    check_digest(&trace, v)?;
    Ok((n, trace))
}
async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "notice_id",
            "revision",
            "digest",
            "patient_id",
            "outcome",
            "owner_id",
            "due_date",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let (n, trace) = current(&tx, &v)?;
    if n["status"] != "open" {
        return Err(conflict("Reopen this notice before adding a review"));
    }
    let pid = integer(&v, "patient_id")?;
    let group = trace["groups"]
        .as_array()
        .and_then(|gs| gs.iter().find(|g| g["patient_id"] == pid))
        .ok_or_else(|| bad("Choose a matching chart or unassigned issue"))?;
    choice(
        &v,
        "outcome",
        &["assigned", "attempted", "callback", "resolved", "excluded"],
    )?;
    let outcome = text(&v, "outcome")?;
    if pid == 0 && matches!(outcome, "attempted" | "callback") {
        return Err(bad("Use a chart for contact history"));
    }
    let due = if matches!(outcome, "resolved" | "excluded") {
        if !optional(&v, "due_date")?.is_empty() {
            return Err(bad("Clear the due date on a final decision"));
        }
        String::new()
    } else {
        future(&v, "due_date")?.to_string()
    };
    let entry = create(
        &tx,
        REVIEW,
        json!({"notice_id":n["id"],"patient_id":pid,"outcome":outcome,
        "evidence":group["evidence"],"previous_id":group["last_id"],"note":text(&v,"note")?,"due_date":due,
        "owner":owner(&tx,&v)?,"fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(entry))
}
async fn status(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "notice_id",
            "revision",
            "digest",
            "status",
            "note",
            "owner_id",
            "due_date",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let (mut n, trace) = current(&tx, &v)?;
    choice(&v, "status", &["open", "closed"])?;
    let change = text(&v, "status")?;
    if n["status"] == change {
        return Err(conflict("This notice is already in that state"));
    }
    if change == "closed" {
        if trace["pending"] != 0 {
            return Err(conflict(
                "Resolve all matches and unassigned issues before closing",
            ));
        }
        if v.get("due_date").is_some() || v.get("owner_id").is_some() {
            return Err(bad("Reassign work only when reopening"));
        }
    } else {
        hold(&tx, &n, &trace)?;
        n["owner"] = owner(&tx, &v)?;
        n["due_date"] = json!(future(&v, "due_date")?);
    }
    let entry = create(
        &tx,
        REVIEW,
        json!({"notice_id":n["id"],"outcome":change,"note":text(&v,"note")?,
        "owner":n["owner"],"due_date":n["due_date"],"trace":trace,"fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    workflow::transition(
        &tx,
        NOTICE,
        &mut n,
        json!({"status":change,"review_id":entry["id"],"note":entry["note"]}),
    )?;
    tx.commit()?;
    Ok(Json(entry))
}
