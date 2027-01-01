//! Non-financial pre-treatment estimates are separate from requests for approval.
//! Keep the planned fees, benefit estimates and subsequent charges independent.
use super::*;
use workflow::{check_revision, object, on_patient, optional, past_day, transition};

pub(super) const REQUEST: &str = "predeterminations";
pub(super) const RECORDS: &[&str] = &[REQUEST, "estimate_pricing"];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/predet.js",
            asset("text/javascript", include_str!("../static/predet.js")),
        )
        .route(
            "/predet.css",
            asset("text/css", include_str!("../static/predet.css")),
        )
        .route("/api/predet/request", post(request))
        .route("/api/predet/{id}/status", post(update))
}

pub(super) fn current_coverage(c: &Connection, request: &Value) -> ApiResult<Value> {
    let enrollment = on_patient(
        c,
        integer(request, "patient_id")?,
        "enrollments",
        integer(request, "enrollment_id")?,
    )?;
    if !finance::coverage_contains(&enrollment, date(request, "service_date")?)?
        || [
            "subscriber_id",
            "subscriber_name",
            "plan_id",
            "relationship",
            "priority",
        ]
        .iter()
        .any(|key| enrollment[*key] != request[*key])
    {
        return Err(conflict(
            "Coverage changed. Withdraw and replace this estimate request.",
        ));
    }
    let plan = record(c, "insurance_plans", integer(request, "plan_id")?)?;
    if plan["carrier"] != request["carrier"]
        || plan["plan_name"] != request["plan_name"]
        || plan["is_medical"] == true
    {
        return Err(conflict(
            "The dental plan changed. Review the original request.",
        ));
    }
    Ok(enrollment)
}
pub(super) fn before_send(c: &Connection, r: &Value) -> ApiResult<()> {
    current_coverage(c, r)?;
    if date(r, "service_date")? < Local::now().date_naive() {
        return Err(conflict(
            "Replace this request with a current proposed date.",
        ));
    }
    let (lines, total) = finance::selected_lines(c, r, &["planned", "proposed", "accepted"])?;
    if r["lines"].as_array() != Some(&lines) || r["total_cents"] != total {
        return Err(conflict(
            "Treatment or fees changed. Withdraw and replace this request.",
        ));
    }
    for a in r["attachments"].as_array().into_iter().flatten() {
        let doc = on_patient(
            c,
            integer(r, "patient_id")?,
            "documents",
            integer(a, "document_id")?,
        )?;
        if a["revision"] != doc["revision"] {
            return Err(conflict(
                "A document has changed. Review the original request.",
            ));
        }
    }
    Ok(())
}
fn short_reference(v: &Value) -> ApiResult<&str> {
    let r = text(v, "reference")?;
    if r.chars().count() > 80 || r.chars().any(char::is_control) {
        return Err(bad("Enter a reference of up to 80 characters on one line."));
    }
    Ok(r)
}
async fn request(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "enrollment_id",
            "procedure_ids",
            "expected_lines",
            "service_date",
            "follow_up",
            "narrative",
            "document_ids",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, REQUEST, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let e = on_patient(&tx, pid, "enrollments", integer(&v, "enrollment_id")?)?;
    let service = revenue::validate_dates(&v, "service_date")?;
    let due = revenue::validate_dates(&v, "follow_up")?;
    let plan = record(&tx, "insurance_plans", integer(&e, "plan_id")?)?;
    if plan["is_medical"] == true || !finance::coverage_contains(&e, service)? {
        return Err(bad("Select dental coverage effective on the planned date."));
    }
    let (lines, total) = finance::selected_lines(&tx, &v, &["planned", "proposed", "accepted"])?;
    if v["expected_lines"].as_array() != Some(&lines) {
        return Err(conflict("Review current treatment and fees before saving."));
    }
    if total == 0 {
        return Err(bad("Include at least one service with a fee."));
    }
    for r in list(&tx, REQUEST)? {
        if r["patient_id"] == pid
            && r["enrollment_id"] == e["id"]
            && matches!(r["status"].as_str(), Some("draft" | "sent" | "information"))
            && lines.iter().any(|l| {
                r["procedure_ids"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&l["procedure_id"]))
            })
        {
            return Err(conflict(
                "A service is on an open estimate request for this coverage.",
            ));
        }
    }
    let patient = record(&tx, "patients", pid)?;
    let item = workflow::create(
        &tx,
        REQUEST,
        json!({
            "patient_id":pid,"name":patient["name"],"dob":patient["dob"],"plan_id":plan["id"],"carrier":plan["carrier"],"plan_name":plan["plan_name"],
            "enrollment_id":e["id"],"subscriber_id":e["subscriber_id"],"subscriber_name":e["subscriber_name"],"relationship":e["relationship"],"priority":e["priority"],
            "procedure_ids":v["procedure_ids"],"lines":lines,"total_cents":total,"service_date":service,"follow_up":due,
            "narrative":text(&v,"narrative")?,"attachments":revenue::attachments(&tx,pid,&v)?,
            "status":"draft","events":[],"request_id":v["request_id"],"fingerprint":fingerprint
        }),
    )?;
    tx.commit()?;
    Ok(Json(item))
}

