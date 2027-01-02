//! Nonposting office projections. The chosen order determines how much of
//! the remaining deductible and annual maximum each service can consume.
use super::*;
mod joint;
pub(crate) const QUOTE: &str = "office_projections";
pub(crate) const WITHDRAW: &str = "projection_withdrawals";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(joint::routes())
        .route(
            "/projections.js",
            asset(
                "text/javascript",
                include_str!("../../static/projections.js"),
            ),
        )
        .route("/api/benefits/estimate", post(preview))
        .route("/api/benefits/release", post(release))
        .route("/api/benefits/copy", post(copy))
        .route("/api/benefits/withdraw", post(withdraw))
}
pub(crate) fn needs_review(b: &Value, include: bool) -> ApiResult<bool> {
    Ok(b["review_external"].is_number()
        || b["categories"].as_array().into_iter().flatten().any(|x| {
            x["unknown"].as_i64().is_some_and(|n| n > 0)
                || include && x["unpriced"].as_i64().is_some_and(|n| n > 0)
        })
        || integer(b, "unknown_deductibles")? > 0
        || integer(b, "review_claims")? > 0
        || integer(b, "earlier_period_entries")? > 0
        || b["different_subscriber"] == true
        || include && integer(b, "unpriced_claims")? > 0)
}
fn calculate(c: &Connection, h: &balance::History, q: &Value) -> ApiResult<Value> {
    if q.get("coordination").is_some() {
        return joint::calculate(c, h, q);
    }
    object(
        q,
        &[
            "patient_id",
            "enrollment_id",
            "service_date",
            "procedure_ids",
            "include_pending",
            "digest",
        ],
    )?;
    let pid = integer(q, "patient_id")?;
    let e = on_patient(c, pid, "enrollments", integer(q, "enrollment_id")?)?;
    let date = date(q, "service_date")?;
    let b = h.summary(c, &e, date)?;
    if b["digest"] != q["digest"] {
        return Err(conflict(
            "Coverage or usage changed. Refresh the benefit balance.",
        ));
    }
    project(c, q, &b, None)
}
// Both paths supply a server-built balance from the same coverage review.
// Read each enrollment's prior claims and outside usage once per estimate.
fn project(
    c: &Connection,
    q: &Value,
    b: &Value,
    coordination: Option<&coordination::Context>,
) -> ApiResult<Value> {
    let pid = integer(b, "patient_id")?;
    let eid = integer(b, "enrollment_id")?;
    let date = date(b, "service_date")?;
    let include = q["include_pending"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to reserve estimated payments."))?;
    let remaining = integer(
        b,
        if include {
            "available_cents"
        } else {
            "remaining_cents"
        },
    )?;
    let deductible = integer(
        b,
        if include {
            "projected_unmet_cents"
        } else {
            "unmet_cents"
        },
    )?;
    let plan = record(c, "insurance_plans", integer(b, "plan_id")?)?;
    let request = json!({"patient_id":pid,"enrollment_id":eid,"expected_plan":plan,"procedure_ids":q["procedure_ids"],
        "annual_used_cents":integer(&plan,"annual_max_cents")?-remaining,
        "deductible_met_cents":integer(&plan,"deductible_cents")?-deductible,"service_date":date});
    let result = insurance::planned(c, &request, include, b, coordination)?;
    let mut lines = Vec::new();
    for mut l in result["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing procedure lines."))?
        .iter()
        .cloned()
    {
        let p = on_patient(c, pid, "procedures", integer(&l, "procedure_id")?)?;
        l["surfaces"] = p["surfaces"].clone();
        lines.push(l);
    }
    if discounts::has_discount(c, &lines)? {
        return Err(conflict(
            "Resolve the approved self-pay discount before projecting insurance.",
        ));
    }
    let unresolved = needs_review(b, include)?
        || lines.iter().any(|l| {
            l["limits"]["review_needed"] == true
                || l["allowed_fee"]["substitution"]["outcome"] == "missing"
                || l["contract"]["review_needed"] == true
        });
    let verified = insurance_verification::snapshot(c, "eligibility", eid)?;
    let mut report = json!({"patient_id":pid,"patient_name":b["patient_name"],"enrollment_id":q["enrollment_id"],"service_date":date,
       "carrier":b["carrier"],"plan_name":b["plan_name"],"plan_id":b["plan_id"],"include_pending":include,"review_needed":unresolved,
       "from":b["from"],"through":b["through"],"available_cents":remaining,"unmet_cents":deductible,
       "remaining_cents":result["remaining_annual_cents"],"remaining_deductible_cents":result["remaining_deductible_cents"],
       "lines":lines,"totals":result["totals"]});
    report["digest"] = json!(sha256_hex(&json!([q, verified, &report]).to_string()));
    Ok(report)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(q): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let out = calculate(&c, &balance::History::load(&c)?, &q)?;
    audit(
        &c,
        "calculate_office_estimate",
        "enrollments",
        integer(&q, "enrollment_id")?,
    )?;
    Ok(Json(out))
}
async fn release(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["query", "digest", "expires", "confirm", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, QUOTE, &v)?;
    if let Some(item) = old {
        return Ok(Json(item));
    }
    let q = &v["query"];
    let r = calculate(&tx, &balance::History::load(&tx)?, q)?;
    if r["digest"] != v["digest"] {
        return Err(conflict(
            "These terms or selected services changed. Recalculate the projection.",
        ));
    }
    if r["review_needed"] == true {
        return Err(conflict(
            "Review benefit history, alternate prices and the contract fee schedule before offering this projection.",
        ));
    }
    let expires = date(&v, "expires")?;
    let today = Local::now().date_naive();
    if expires < today || expires > date(&r, "service_date")? {
        return Err(bad(
            "Use a review date from today through the planned service date.",
        ));
    }
    let out = create(
        &tx,
        QUOTE,
        json!({"patient_id":q["patient_id"],"enrollment_id":q["enrollment_id"],"plan_id":r["plan_id"],
       "issued_on":today,"expires":expires,"query":q,"report":r,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
async fn withdraw(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "projection_id",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, WITHDRAW, &v)?;
    if let Some(item) = old {
        return Ok(Json(item));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "projection_id")?;
    on_patient(&tx, pid, QUOTE, id)?;
    if list(&tx, WITHDRAW)?
        .iter()
        .any(|x| x["projection_id"] == id)
    {
        return Err(conflict("This projection is already withdrawn."));
    }
    let out = create(
        &tx,
        WITHDRAW,
        json!({"patient_id":pid,"projection_id":id,"reason":text(&v,"reason")?,
        "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
async fn copy(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["projection_id", "patient_id", "digest"])?;
    let c = lock(&db)?;
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "projection_id")?;
    let item = on_patient(&c, pid, QUOTE, id)?;
    if item["report"]["digest"] != v["digest"]
        || list(&c, WITHDRAW)?.iter().any(|x| x["projection_id"] == id)
        || !fresh(&c, &balance::History::load(&c)?, &item)?
    {
        return Err(conflict(
            "This projection is no longer current. Review the balance and calculate a new projection.",
        ));
    }
    let mut out = clean(&item);
    for k in ["id", "patient_id", "revision"] {
        out.as_object_mut().unwrap().remove(k);
    }
    for line in out["lines"].as_array_mut().unwrap() {
        line.as_object_mut().unwrap().remove("procedure_id");
    }
    out["patient_name"] = item["report"]["patient_name"].clone();
    out["fee_cents"] = item["report"]["totals"]["fee_cents"].clone();
    audit(&c, "print_office_estimate", QUOTE, id)?;
    Ok(Json(out))
}
fn clean(item: &Value) -> Value {
    let r = &item["report"];
    let lines=r["lines"].as_array().into_iter().flatten().map(|l|json!({
        "procedure_id":l["procedure_id"],"code":l["code"],"fee_cents":l["fee_cents"],"description":l["description"],
        "tooth":l["tooth"],"surfaces":l["surfaces"],"benefit_cents":l["insurance_cents"],"reduction_cents":l["contract"]["reduction_cents"].as_i64().unwrap_or(0),
        "patient_cents":l["patient_cents"],"deductible_cents":l["deductible_cents"],"decision":"projected"
    })).collect::<Vec<_>>();
    let t = &r["totals"];
    let mut copy = json!({"id":item["id"],"revision":item["revision"],"patient_id":item["patient_id"],"source":"office","carrier":r["carrier"],
        "plan_name":r["plan_name"],"received_on":item["issued_on"],"expires":item["expires"],"service_date":r["service_date"],"include_pending":r["include_pending"],
        "lines":lines,"benefit_cents":t["insurance_cents"],"reduction_cents":t["reduction_cents"].as_i64().unwrap_or(0),"patient_cents":t["patient_cents"],"deductible_cents":t["deductible_cents"]});
    if let Some(parts) = r["plans"].as_array() {
        copy["plans"]=json!(parts.iter().map(|x|json!({"carrier":x["carrier"],"name":x["plan_name"],"benefit_cents":x["totals"]["insurance_cents"],"deductible_cents":x["totals"]["deductible_cents"]})).collect::<Vec<_>>());
    }
    copy
}
fn fresh(c: &Connection, h: &balance::History, r: &Value) -> ApiResult<bool> {
    if date(r, "expires")? < Local::now().date_naive() {
        return Ok(false);
    }
    match calculate(c, h, &r["query"]) {
        Ok(live) => Ok(live == r["report"]),
        Err(e)
            if matches!(
                e.0,
                StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY | StatusCode::NOT_FOUND
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}
pub(crate) fn offers(c: &Connection, out: &mut Vec<Value>) -> ApiResult<()> {
    let entries = list(c, QUOTE)?;
    if entries.is_empty() {
        return Ok(());
    }
    let excluded = list(c, WITHDRAW)?
        .iter()
        .map(|x| integer(x, "projection_id"))
        .collect::<ApiResult<std::collections::BTreeSet<_>>>()?;
    let h = balance::History::load(c)?;
    for item in entries {
        if !excluded.contains(&integer(&item, "id")?) && fresh(c, &h, &item)? {
            out.push(clean(&item));
        }
    }
    Ok(())
}
pub(crate) fn resolve(c: &Connection, pid: i64, q: &Value, option: &Value) -> ApiResult<Value> {
    let id = integer(q, "id")?;
    let item = on_patient(c, pid, QUOTE, id)?;
    workflow::check_revision(&item, q)?;
    if list(c, WITHDRAW)?.iter().any(|x| x["projection_id"] == id)
        || !fresh(c, &balance::History::load(c)?, &item)?
    {
        return Err(conflict(
            "The office projection is no longer current. Review the benefit balance.",
        ));
    }
    let mut offer = clean(&item);
    let lines = option["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing option services."))?;
    let source = offer["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing projection services."))?;
    if lines.len() != source.len() {
        return Err(conflict(
            "Use every service from the projection to preserve the quoted totals.",
        ));
    }
    let mut last_phase = 1;
    for projected in source {
        let matched = lines
            .iter()
            .find(|l| l["procedure_id"] == projected["procedure_id"])
            .ok_or_else(|| conflict("The projection must include exactly these services."))?;
        let phase = integer(matched, "phase")?;
        if phase < last_phase {
            return Err(conflict(
                "Calculate the services in the order of the proposed phases.",
            ));
        }
        last_phase = phase;
    }
    let mut sorted = Vec::new();
    for row in lines {
        let cost = source
            .iter()
            .find(|l| {
                [
                    "procedure_id",
                    "code",
                    "description",
                    "fee_cents",
                    "tooth",
                    "surfaces",
                ]
                .iter()
                .all(|k| l[*k] == row[*k])
            })
            .ok_or_else(|| conflict("Check the services and fees in the office projection."))?;
        sorted.push(cost.clone());
    }
    offer["lines"] = json!(sorted);
    Ok(offer)
}
