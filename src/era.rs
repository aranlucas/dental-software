//! Import and match fictional electronic payment advice. Preview and commit
//! use the same remittance transaction as the manual posting screen.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, transition};
mod parser;
mod pricing;
use parser::{Advice, Claim, Line};
const ERA: &str = "electronic_advice";
pub(super) const RECORDS: &[&str] = &[ERA];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(pricing::routes())
        .route(
            "/era.js",
            asset("text/javascript", include_str!("../static/era.js")),
        )
        .route(
            "/era.css",
            asset("text/css", include_str!("../static/era.css")),
        )
        .route("/api/era/import", post(import))
        .route("/api/era/{id}/matches", get(matches))
        .route("/api/era/{id}/preview", post(preview))
        .route("/api/era/{id}/post", post(commit))
        .route("/api/era/{id}/dismiss", post(dismiss))
}
fn advice(item: &Value) -> ApiResult<Advice> {
    serde_json::from_value(item["advice"].clone()).map_err(|_| bad("Invalid payment advice"))
}
fn equal(left: &str, right: &str) -> bool {
    left.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .eq_ignore_ascii_case(&right.split_whitespace().collect::<Vec<_>>().join(" "))
}
async fn import(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["content", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm this is a fictional payment advice file"));
    }
    let raw = v["content"]
        .as_str()
        .ok_or_else(|| bad("Select an 835 file"))?;
    let parsed = parser::parse(raw)?;
    let digest = sha256_hex(raw.trim());
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    for k in [ERA, "remittances"] {
        for item in list(&tx, k)? {
            if item["status"] == "dismissed" {
                continue;
            }
            if item["digest"] == digest
                || (equal(text(&item, "carrier")?, &parsed.carrier)
                    && equal(text(&item, "reference")?, &parsed.reference))
            {
                return Err(conflict(
                    "This file or payer trace is already on file. Check imports and posted remittances.",
                ));
            }
        }
    }
    let item = create(
        &tx,
        ERA,
        json!({"digest":digest,"reference":parsed.reference,"carrier":parsed.carrier,"received_on":parsed.received_on,"advice":parsed,"status":"unposted","events":[]}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
fn local_id(value: &str) -> Option<i64> {
    value
        .strip_prefix("ENAMEL-")
        .and_then(|v| v.parse::<i64>().ok())
}
fn lines<'a>(claim: &'a Value, l: &Line) -> Vec<&'a Value> {
    claim["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            if p["fee_cents"] != l.fee_cents
                || local_id(&l.control).is_some_and(|id| p["procedure_id"] != id)
            {
                return false;
            }
            let exported = claim["export_codes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry["procedure_id"] == p["procedure_id"]);
            match (
                &l.professional,
                claim["plan_snapshot"]["is_medical"] == true,
            ) {
                (Some(terms), true) => {
                    exported.is_some_and(|entry| entry["code"] == l.code && terms.matches(entry))
                }
                (None, false) => {
                    p["code"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&l.code))
                        || exported.is_some_and(|entry| entry["code"] == l.code)
                }
                _ => false,
            }
        })
        .collect()
}
fn candidate(c: &Connection, a: &Advice, q: &Claim, claim: &Value) -> ApiResult<Option<Value>> {
    if local_id(&q.control).is_none() && q.patient.is_empty() && q.member_id.is_empty()
        || claim["status"] != "submitted"
        || claim["total_cents"] != q.fee_cents
        || claim["service_date"] != q.service_date
        || !equal(text(&claim["plan_snapshot"], "carrier")?, &a.carrier)
        || local_id(&q.control).is_some_and(|id| claim["id"] != id)
        || claim["lines"]
            .as_array()
            .is_none_or(|a| a.len() != q.lines.len())
    {
        return Ok(None);
    }
    let enrollment = &claim["enrollment_snapshot"];
    if claim["plan_snapshot"]["is_medical"] == true {
        if q.lines.iter().any(|l| l.professional.is_none())
            || claim["exchange_file_id"].as_i64().is_none()
        {
            return Ok(None);
        }
        let profile = exchange::professional::recorded(c, claim)?;
        let p = &profile["values"];
        if p["payer_id"] != a.payer_id
            || p["billing_npi"] != a.payee_npi
            || !equal(text(p, "organization")?, &a.payee)
            || !q.subscriber.is_empty()
                && !equal(text(enrollment, "subscriber_name")?, &q.subscriber)
            || exchange::reserved(c, integer(claim, "id")?)?
            || patient_records(c, "claim_activities", integer(claim, "patient_id")?)?
                .iter()
                .rfind(|r| r["claim_id"] == claim["id"])
                .is_some_and(|r| r["open_issue"] == "rejected")
        {
            return Ok(None);
        }
    }
    let patient = record(c, "patients", integer(claim, "patient_id")?)?;
    let name = text(&patient, "name")?;
    if !q.member_id.is_empty() && !equal(text(enrollment, "subscriber_id")?, &q.member_id)
        || !q.patient.is_empty() && !equal(name, &q.patient)
    {
        return Ok(None);
    }
    let mut controls = BTreeSet::new();
    for service in &q.lines {
        if let Some(id) = local_id(&service.control)
            && !controls.insert(id)
        {
            return Ok(None);
        }
    }
    let mut pool = BTreeSet::new();
    let mut matches = vec![];
    for service in &q.lines {
        let explicit = local_id(&service.control).is_some();
        let options = lines(claim, service)
            .into_iter()
            .filter(|p| explicit || !controls.contains(&p["procedure_id"].as_i64().unwrap_or(0)))
            .collect::<Vec<_>>();
        if !options
            .iter()
            .any(|p| pool.insert(p["procedure_id"].as_i64().unwrap_or(0)))
        {
            return Ok(None);
        }
        matches.push(options);
    }
    let certain = local_id(&q.control).is_some() && matches.iter().all(|a| a.len() == 1);
    Ok(Some(
        json!({"claim_id":claim["id"],"patient_id":patient["id"],"name":name,"member":enrollment["subscriber_id"],
    "certain":certain,"options":matches}),
    ))
}
async fn matches(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let item = record(&c, ERA, id)?;
    if item["status"] != "unposted" {
        return Err(conflict("Choose an unposted advice"));
    }
    let a = advice(&item)?;
    let claims = list(&c, "claims")?;
    let mut result = vec![];
    for q in &a.claims {
        let mut options = vec![];
        for claim in &claims {
            if let Some(target) = candidate(&c, &a, q, claim)? {
                options.push(target)
            }
        }
        result.push(json!({"control":q.control,"candidates":options}));
    }
    Ok(Json(
        json!({"advice_id":id,"revision":item["revision"],"rows":result}),
    ))
}
fn stage(c: &Connection, item: &Value, v: &Value) -> ApiResult<(Value, remit::Review)> {
    object(v, &["revision", "assignments", "post_writeoffs"])?;
    check_revision(item, v)?;
    if item["status"] != "unposted" {
        return Err(conflict("This advice was already handled"));
    }
    let a = advice(item)?;
    let post_writeoffs = v["post_writeoffs"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to post contractual adjustments"))?;
    let rows = v["assignments"]
        .as_array()
        .filter(|rows| rows.len() == a.claims.len())
        .ok_or_else(|| bad("Match all claims in this payment"))?;
    let mut request_lines = vec![];
    for (row, q) in rows.iter().zip(a.claims.iter()) {
        object(
            row,
            &[
                "claim_id",
                "control",
                "patient_id",
                "procedure_ids",
                "manual_review",
            ],
        )?;
        let id = integer(row, "claim_id")?;
        let claim = record(c, "claims", id)?;
        let Some(target) = candidate(c, &a, q, &claim)? else {
            return Err(conflict(
                "The selected claim is no longer a match. Refresh the advice.",
            ));
        };
        if row["control"] != q.control || target["patient_id"] != integer(row, "patient_id")? {
            return Err(conflict("Recheck the payer control and patient"));
        }
        if target["certain"] != true && row["manual_review"] != true {
            return Err(bad("Confirm each ambiguous claim and procedure match"));
        }
        let ids = row["procedure_ids"]
            .as_array()
            .filter(|ids| ids.len() == q.lines.len())
            .ok_or_else(|| bad("Match every service"))?;
        let mut mapped = vec![];
        let mut used = BTreeSet::new();
        for (index, proc_id) in ids.iter().enumerate() {
            let l = &q.lines[index];
            let n = proc_id.as_i64().ok_or_else(|| bad("Choose a procedure"))?;
            if !used.insert(n) || !lines(&claim, l).iter().any(|p| p["procedure_id"] == n) {
                return Err(bad("Choose each eligible procedure exactly once"));
            }
            mapped.push(json!({"procedure_id":n,"payment_cents":l.payment_cents,"writeoff_cents":l.contractual_cents,"deductible_cents":l.deductible_cents}));
        }
        request_lines.push(json!({"claim_id":id,"lines":mapped}));
    }
    let request = json!({"received_on":a.received_on,"reference":a.reference,"deposit_cents":a.deposit_cents,"method":a.method,"post_writeoffs":post_writeoffs,"claims":request_lines});
    let result = remit::stage(c, &request)?;
    Ok((request, result))
}
async fn preview(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let item = record(&tx, ERA, id)?;
    let (_, staged) = stage(&tx, &item, &v)?;
    tx.rollback()?;
    Ok(Json(staged.summary))
}
async fn commit(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["plan", "review", "confirm"])?;
    if v["confirm"] != true || !v["review"].is_object() {
        return Err(bad("Review the payment and confirm posting"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, ERA, id)?;
    if item["status"] == "posted" && item["plan"] == v["plan"] && item["review"] == v["review"] {
        return Ok(Json(item));
    }
    let (request, staged) = stage(&tx, &item, &v["plan"])?;
    if staged.summary != v["review"] {
        return Err(conflict(
            "Balances or payments have changed. Review the current figures first.",
        ));
    }
    let a = advice(&item)?;
    let batch = remit::persist(&tx, &request, staged, Some(id))?;
    for (q, row) in a.claims.iter().zip(request["claims"].as_array().unwrap()) {
        if q.status != "4" {
            continue;
        }
        let claim = record(&tx, "claims", integer(row, "claim_id")?)?;
        let prior = list(&tx, "claim_activities")?
            .into_iter()
            .rev()
            .find(|r| r["claim_id"] == claim["id"]);
        let reasons = q
            .lines
            .iter()
            .flat_map(|l| l.adjustments.iter())
            .map(|x| format!("{} {}", x.group, x.reason))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(", ");
        create(
            &tx,
            "claim_activities",
            json!({"patient_id":claim["patient_id"],"claim_id":claim["id"],"kind":"denial","note":format!("835 denial · {reasons}"),"reference":a.reference,
      "follow_up":Local::now().date_naive(),"attachments":[],"open_issue":"denial","claim_status":"received","prior_id":prior.map(|p|p["id"].clone()),"advice_id":id}),
        )?;
    }
    item["remittance_id"] = batch["id"].clone();
    item["plan"] = v["plan"].clone();
    item["review"] = v["review"].clone();
    transition(
        &tx,
        ERA,
        &mut item,
        json!({"status":"posted","note":"Reviewed and posted to ledger"}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
async fn dismiss(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "note"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, ERA, id)?;
    check_revision(&item, &v)?;
    if item["status"] != "unposted" {
        return Err(conflict("Only unposted imports can be dismissed"));
    }
    transition(
        &tx,
        ERA,
        &mut item,
        json!({"status":"dismissed","note":text(&v,"note")?}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