pub(super) fn response(r: &Value, v: &Value) -> ApiResult<Value> {
    let received = past_day(v, "received_on")?;
    let effective = canonical_day(text(v, "effective")?)?;
    let expires = canonical_day(text(v, "expires")?)?;
    if expires < effective || received < date(r, "sent_on")? {
        return Err(bad("Check the response date and validity period."));
    }
    let original = r["lines"]
        .as_array()
        .ok_or_else(|| bad("Review the request"))?;
    let lines = v["lines"]
        .as_array()
        .filter(|a| a.len() == original.len())
        .ok_or_else(|| bad("Enter the result for every requested service"))?;
    let mut results = vec![];
    let (mut payments, mut reductions, mut deductible) = (0, 0, 0);
    for (l, o) in lines.iter().zip(original) {
        object(
            l,
            &[
                "procedure_id",
                "decision",
                "benefit_cents",
                "reduction_cents",
                "deductible_cents",
                "message",
            ],
        )?;
        if l["procedure_id"] != o["procedure_id"] {
            return Err(bad("Keep each response with the matching treatment."));
        }
        choice(l, "decision", &["covered", "excluded", "alternative"])?;
        let fee = integer(o, "fee_cents")?;
        let benefit = integer(l, "benefit_cents")?;
        let reduction = integer(l, "reduction_cents")?;
        let ded = integer(l, "deductible_cents")?;
        let message = optional(l, "message")?;
        if !(0..=fee).contains(&benefit)
            || !(0..=fee - benefit).contains(&reduction)
            || !(0..=fee - benefit - reduction).contains(&ded)
            || (l["decision"] == "excluded" && (benefit != 0 || ded != 0))
        {
            return Err(bad(
                "Check benefit, estimated reduction and deductible against the procedure fee. Excluded services have no benefit or deductible.",
            ));
        }
        if l["decision"] != "covered" && message.is_empty() {
            return Err(bad("Explain an exclusion or alternate benefit."));
        }
        payments += benefit;
        reductions += reduction;
        deductible += ded;
        results.push(json!({"procedure_id":o["procedure_id"],"decision":l["decision"],"message":message,
            "benefit_cents":benefit,"reduction_cents":reduction,"deductible_cents":ded,"patient_cents":fee-benefit-reduction}));
    }
    Ok(
        json!({"received_on":received,"effective":effective,"expires":expires,"reference":short_reference(v)?,
       "lines":results,"benefit_cents":payments,"reduction_cents":reductions,"deductible_cents":deductible,"patient_cents":integer(r,"total_cents")?-payments-reductions}),
    )
}
async fn update(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if v["confirm"] != true {
        return Err(bad("Check the details before recording this change."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let mut r = on_patient(&tx, pid, REQUEST, id)?;
    check_revision(&r, &v)?;
    if exchange::reserved_estimate(&tx, id)? {
        return Err(conflict(
            "This estimate has a prepared file. Record the file handoff or retire it before another change.",
        ));
    }
    let status = text(&v, "status")?;
    let mut keys = vec![
        "patient_id",
        "revision",
        "status",
        "note",
        "confirm",
        "document_ids",
    ];
    let mut event = json!({"status":status,"note":text(&v,"note")?,"attachments":revenue::attachments(&tx,pid,&v)?});
    match (text(&r, "status")?, status) {
        ("draft" | "information", "sent") => {
            keys.extend(["reference", "sent_on", "follow_up"]);
            before_send(&tx, &r)?;
            let when = past_day(&v, "sent_on")?;
            if r["sent_on"].is_string() && when < date(&r, "sent_on")? {
                return Err(bad("Check the date of the previous submission."));
            }
            event["reference"] = json!(short_reference(&v)?);
            event["follow_up"] = json!(revenue::validate_dates(&v, "follow_up")?);
            r["sent_on"] = json!(when);
            event["sent_on"] = r["sent_on"].clone();
            r["follow_up"] = event["follow_up"].clone();
        }
        ("sent" | "information", "information") => {
            keys.push("follow_up");
            event["follow_up"] = json!(revenue::validate_dates(&v, "follow_up")?);
            r["follow_up"] = event["follow_up"].clone();
        }
        ("sent" | "information" | "quoted", "quoted") => {
            keys.extend(["reference", "received_on", "effective", "expires", "lines"]);
            current_coverage(&tx, &r)?;
            let estimate = response(&r, &v)?;
            if r["status"] == "quoted"
                && date(&estimate, "received_on")? < date(&r["estimate"], "received_on")?
            {
                return Err(bad(
                    "An amended response cannot precede the previous response.",
                ));
            }
            event["estimate"] = estimate.clone();
            r["estimate"] = estimate;
            r["follow_up"] = Value::Null;
        }
        ("draft" | "sent" | "information" | "quoted", "withdrawn") => {
            r["follow_up"] = Value::Null;
        }
        _ => {
            return Err(conflict(
                "This request is closed or the change is unavailable.",
            ));
        }
    }
    object(&v, &keys)?;
    transition(&tx, REQUEST, &mut r, event)?;
    tx.commit()?;
    Ok(Json(r))
}

/// A later claim may have several relevant estimates. Preserve every distinct
/// reference. Never substitute a benefit estimate for clinical authorization.
pub(super) fn matching(
    c: &Connection,
    enrollment: &Value,
    service: NaiveDate,
    lines: &[Value],
) -> ApiResult<Vec<Value>> {
    let mut found = vec![];
    for r in list(c, REQUEST)? {
        let q = &r["estimate"];
        if r["status"] != "quoted"
            || r["enrollment_id"] != enrollment["id"]
            || [
                "patient_id",
                "subscriber_id",
                "subscriber_name",
                "relationship",
                "priority",
                "plan_id",
            ]
            .iter()
            .any(|key| r[*key] != enrollment[*key])
            || date(q, "effective")? > service
            || date(q, "expires")? < service
        {
            continue;
        }
        let relevant = lines
            .iter()
            .filter(|l| r["lines"].as_array().is_some_and(|a| a.contains(l)))
            .map(|l| &l["procedure_id"])
            .collect::<Vec<_>>();
        if !relevant.is_empty() {
            found.push(json!({"id":r["id"],"revision":r["revision"],"reference":q["reference"],"expires":q["expires"],"procedure_ids":relevant}));
        }
    }
    Ok(found)
}
