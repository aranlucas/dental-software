//! A signed, optional second step for reviewed test 271 responses.
//! The import, eligibility decision and publication are separate events.
use super::*;
use chrono::Datelike;
use std::collections::BTreeSet;
use workflow::{on_patient, signed_attempt};

pub(crate) const REVIEW: &str = "payer_benefit_reviews";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/payer-benefits.js",
            asset(
                "text/javascript",
                include_str!("../../static/payer-benefits.js"),
            ),
        )
        .route(
            "/payer-benefits.css",
            asset("text/css", include_str!("../../static/payer-benefits.css")),
        )
        .route("/api/benefits/271/check", post(check))
        .route("/api/benefits/271/preview", post(preview))
        .route("/api/benefits/271/record", post(record_review))
}
fn hash(v: &Value) -> String {
    sha256_hex(&v.to_string())
}
fn guard(c: &Connection, v: &Value) -> ApiResult<()> {
    auth::permissions::guard(c, QUERY, None, v)?;
    auth::permissions::guard(c, benefits::OUTSIDE, None, v)
}
fn stale() -> ApiError {
    conflict(
        "The response, verification, plan, usage or affected records changed. Compare the current records again.",
    )
}
fn impact(c: &Connection, plan_id: i64) -> ApiResult<Value> {
    let belonging = |kind: &str| -> ApiResult<Vec<Value>> {
        Ok(list(c, kind)?
            .into_iter()
            .filter(|r| r["plan_id"] == plan_id)
            .collect())
    };
    let en = belonging("enrollments")?;
    let claims = belonging("claims")?;
    let count = en
        .iter()
        .filter_map(|e| e["patient_id"].as_i64())
        .collect::<BTreeSet<_>>()
        .len();
    Ok(
        json!({"enrollments":en.len(),"patients":count,"claims":claims.len(),"digest":hash(&json!([en,claims]))}),
    )
}

fn comparison(c: &Connection, v: &Value) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    duplicates::consolidation::working(c, pid)?;
    let iid = integer(v, "inquiry_id")?;
    let q = on_patient(c, pid, QUERY, iid)?;
    if q["status"] != "reviewed" {
        return Err(bad("Complete the dated eligibility review first."));
    }
    let id = integer(&q, "response_id")?;
    let reply = on_patient(c, pid, REPLY, id)?;
    if reply["indication"] != "active"
        || reply["inquiry_id"] != iid
        || reply["selection_version"] != 1
    {
        return Err(bad(
            "Use a current verified dental response with complete benefit qualifiers.",
        ));
    }
    if patient_records(c, REVIEW, pid)?
        .iter()
        .any(|r| r["response_id"] == id)
    {
        return Err(conflict(
            "Benefits from this response were already reviewed. Open its signed receipt.",
        ));
    }
    let eid = integer(&q, "enrollment_id")?;
    let day = date(&q, "service_date")?;
    let as_of = date(&reply, "received_on")?;
    let snapshot = scope(c, eid, day)?;
    let e = &snapshot["enrollment"];
    let plan = &snapshot["plan"];
    let plan_id = integer(plan, "id")?;
    payers::available(c, plan_id)?;
    let reviews = list(c, "insurance_verifications")?;
    let latest = verification::for_date(&reviews, "eligibility", eid, day).ok_or_else(stale)?;
    if latest["id"] != q["verification_id"]
        || latest["eligibility_response_id"] != id
        || verification::review_state(Some(latest), &snapshot, day) != "verified"
        || e["patient_id"] != pid
        || hash(&snapshot) != q["snapshot_digest"]
        || settings(c, &snapshot)? != q["route"]
    {
        return Err(stale());
    }
    let balance = benefits::balance::History::load(c)?.summary(c, e, day)?;
    let start = date(&balance, "from")?;
    if start.month() != 1 || as_of.year() != day.year() {
        return Err(bad(
            "Use manual review when the plan year does not begin in January or the response and service fall in different years.",
        ));
    }
    // Do not let an earlier date overwrite an individual balance from a
    // more recent reviewed response in this same benefit year.
    if patient_records(c, QUERY, pid)?.iter().any(|other| {
        other["enrollment_id"] == eid
            && other["status"] == "reviewed"
            && other["response_id"].as_i64().is_some_and(|r| r > id)
            && date(other, "service_date")
                .ok()
                .is_some_and(|d| d.year() == day.year())
    }) {
        return Err(conflict(
            "A newer eligibility response was reviewed for this benefit year. Compare that response first.",
        ));
    }
    let options = selection::options(&reply, &balance)?;
    let counts = impact(c, plan_id)?;
    let mut result = json!({"patient_id":pid,"patient":balance["patient_name"],"plan_id":plan_id,"enrollment_id":eid,"inquiry_id":iid,
        "inquiry_trace":q["trace"],"verification_id":q["verification_id"],"response_id":id,"response_digest":reply["digest"],
        "received_on":reply["received_on"],"service_date":day,"from":start,"through":balance["through"],
        "carrier":plan["carrier"],"plan":plan["plan_name"],"impact":counts,"balance_digest":balance["digest"],
        "outside":balance["outside"],"groups":options["groups"],"manual":options["manual"],"notes":reply["notes"],
        "category_review":!balance["category_basis"].is_null(),"verification_snapshot":q["snapshot_digest"]});
    result["stamp"] = json!(hash(&result));
    Ok(result)
}
async fn check(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["inquiry_id", "patient_id"])?;
    let c = lock(&db)?;
    guard(&c, &v)?;
    Ok(Json(comparison(&c, &v)?))
}

