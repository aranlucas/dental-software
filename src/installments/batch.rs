//! Strict, name-free worksheet for reconciling an outside processor's results.
//! The original file is never stored. Matching a row cannot initiate a payment.
use super::*;
const HEADERS: [&str; 10] = [
    "plan_id",
    "installment",
    "match_key",
    "method",
    "due_date",
    "amount_cents",
    "received_on",
    "outcome",
    "reason",
    "reference",
];
const LIMIT: usize = 50;
fn selected<'a>(v: &'a Value, k: &str) -> ApiResult<&'a Vec<Value>> {
    v[k].as_array()
        .filter(|r| (1..=LIMIT).contains(&r.len()))
        .ok_or_else(|| bad("Use one to 50 rows per worksheet."))
}
fn columns(ctx: &Context, row: &Value) -> ApiResult<Value> {
    if row["state"] != "ready" {
        return Err(conflict("Refresh the list of due installments."));
    }
    let m = current(&ctx.mandates, integer(row, "plan_id")?)
        .ok_or_else(|| conflict("Check the authorization."))?;
    // A text prefix keeps the identifier intact in a spreadsheet.
    let marker = format!("R-{}", text(row, "digest")?);
    Ok(json!([
        row["plan_id"].to_string(),
        row["number"].to_string(),
        marker,
        m["method"],
        row["due"],
        row["amount_cents"].to_string(),
        "",
        "",
        "",
        ""
    ]))
}
pub(super) async fn sheet(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["items"])?;
    let c = lock(&db)?;
    let ctx = Context::load(&c)?;
    let mut ids = BTreeSet::new();
    let mut lines = Vec::new();
    for item in selected(&v, "items")? {
        object(item, &["plan_id", "patient_id", "digest"])?;
        if !ids.insert(integer(item, "plan_id")?) {
            return Err(bad("Select each plan once."));
        }
        let (row, _) = checked(&c, item, &ctx)?;
        lines.push(columns(&ctx, &row)?);
    }
    audit(&c, "export_installment_sheet", "payment_plans", 0)?;
    Ok(Json(json!({"headers":HEADERS,"lines":lines})))
}
fn plan_id(line: &Value) -> ApiResult<i64> {
    line.get(0)
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|id| *id > 0)
        .ok_or_else(|| bad("Check the payment plan number."))
}
fn check_line(
    c: &Connection,
    ctx: &Context,
    line: &Value,
    plans: &mut BTreeSet<i64>,
    refs: &mut BTreeSet<String>,
) -> ApiResult<outcome::Prepared> {
    if !line.as_array().is_some_and(|r| {
        r.len() == HEADERS.len()
            && r.iter().all(|v| {
                v.as_str().is_some_and(|s| {
                    s.len() <= 100 && s.trim() == s && !s.chars().any(char::is_control)
                })
            })
    }) {
        return Err(bad(
            "Check the column count, cell types, lengths and spaces.",
        ));
    }
    let id = plan_id(line)?;
    if !plans.insert(id) {
        return Err(bad("One result per plan is allowed."));
    }
    let p = record(c, "payment_plans", id)?;
    let row = ctx.summary(&ctx.plans.details(c, &p)?)?;
    let original = columns(ctx, &row)?;
    if (0..6).any(|i| original[i] != line[i]) {
        return Err(conflict(
            "The worksheet or schedule changed. Download a fresh row.",
        ));
    }
    let input = json!({"plan_id":id,"patient_id":p["patient_id"],"digest":row["digest"],"amount_cents":row["amount_cents"],
    "received_on":line[6],"outcome":line[7],"reason":if line[8]==""{Value::Null}else{line[8].clone()},"reference":line[9]});
    if !refs.insert(reference_code(&input, "reference")?) {
        return Err(bad("A transaction reference occurs more than once."));
    }
    outcome::prepare(c, ctx, &input)
}
struct Batch {
    report: Value,
    ready: Vec<outcome::Prepared>,
}
fn review(c: &Connection, v: &Value) -> ApiResult<Batch> {
    object(v, &["headers", "lines"])?;
    if v["headers"] != json!(HEADERS) {
        return Err(bad("Use only the original 10 columns in worksheet order."));
    }
    let input = selected(v, "lines")?;
    let ctx = Context::load(c)?;
    let mut ready = Vec::new();
    let mut errors = Vec::new();
    let mut plans = BTreeSet::new();
    let mut refs = BTreeSet::new();
    let mut total = 0;
    let mut paid = 0;
    for (i, line) in input.iter().enumerate() {
        match check_line(c, &ctx, line, &mut plans, &mut refs) {
            Ok(result) => {
                total += integer(&result.review, "posted_cents")?;
                if result.checkout.is_some() {
                    paid += 1;
                }
                ready.push(result);
            }
            Err(e)
                if matches!(
                    e.0,
                    StatusCode::UNPROCESSABLE_ENTITY | StatusCode::CONFLICT | StatusCode::NOT_FOUND
                ) =>
            {
                errors.push(json!({"row":i+2,"message":e.1}));
            }
            Err(e) => return Err(e),
        }
    }
    // Never offer to post just the valid subset of a file with errors.
    let mut report = json!({"count":input.len(),"errors":errors});
    if errors.is_empty() {
        report["posted_cents"] = json!(total);
        report["paid"] = json!(paid);
        report["declined"] = json!(ready.len() - paid);
        report["reviews"] = json!(ready.iter().map(|x| &x.review).collect::<Vec<_>>());
        report["digest"] = json!(sha256_hex(
            &json!([v, report, auth::actor_snapshot()]).to_string()
        ));
    }
    Ok(Batch { report, ready })
}
pub(super) async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let pending = review(&c, &v)?;
    audit(&c, "review_installment_sheet", BATCH, 0)?;
    Ok(Json(pending.report))
}
pub(super) async fn apply(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["sheet", "digest", "confirm", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, BATCH, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let Batch { report, ready } = review(&tx, &v["sheet"])?;
    if report["digest"] != text(&v, "digest")? {
        return Err(conflict(
            "Review the entire worksheet again. A result or schedule has changed.",
        ));
    }
    let mut ids = Vec::new();
    let existing = list(&tx, ENTRY)?;
    for (i, mut p) in ready.into_iter().enumerate() {
        // Different plans for one patient may be paid together. Generate each
        // receipt's before/after balance after all earlier results in this batch.
        if let Some((request, quote)) = p.checkout.as_mut() {
            let next = cashier::quote(&tx, request)?;
            if next["splits"][0]["allocations"] != quote["splits"][0]["allocations"] {
                return Err(conflict("Payments cannot use the same charge twice."));
            }
            *quote = next;
        }
        let key = format!("sheet-{fp}-{i}");
        if existing.iter().any(|r| r["request_id"] == key) {
            return Err(conflict("This result has already been recorded."));
        }
        let result = outcome::commit(&tx, p, &key, &fp)?;
        ids.push(result["id"].clone());
    }
    let saved = create(
        &tx,
        BATCH,
        json!({"status":"posted","request_id":v["request_id"],"fingerprint":fp,"result_ids":ids,
      "paid":report["paid"],"declined":report["declined"],"posted_cents":report["posted_cents"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
