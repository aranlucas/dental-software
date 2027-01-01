//! Payer-specific due dates and orthodontic data for existing dental services.
//! Draft creation never fabricates treatment, charges or an external submission.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, past_day};
mod queue;
const RULE: &str = "ortho_payer_rules";
const RUN: &str = "ortho_claim_runs";
pub(super) const GLOBAL: &[&str] = &[RUN];
pub(super) const RECORDS: &[&str] = &[RULE, RUN];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/ortho_claims.js",
            asset("text/javascript", include_str!("../static/ortho_claims.js")),
        )
        .route(
            "/ortho_claims.css",
            asset("text/css", include_str!("../static/ortho_claims.css")),
        )
        .route("/api/ortho-claims/queue", get(worklist))
        .route("/api/ortho-claims/rules", post(rule))
        .route("/api/ortho-claims/preview", post(preview))
        .route("/api/ortho-claims/create", post(batch))
}
async fn worklist(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let view = queue::build(&c)?;
    audit(&c, "read_ortho_claims", RULE, 0)?;
    Ok(Json(view))
}
fn version(e: &Value, p: &Value) -> String {
    sha256_hex(
        &json!([
            e["id"],
            e["revision"],
            e["priority"],
            e["effective_date"],
            e["end_date"],
            e["plan_id"],
            p["carrier"],
            p["plan_name"],
            p["is_medical"]
        ])
        .to_string(),
    )
}
async fn rule(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "case_id",
            "schedule_id",
            "enrollment_id",
            "coverage_version",
            "placement_date",
            "months",
            "interval",
            "first_due",
            "active",
            "last_id",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, RULE, &v)?;
    if let Some(before) = prior {
        return Ok(Json(before));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "case_id")?;
    on_patient(&tx, pid, "ortho_cases", id)?;
    let account = ortho_billing::accounts_for(&tx, pid)?
        .remove(&id)
        .ok_or_else(|| bad("Set up orthodontic billing before scheduling claims"))?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose active or paused"))?;
    if account.schedule_id != integer(&v, "schedule_id")? || account.closed && active {
        return Err(conflict("Review the current open billing schedule"));
    }
    let enrollment = on_patient(&tx, pid, "enrollments", integer(&v, "enrollment_id")?)?;
    let plan = record(&tx, "insurance_plans", integer(&enrollment, "plan_id")?)?;
    if plan["is_medical"] == true {
        return Err(bad("Choose dental coverage"));
    }
    if text(&v, "coverage_version")? != version(&enrollment, &plan) {
        return Err(conflict("The enrollment changed. Check coverage again."));
    }
    let prior = list(&tx, RULE)?
        .into_iter()
        .rev()
        .find(|r| r["case_id"] == id && r["enrollment_id"] == v["enrollment_id"]);
    if prior.as_ref().map(|r| &r["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict("Check the latest rule for this coverage"));
    }
    if !active && prior.is_none() {
        return Err(bad("Set up this coverage before pausing it"));
    }
    let placement = past_day(&v, "placement_date")?;
    let months = integer(&v, "months")?;
    let interval = integer(&v, "interval")?;
    if !(1..=240).contains(&months) || ![0, 1, 2, 3, 4, 6, 12].contains(&interval) {
        return Err(bad(
            "Choose 1–240 treatment months and a supported claim interval",
        ));
    }
    let expiry = placement
        .checked_add_months(chrono::Months::new(months as u32))
        .ok_or_else(|| bad("Invalid end of treatment"))?;
    if interval != 0 {
        let when = canonical_day(text(&v, "first_due")?)?;
        if when <= placement || when > expiry {
            return Err(bad(
                "Set the first periodic date after placement and within the course of care",
            ));
        }
    } else if !workflow::optional(&v, "first_due")?.is_empty() {
        return Err(bad("Clear the periodic date for per-visit claims"));
    }
    text(&v, "reason")?;
    v["fingerprint"] = json!(fingerprint);
    v["end"] = json!(expiry);
    v["carrier"] = plan["carrier"].clone();
    v["priority"] = enrollment["priority"].clone();
    let result = create(&tx, RULE, v)?;
    tx.commit()?;
    Ok(Json(result))
}
struct Batch {
    rows: Vec<Value>,
    ids: Vec<i64>,
    total: i64,
    digest: String,
}