fn propose(c: &Connection, d: &Value) -> ApiResult<Value> {
    object(
        d,
        &[
            "inquiry_id",
            "patient_id",
            "stamp",
            "group_id",
            "fields",
            "reason",
        ],
    )?;
    let selected = d["fields"]
        .as_array()
        .filter(|a| (1..=6).contains(&a.len()))
        .ok_or_else(|| bad("Select at least one changed amount."))?;
    let keys: BTreeSet<_> = selected.iter().filter_map(Value::as_str).collect();
    if keys.len() != selected.len() {
        return Err(bad("Select each field only once."));
    }
    let reason = text(d, "reason")?.trim();
    if reason.is_empty() || reason.chars().count() > 400 || reason.chars().any(char::is_control) {
        return Err(bad(
            "Enter a single line of up to 400 characters describing the review.",
        ));
    }
    let view = comparison(c, d)?;
    if d["stamp"] != view["stamp"] {
        return Err(stale());
    }
    let group = view["groups"]
        .as_array()
        .and_then(|a| a.iter().find(|g| g["id"] == d["group_id"]))
        .ok_or_else(|| bad("Choose the payer’s network and benefit option."))?;
    let mut changes = vec![];
    let mut shared = false;
    let mut personal = false;
    let mut lowering = false;
    for key in &keys {
        let line = group["fields"]
            .as_array()
            .and_then(|a| a.iter().find(|r| r["key"] == *key && r["changed"] == true))
            .ok_or_else(|| {
                bad("Select a changed amount from this network with complete evidence.")
            })?;
        if line["requires"].as_str().is_some_and(|k| !keys.contains(k)) {
            return Err(bad(
                "Include the matching annual limit before using a remaining amount.",
            ));
        }
        shared |= line["shared"] == true;
        personal |= line["shared"] == false;
        lowering |= line["before_cents"].as_i64().is_some_and(|before| {
            line["after_cents"]
                .as_i64()
                .is_some_and(|after| after < before)
        });
        changes.push(line.clone());
    }
    let mut result = json!({"patient_id":view["patient_id"],"enrollment_id":view["enrollment_id"],"plan_id":view["plan_id"],
        "inquiry_id":view["inquiry_id"],"response_id":view["response_id"],"response_digest":view["response_digest"],"verification_id":view["verification_id"],
        "service_date":view["service_date"],"received_on":view["received_on"],"from":view["from"],"through":view["through"],"context":view["stamp"],
        "carrier":view["carrier"],"plan":view["plan"],"network":group["network"],"network_plan":group["plan"],"insurance_type":group["insurance_type"],
        "impact":view["impact"],"shared":shared,"usage":personal,"decrease":lowering,"category_review":view["category_review"],
        "reason":reason,"changes":changes,"previous_usage_id":view["outside"]["id"]});
    result["stamp"] = json!(hash(&result));
    Ok(result)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(d): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    guard(&c, &d)?;
    Ok(Json(propose(&c, &d)?))
}

