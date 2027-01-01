//! Service-date coordination of benefits. Earlier payer results are evidence
//! for a later claim, never another receipt, charge, or write-off.
use super::*;
use std::collections::BTreeSet;
use workflow::{create, object, on_patient, past_day};
const REVIEW: &str = "coordination_reviews";
const OUTSIDE: &str = "external_eobs";
const LINKS: &str = "claim_links";
pub(super) const RECORDS: &[&str] = &[REVIEW, OUTSIDE, LINKS];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/cob.js",
            asset("text/javascript", include_str!("../static/cob.js")),
        )
        .route(
            "/cob.css",
            asset("text/css", include_str!("../static/cob.css")),
        )
        .route("/api/cob/queue", get(queue))
        .route("/api/cob/next", post(next))
        .route("/api/cob/external", post(external))
        .route("/api/cob/review", post(review))
}
fn lines(v: &Value) -> ApiResult<&Vec<Value>> {
    v["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing service lines"))
}
fn line(v: &Value, p: i64) -> Option<&Value> {
    v["lines"]
        .as_array()?
        .iter()
        .find(|l| l["procedure_id"] == p)
}
fn detail(c: &Connection, entry: &Value) -> ApiResult<Value> {
    let e = record(c, "enrollments", integer(entry, "enrollment_id")?)?;
    let plan = record(c, "insurance_plans", integer(&e, "plan_id")?)?;
    Ok(
        json!({"enrollment_id":e["id"],"revision":e["revision"],"plan_id":plan["id"],"carrier":plan["carrier"],"plan":plan["plan_name"],
 "member":e["subscriber_name"],"member_id":e["subscriber_id"],"priority":entry["priority"],"relationship":e["relationship"]}),
    )
}
fn coverage(c: &Connection, claim: &Value) -> ApiResult<(Vec<Value>, usize)> {
    let order = claim_outcomes::coverage_order(
        c,
        integer(claim, "patient_id")?,
        date(claim, "service_date")?,
    )?;
    let entries = order.as_array().unwrap();
    let index = entries
        .iter()
        .position(|e| e["enrollment_id"] == claim["enrollment_id"])
        .ok_or_else(|| conflict("Enrollment no longer covers this service date"))?;
    let payers = entries
        .iter()
        .map(|e| detail(c, e))
        .collect::<ApiResult<_>>()?;
    Ok((payers, index))
}
fn same_member(claim: &Value, payer: &Value) -> bool {
    let e = &claim["enrollment_snapshot"];
    e["subscriber_id"] == payer["member_id"]
        && e["subscriber_name"] == payer["member"]
        && e["plan_id"] == payer["plan_id"]
        && e["relationship"] == payer["relationship"]
}
fn prior_review<'a>(reviews: &'a [Value], claim: &Value) -> Option<&'a Value> {
    reviews.iter().rfind(|e| e["claim_id"] == claim["id"])
}
struct Sources {
    claims: Vec<Value>,
    events: Vec<Value>,
    outside: Vec<Value>,
    reviews: Vec<Value>,
}
impl Sources {
    fn new(c: &Connection) -> ApiResult<Self> {
        Ok(Self {
            claims: list(c, "claims")?,
            events: list(c, "claim_outcomes")?,
            outside: list(c, OUTSIDE)?,
            reviews: list(c, REVIEW)?,
        })
    }
    fn assessment(
        &self,
        c: &Connection,
        claim: &Value,
        payers: &[Value],
        index: usize,
    ) -> ApiResult<Value> {
        if !same_member(claim, &payers[index]) || claim["priority"] != payers[index]["priority"] {
            return Err(conflict(
                "Claim subscriber or priority changed. Review coverage before release.",
            ));
        }
        let mut complete = true;
        let mut details = vec![];
        let mut remaining = 0;
        let mut paid = 0;
        for service in lines(claim)? {
            let procedure = integer(service, "procedure_id")?;
            let fee = integer(service, "fee_cents")?;
            let mut prior = vec![];
            let mut total = 0;
            for payer in &payers[..index] {
                let previous = self.claims.iter().rev().find(|candidate| {
                    candidate["patient_id"] == claim["patient_id"]
                        && candidate["enrollment_id"] == payer["enrollment_id"]
                        && candidate["status"] != "void"
                        && line(candidate, procedure).is_some()
                });
                let mut source = json!({"enrollment_id":payer["enrollment_id"],"status":"missing"});
                if let Some(old) = previous {
                    source["claim_id"] = old["id"].clone();
                    source["claim_status"] = old["status"].clone();
                    source["status"] = json!("waiting");
                    if old["service_date"] != claim["service_date"] || !same_member(old, payer) {
                        source["status"] = json!("mismatch");
                    } else if old["status"] == "received" {
                        source["status"] = json!("breakdown");
                        if let Some(event) = self
                            .events
                            .iter()
                            .find(|e| e["id"] == old["outcome_id"] && e["claim_id"] == old["id"])
                            && old["outcome_reconciliation_required"] != true
                            && let Some(l) = line(event, procedure)
                        {
                            claim_receipts::check_legacy_returns(c, old)?;
                            source["status"] = json!("recorded");
                            source["outcome_id"] = event["id"].clone();
                            source["revision"] = event["revision"].clone();
                            source["amounts"] = l.clone();
                            source["writeoffs_posted"] = event["writeoffs_posted"].clone();
                        }
                    }
                } else if let Some(eob) = self.outside.iter().rfind(|x| {
                    x["claim_id"] == claim["id"]
                        && x["payer"]["enrollment_id"] == payer["enrollment_id"]
                        && line(x, procedure).is_some()
                }) {
                    source["eob_id"] = eob["id"].clone();
                    if &eob["payer"] == payer {
                        source["status"] = json!("external");
                        source["reference"] = eob["reference"].clone();
                        source["response_date"] = eob["response_date"].clone();
                        source["amounts"] = line(eob, procedure).unwrap().clone();
                        source["attachments"] = eob["attachments"].clone();
                    } else {
                        source["status"] = json!("replace");
                    }
                }
                if source["amounts"].is_object() {
                    total += integer(&source["amounts"], "payment_cents")?
                } else {
                    complete = false
                }
                prior.push(source);
            }
            let unpaid = (fee - total).max(0);
            remaining += unpaid;
            paid += total;
            details.push(json!({"procedure_id":procedure,"code":service["code"],"fee_cents":fee,"prior":prior,"prior_paid_cents":total,"remaining_cents":unpaid}));
        }
        Ok(
            json!({"patient_id":claim["patient_id"],"claim_id":claim["id"],"service_date":claim["service_date"],"ordinal":index+1,
       "coverage":payers[..=index],"total_cents":claim["total_cents"],"lines":details,"complete":complete,"prior_paid_cents":paid,"remaining_cents":remaining}),
        )
    }
    fn follow_on(&self, claim: &Value, payers: &[Value], index: usize) -> ApiResult<Option<Value>> {
        let Some(payer) = payers.get(index + 1) else {
            return Ok(None);
        };
        let mut available = vec![];
        for l in lines(claim)? {
            let p = integer(l, "procedure_id")?;
            if !self.claims.iter().any(|x| {
                x["patient_id"] == claim["patient_id"]
                    && x["enrollment_id"] == payer["enrollment_id"]
                    && x["status"] != "void"
                    && line(x, p).is_some()
            }) {
                available.push(l.clone());
            }
        }
        if available.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            json!({"claim_id":claim["id"],"patient_id":claim["patient_id"],"payer":payer,"ordinal":index+2,"service_date":claim["service_date"],"lines":available}),
        ))
    }
    fn report(&self, c: &Connection, claim: &Value) -> ApiResult<Option<Value>> {
        let (payers, index) = coverage(c, claim)?;
        let next = self.follow_on(claim, &payers, index)?;
        let prior = prior_review(&self.reviews, claim);
        if index == 0 && next.is_none() && prior.is_none() {
            return Ok(None);
        }
        if index == 0 && prior.is_some() {
            return Err(conflict(
                "Coverage order changed. Review the existing coordination record.",
            ));
        }
        let a = if index > 0 {
            self.assessment(c, claim, &payers, index)?
        } else {
            Value::Null
        };
        let status = if index == 0 {
            "primary"
        } else if a["complete"] != true {
            "waiting"
        } else if let Some(review) = prior {
            if review["assessment"] == a {
                "reviewed"
            } else {
                "changed"
            }
        } else {
            "review"
        };
        Ok(Some(
            json!({"claim_id":claim["id"],"assessment":a,"next":next,"status":status,"review_id":prior.map(|r|&r["id"])}),
        ))
    }
}
async fn queue(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let sources = Sources::new(&c)?;
    let mut rows = vec![];
    for claim in sources
        .claims
        .iter()
        .rev()
        .filter(|x| x["status"] != "void")
    {
        match sources.report(&c, claim) {
            Ok(Some(item)) => rows.push(item),
            Ok(None) => {}
            Err(e) if e.0.is_client_error() => {
                rows.push(json!({"claim_id":claim["id"],"status":"blocked","reason":e.1}))
            }
            Err(e) => return Err(e),
        }
    }
    Ok(Json(json!({"items":rows})))
}
async fn next(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "claim_id",
            "patient_id",
            "expected",
            "procedure_ids",
            "confirm",
            "request_id",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Review the next payer first"));
    }
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(item) = cashier::previous(&tx, LINKS, &v)? {
        return Ok(Json(item));
    }
    let claim = on_patient(&tx, pid, "claims", integer(&v, "claim_id")?)?;
    if claim["status"] == "void" {
        return Err(conflict("Choose a current claim"));
    }
    let (payers, index) = coverage(&tx, &claim)?;
    let proposal = Sources::new(&tx)?
        .follow_on(&claim, &payers, index)?
        .ok_or_else(|| conflict("No uncovered services for the next payer"))?;
    if proposal != v["expected"] {
        return Err(conflict("Payer or services changed. Refresh the worklist."));
    }
    let mut selected = vec![];
    for id in v["procedure_ids"]
        .as_array()
        .ok_or_else(|| bad("Choose services"))?
    {
        let row = line(
            &proposal,
            id.as_i64().ok_or_else(|| bad("Choose a procedure"))?,
        )
        .ok_or_else(|| bad("Only choose services on this claim"))?;
        selected.push(row);
    }
    let item = finance::create_draft(
        &tx,
        &json!({"patient_id":pid,"enrollment_id":proposal["payer"]["enrollment_id"],"procedure_ids":v["procedure_ids"],"service_date":proposal["service_date"],"expected_lines":selected}),
    )?;
    let link = create(
        &tx,
        LINKS,
        json!({"patient_id":pid,"claim_id":item["id"],"from_claim_id":claim["id"],"ordinal":proposal["ordinal"],"request":v}),
    )?;
    tx.commit()?;
    Ok(Json(link))
}
fn assess_current(c: &Connection, sources: &Sources, v: &Value) -> ApiResult<(Value, Value)> {
    let claim = on_patient(
        c,
        integer(v, "patient_id")?,
        "claims",
        integer(v, "claim_id")?,
    )?;
    if claim["status"] == "void" {
        return Err(conflict("Choose a current claim"));
    }
    let (payers, index) = coverage(c, &claim)?;
    if index == 0 {
        return Err(bad("Choose a secondary or later payer"));
    }
    let a = sources.assessment(c, &claim, &payers, index)?;
    if v["expected"] != a {
        return Err(conflict(
            "Earlier results, coverage or service details changed. Review again.",
        ));
    }
    Ok((claim, a))
}
fn note(v: &Value) -> ApiResult<&str> {
    let s = text(v, "note")?;
    if s.chars().count() > 1200 {
        return Err(bad("Keep the source note under 1,200 characters"));
    }
    Ok(s)
}
async fn external(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "claim_id",
            "enrollment_id",
            "response_date",
            "reference",
            "note",
            "expected",
            "lines",
            "document_ids",
            "confirm",
            "request_id",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let eid = integer(&v, "enrollment_id")?;
    let reference = text(&v, "reference")?;
    if reference.chars().count() > 100 || v["confirm"] != true {
        return Err(bad(
            "Confirm the external payer reference, up to 100 characters",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, OUTSIDE, &v)? {
        return Ok(Json(prior));
    }
    let sources = Sources::new(&tx)?;
    let (claim, a) = assess_current(&tx, &sources, &v)?;
    let day = past_day(&v, "response_date")?;
    if day < date(&claim, "service_date")? {
        return Err(bad("The explanation of benefits predates the service"));
    }
    let mut prior_ids = BTreeSet::new();
    let mut services = BTreeSet::new();
    for row in lines(&v)? {
        object(
            row,
            &[
                "procedure_id",
                "payment_cents",
                "writeoff_cents",
                "deductible_cents",
            ],
        )?;
        let proc_id = integer(row, "procedure_id")?;
        if !services.insert(proc_id) {
            return Err(bad("Enter each service once"));
        }
        let service = line(&a, proc_id).ok_or_else(|| bad("Service is outside the claim"))?;
        let prior = service["prior"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["enrollment_id"] == eid)
            .ok_or_else(|| bad("Select an earlier payer"))?;
        if !matches!(
            prior["status"].as_str(),
            Some("missing" | "external" | "replace")
        ) {
            return Err(conflict(
                "Use the existing in-practice claim to record this payer's breakdown",
            ));
        }
        if let Some(id) = prior["eob_id"].as_i64() {
            prior_ids.insert(id);
        }
        let mut total = 0;
        for key in ["payment_cents", "writeoff_cents", "deductible_cents"] {
            let n = integer(row, key)?;
            if !(0..=100_000_000).contains(&n) {
                return Err(bad("Use nonnegative amounts within the service fee"));
            }
            total += n;
        }
        if total > integer(service, "fee_cents")? {
            return Err(bad("Payer amounts exceed the service fee"));
        }
    }
    if services.is_empty() {
        return Err(bad("Select the services documented in the EOB"));
    }
    let payer = a["coverage"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["enrollment_id"] == eid)
        .ok_or_else(|| bad("Invalid earlier payer"))?;
    let docs = revenue::attachments(&tx, pid, &v)?;
    let record = create(
        &tx,
        OUTSIDE,
        json!({"patient_id":pid,"claim_id":claim["id"],"response_date":day,"reference":reference,"payer":payer,"supersedes":prior_ids,
    "note":note(&v)?,"attachments":docs,"lines":v["lines"],"request":v}),
    )?;
    tx.commit()?;
    Ok(Json(record))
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
            "patient_id",
            "claim_id",
            "expected",
            "note",
            "prior_id",
            "document_ids",
            "confirm",
            "request_id",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    if v["confirm"] != true {
        return Err(bad(
            "Review earlier payments and adjustments before proceeding",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, REVIEW, &v)? {
        return Ok(Json(prior));
    }
    let sources = Sources::new(&tx)?;
    let (claim, a) = assess_current(&tx, &sources, &v)?;
    if a["complete"] != true {
        return Err(conflict(
            "An earlier payer still needs a current, reconciled breakdown",
        ));
    }
    let previous = prior_review(&sources.reviews, &claim);
    if previous.map_or(&Value::Null, |p| &p["id"]) != &v["prior_id"] {
        return Err(conflict("A newer coordination review was recorded"));
    }
    let docs = revenue::attachments(&tx, pid, &v)?;
    let record = create(
        &tx,
        REVIEW,
        json!({"patient_id":pid,"claim_id":claim["id"],"assessment":a,"prior_id":v["prior_id"],"attachments":docs,"note":note(&v)?,"request":v}),
    )?;
    if claim["status"] == "draft" {
        finance::set_status(&tx, integer(&claim, "id")?, "ready")?;
    }
    tx.commit()?;
    Ok(Json(record))
}

/// Both individual and batch submission use this check. Reviewed history
/// remains immutable even when refunds or new breakdowns change current figures.
pub(super) fn packet(c: &Connection, claim: &Value) -> ApiResult<Value> {
    let (payers, index) = coverage(c, claim)?;
    if index == 0 {
        if claim["coverage_order_snapshot"]
            .as_array()
            .and_then(|a| a.first())
            .is_some_and(|x| x["enrollment_id"] != claim["enrollment_id"])
        {
            return Err(conflict(
                "The claim's payer order changed. Review coverage or void and re-create the claim.",
            ));
        }
        return Ok(Value::Null);
    }
    let sources = Sources::new(c)?;
    let review=prior_review(&sources.reviews,claim).ok_or_else(||conflict("Use Claims → Coordination to review earlier payer results before marking this claim ready"))?;
    let assessment = sources.assessment(c, claim, &payers, index)?;
    if assessment["complete"] != true || review["assessment"] != assessment {
        return Err(conflict(
            "Prior payer responses or enrollment changed. Refresh the coordination review before submission.",
        ));
    }
    Ok(
        json!({"review_id":review["id"],"assessment":assessment,"attachments":review["attachments"]}),
    )
}