fn prepare(tx: &Connection, v: &Value) -> ApiResult<Batch> {
    object(v, &["items", "digest", "request_id", "confirm"])?;
    let items = v["items"]
        .as_array()
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or_else(|| bad("Choose 1–50 eligible services"))?;
    let source = queue::build(tx)?;
    let mut selected = BTreeSet::new();
    let mut records = Vec::new();
    let mut ids = Vec::new();
    let mut total = 0;
    for item in items {
        object(
            item,
            &["rule_id", "key", "procedure_id", "claim_id", "remaining"],
        )?;
        let rid = integer(item, "rule_id")?;
        let key = text(item, "key")?;
        if !selected.insert((rid, key)) {
            return Err(bad("Select each service once"));
        }
        let row = source["rows"]
            .as_array()
            .and_then(|lines| {
                lines
                    .iter()
                    .find(|r| r["rule_id"] == rid && r["key"] == key)
            })
            .ok_or_else(|| conflict("The case schedule changed. Refresh the worklist."))?;
        let proc = integer(item, "procedure_id")?;
        if row["status"] != "ready"
            || row["service"]["id"] != proc
            || row["claim_id"] != item["claim_id"]
        {
            return Err(conflict(
                "This row changed. Review the matching procedure and any prior claim.",
            ));
        }
        let remaining = integer(item, "remaining")?;
        if !(0..=integer(row, "months")?).contains(&remaining) {
            return Err(bad(
                "Remaining months must be between zero and the total treatment months",
            ));
        }
        let mut claim = if let Some(cid) = row["claim_id"].as_i64() {
            let draft = on_patient(tx, integer(row, "patient_id")?, "claims", cid)?;
            if draft["status"] != "draft"
                || draft["orthodontics"].is_object()
                || exchange::reserved(tx, cid)?
            {
                return Err(conflict("The existing claim is no longer a draft"));
            }
            draft
        } else {
            finance::create_draft(
                tx,
                &json!({"patient_id":row["patient_id"],"enrollment_id":row["enrollment_id"],"service_date":row["service_date"],"procedure_ids":[proc]}),
            )?
        };
        let id = integer(&claim, "id")?;
        let mut metadata = json!({"rule_id":rid,"key":key,"case_id":row["case_id"],"schedule_id":row["schedule_id"],
      "placement_date":row["placement_date"],"months":row["months"],"remaining":remaining,"calculated_remaining":row["remaining"],
      "target":row["due"],"charge_id":row["charge_id"],"recorded_by":auth::actor_snapshot()});
        let mut snapshot = row.clone();
        snapshot["remaining"] = json!(remaining);
        snapshot["lines"] = claim["lines"].clone();
        snapshot["authorizations"] = claim["authorizations"].clone();
        snapshot["coverage_order"] = claim["coverage_order_snapshot"].clone();
        snapshot["coverage_version"] = json!(version(
            &claim["enrollment_snapshot"],
            &claim["plan_snapshot"]
        ));
        total += integer(&claim, "total_cents")?;
        records.push(snapshot);
        ids.push(id);
        metadata["recorded_at"] = json!(Utc::now().to_rfc3339());
        claim["orthodontics"] = metadata;
        save(tx, "claims", id, &claim)?;
        audit(tx, "prepare_ortho_claim", "claims", id)?;
    }
    let digest = sha256_hex(&json!([&records, auth::actor_snapshot(), source["date"]]).to_string());
    Ok(Batch {
        rows: records,
        ids,
        total,
        digest,
    })
}

async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let batch = prepare(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(
        json!({"rows":batch.rows,"total_cents":batch.total,"digest":batch.digest}),
    ))
}
async fn batch(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, RUN, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let prepared = prepare(&tx, &v)?;
    if text(&v, "digest")? != prepared.digest {
        return Err(conflict(
            "The selected claim details changed. Preview again.",
        ));
    }
    let item = create(
        &tx,
        RUN,
        json!({"request_id":v["request_id"],"fingerprint":fingerprint,"digest":prepared.digest,"claim_ids":prepared.ids,"total_cents":prepared.total}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