fn apply(c: &Connection, view: &mut Value) -> ApiResult<()> {
    let plan_id = integer(view, "plan_id")?;
    let changes = view["changes"].as_array().ok_or_else(stale)?;
    let amount = |key: &str| {
        changes
            .iter()
            .find(|r| r["key"] == key)
            .map(|r| r["after_cents"].clone())
    };
    let mut updated = json!({});
    let maximum = amount("maximum");
    let deductible = amount("deductible");
    if maximum.is_some() || deductible.is_some() {
        updated["terms_id"] =
            payers::terms::apply_reviewed_limits(c, plan_id, maximum, deductible)?;
    }
    let maximum = amount("family_maximum");
    let deductible = amount("family_deductible");
    if maximum.is_some() || deductible.is_some() {
        let plan = record(c, "insurance_plans", plan_id)?;
        let history = list(c, benefits::POLICY)?;
        let prior = benefits::latest(&history, &plan);
        let mut terms = prior.map(|p| p["terms"].clone()).unwrap_or_else(
            || json!({"renewal_month":1,"family_max_cents":null,"family_deductible_cents":null}),
        );
        if let Some(n) = maximum {
            terms["family_max_cents"] = n
        }
        if let Some(n) = deductible {
            terms["family_deductible_cents"] = n
        }
        let record = benefits::publish_calendar(
            c,
            &plan,
            prior,
            terms,
            "Staff review of calendar-year dental benefits on a test 271",
            None,
        )?;
        updated["calendar_id"] = record["id"].clone();
    }
    if view["usage"] == true {
        let eid = integer(view, "enrollment_id")?;
        let e = record(c, "enrollments", eid)?;
        let balance =
            benefits::balance::History::load(c)?.summary(c, &e, date(view, "service_date")?)?;
        if balance["outside"]["id"] != view["previous_usage_id"] {
            return Err(stale());
        }
        let value = |key: &str, k: &str| {
            amount(key).unwrap_or_else(|| json!(balance["outside"][k].as_i64().unwrap_or(0)))
        };
        let used = value("outside_used", "used_cents");
        let met = value("outside_met", "deductible_cents");
        let source = format!(
            "Reviewed test 271 #{} · {}",
            view["response_id"],
            text(view, "reason")?
        );
        let outside = benefits::publish_usage(
            c,
            &balance,
            &json!({"claim_id":null,"used_cents":used,"deductible_cents":met,"source":source,
          "previous_id":view["previous_usage_id"],"response_id":view["response_id"]}),
        )?;
        updated["usage_id"] = outside["id"].clone();
    }
    view["published"] = updated;
    Ok(())
}

async fn record_review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "draft",
            "stamp",
            "network_checked",
            "shared_checked",
            "usage_checked",
            "decrease_checked",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    guard(&tx, &v)?;
    let (fingerprint, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let mut view = propose(&tx, &v["draft"])?;
    if v["stamp"] != view["stamp"] {
        return Err(stale());
    }
    if v["network_checked"] != true
        || view["shared"] == true && v["shared_checked"] != true
        || view["usage"] == true && v["usage_checked"] != true
        || view["decrease"] == true && v["decrease_checked"] != true
    {
        return Err(bad(
            "Confirm the network, selected changes and their effects.",
        ));
    }
    apply(&tx, &mut view)?;
    view["request_id"] = v["request_id"].clone();
    view["fingerprint"] = json!(fingerprint);
    let result = create(&tx, REVIEW, view)?;
    tx.commit()?;
    Ok(Json(result))
}
