//! Ask a personally responsible patient about one balance or visit deposit.
//! A patient response is a report, never an instruction to post money.
use super::*;
use workflow::{check_revision, create, object, on_patient, signed_attempt, transition};
mod reconcile;
pub(super) const KIND: &str = "payment_requests";
pub(super) const RESULT: &str = "payment_matches";
pub(super) const RECORDS: &[&str] = &[KIND, RESULT];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/payment_requests.js",
            asset(
                "text/javascript",
                include_str!("../static/payment_requests.js"),
            ),
        )
        .route(
            "/payment_requests.css",
            asset("text/css", include_str!("../static/payment_requests.css")),
        )
        .route("/api/payment-requests/preview", post(preview))
        .route("/api/payment-requests/create", post(add))
        .route("/api/payment-requests/withdraw", post(withdraw))
        .route("/api/payment-requests/match", post(reconcile::preview))
        .route("/api/payment-requests/post", post(reconcile::post_result))
}
fn personal(c: &Connection, pid: i64) -> ApiResult<String> {
    let patient = record(c, "patients", pid)?;
    if patient["guarantor_id"].as_i64().unwrap_or(pid) != pid {
        return Err(conflict(
            "Only a personally responsible patient can receive this request.",
        ));
    }
    portal::billing::identity(c, &patient)
}
fn charges(account: &Value, amount: i64) -> ApiResult<Vec<Value>> {
    if account["has_credit"] == true || amount > integer(account, "available_cents")? {
        return Err(conflict(
            "Review the current balance, any unapplied credit and installment plans first.",
        ));
    }
    let mut open = account["charges"]
        .as_array()
        .ok_or_else(|| bad("Missing available charges."))?
        .iter()
        .collect::<Vec<_>>();
    open.sort_by_key(|x| (x["service_date"].as_str(), x["id"].as_i64()));
    let mut remaining = amount;
    let mut split = vec![];
    for charge in open {
        if remaining == 0 {
            break;
        }
        let part = remaining.min(integer(charge, "outstanding_cents")?);
        split.push(json!({"charge_id":charge["id"],"amount_cents":part}));
        remaining -= part;
    }
    if remaining > 0 || split.len() > 500 {
        return Err(conflict("Review the individual charges on this account."));
    }
    Ok(split)
}
fn prepare(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "patient_id",
            "purpose",
            "amount_cents",
            "expires_on",
            "appointment_id",
        ],
    )?;
    let pid = integer(v, "patient_id")?;
    let identity = personal(c, pid)?;
    let amount = cashier::positive(v, "amount_cents")?;
    choice(v, "purpose", &["balance", "deposit"])?;
    let through = canonical_day(text(v, "expires_on")?)?;
    let today = Local::now().date_naive();
    if through < today || through > today + chrono::Duration::days(30) {
        return Err(conflict("Choose an expiry today or within 30 days."));
    }
    let mut snapshot = json!({"identity":identity,"patient_id":pid,"amount_cents":amount,"purpose":v["purpose"],"expires_on":through});
    if v["purpose"] == "deposit" {
        let a = on_patient(c, pid, "appointments", integer(v, "appointment_id")?)?;
        let start = timestamp(&a, "start")?;
        if a["status"] != "scheduled"
            || !a["arrived_at"].is_null()
            || start <= Local::now().naive_local()
            || through > start.date()
        {
            return Err(conflict(
                "Choose a future scheduled visit. Expire the request by the visit date.",
            ));
        }
        if list(c, RESULT)?
            .iter()
            .any(|r| r["appointment_id"] == a["id"])
        {
            return Err(conflict(
                "A deposit is already recorded for this visit. Review the payment and any refunds.",
            ));
        }
        snapshot["appointment_id"] = a["id"].clone();
        snapshot["start"] = a["start"].clone();
        snapshot["end"] = a["end"].clone();
        snapshot["allocations"] = json!([]);
    } else {
        if !v["appointment_id"].is_null() {
            return Err(bad("Only a visit deposit can specify an appointment."));
        }
        snapshot["allocations"] = json!(charges(&financing::balances(c, pid)?, amount)?);
    }
    // Any new financial posting requires a fresh check before another collection.
    snapshot["latest_entry"] = list(c, "ledger")?
        .iter()
        .rev()
        .find(|r| r["patient_id"] == pid)
        .map(|r| r["id"].clone())
        .unwrap_or_default();
    Ok(snapshot)
}
fn format_preview(s: &Value) -> Value {
    json!({"amount_cents":s["amount_cents"],"start":s["start"],"purpose":s["purpose"],"expires_on":s["expires_on"],"allocations":s["allocations"],"digest":sha256_hex(&s.to_string())})
}
fn available(c: &Connection, v: &Value) -> ApiResult<Value> {
    let s = prepare(c, v)?;
    if list(c, KIND)?.iter().any(|r| {
        r["patient_id"] == v["patient_id"]
            && matches!(r["status"].as_str(), Some("offered" | "reported" | "help"))
    }) {
        return Err(conflict(
            "Finish or withdraw the existing request for this patient before issuing another.",
        ));
    }
    Ok(s)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let result = format_preview(&available(&c, &v)?);
    audit(
        &c,
        "preview_payment_request",
        "patients",
        integer(&v, "patient_id")?,
    )?;
    Ok(Json(result))
}
async fn add(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["selection", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, KIND, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let s = available(&tx, &v["selection"])?;
    let digest = sha256_hex(&s.to_string());
    if text(&v, "digest")? != digest {
        return Err(conflict("Review the requested amount and schedule again."));
    }
    let request = create(
        &tx,
        KIND,
        json!({"patient_id":s["patient_id"],"status":"offered","created_on":Local::now().date_naive(),"selection":v["selection"],"snapshot":s,
     "request_id":v["request_id"],"fingerprint":fp,"digest":digest,"events":[]}),
    )?;
    tx.commit()?;
    Ok(Json(request))
}
async fn withdraw(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "id", "revision", "reason", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm withdrawal."));
    }
    choice(
        &v,
        "reason",
        &[
            "replaced",
            "duplicate",
            "expired",
            "resolved",
            "unverified",
            "canceled",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut r = on_patient(&tx, integer(&v, "patient_id")?, KIND, integer(&v, "id")?)?;
    check_revision(&r, &v)?;
    if !matches!(r["status"].as_str(), Some("offered" | "reported" | "help")) {
        return Err(conflict("This request is already closed."));
    }
    transition(
        &tx,
        KIND,
        &mut r,
        json!({"status":"withdrawn","reason":v["reason"]}),
    )?;
    tx.commit()?;
    Ok(Json(r))
}
fn current(c: &Connection, r: &Value) -> ApiResult<()> {
    if r["status"] != "offered" || r["snapshot"] != prepare(c, &r["selection"])? {
        return Err(conflict(
            "The payment request changed or expired. Ask the office to check your account.",
        ));
    }
    Ok(())
}
pub(super) fn release(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    if v["payment_request_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "payment_request_id")?;
    let r = on_patient(c, pid, KIND, id)?;
    current(c, &r)?;
    audit(c, "release_payment_request", KIND, id)?;
    Ok(json!({"id":id,"revision":r["revision"],"digest":r["digest"]}))
}
fn scoped(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    let id = scope["id"]
        .as_i64()
        .ok_or_else(|| conflict("Ask the office for a fresh payment request."))?;
    let r = on_patient(c, pid, KIND, id)?;
    if r["digest"] != scope["digest"] || r["snapshot"]["identity"] != personal(c, pid)? {
        return Err(conflict(
            "Review the responsible person and account status.",
        ));
    }
    Ok(r)
}
pub(super) fn view(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    if scope.is_null() {
        return Ok(Value::Null);
    }
    let r = match scoped(c, pid, scope) {
        Ok(r) => r,
        Err(ApiError(StatusCode::CONFLICT, _)) => return Ok(Value::Null),
        Err(e) => return Err(e),
    };
    if r["status"] == "withdrawn"
        || r["status"] == "offered"
            && (r["revision"] != scope["revision"] || current(c, &r).is_err())
    {
        return Ok(Value::Null);
    }
    let s = &r["snapshot"];
    Ok(
        json!({"id":r["id"],"revision":r["revision"],"purpose":s["purpose"],"start":s["start"],"amount_cents":s["amount_cents"],"expires_on":s["expires_on"],"status":r["status"],"reported_on":r["reported_on"]}),
    )
}
pub(super) fn respond(c: &Connection, pid: i64, scope: &Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &[
            "action",
            "id",
            "revision",
            "response",
            "reported_on",
            "confirm",
        ],
    )?;
    let mut r = scoped(c, pid, scope)?;
    if r["id"] != integer(v, "id")? || r["revision"] != scope["revision"] {
        return Err(conflict("Review the current request."));
    }
    check_revision(&r, v)?;
    current(c, &r)?;
    if v["confirm"] != true {
        return Err(bad("Confirm the response."));
    }
    choice(v, "response", &["reported", "help", "declined"])?;
    if v["response"] == "reported" {
        let day = workflow::past_day(v, "reported_on")?;
        if day < date(&r, "created_on")? {
            return Err(bad("Use the date you paid, on or after the request date."));
        }
        r["reported_on"] = json!(day);
    } else if !v["reported_on"].is_null() {
        return Err(bad("Only a payment report may include a date."));
    }
    transition(
        c,
        KIND,
        &mut r,
        json!({"status":v["response"],"reported_on":v["reported_on"]}),
    )?;
    Ok(())
}
