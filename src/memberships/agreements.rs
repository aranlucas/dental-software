//! A proposed household agreement freezes one version and one set of
//! member prices. Signing never activates benefits or collects a fee.
use super::*;
use chrono::{Datelike, Days, Months};
use workflow::{check_revision, on_patient, transition};
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/member-offers.js",
            asset(
                "text/javascript",
                include_str!("../../static/member-offers.js"),
            ),
        )
        .route("/api/memberships/preview", post(preview))
        .route("/api/memberships/offer", post(offer))
        .route("/api/memberships/decision", post(record_choice))
        .route("/api/memberships/withdraw", post(withdraw))
        .route("/api/memberships/agreement", post(copy))
}
pub(crate) fn through(start: NaiveDate, months: u32) -> ApiResult<NaiveDate> {
    let after = start
        .checked_add_months(Months::new(months))
        .ok_or_else(|| bad("Invalid term end."))?;
    // Keep the last day if the next month has no matching anniversary date.
    if after.day() < start.day() {
        Ok(after)
    } else {
        after
            .checked_sub_days(Days::new(1))
            .ok_or_else(|| bad("Invalid term end."))
    }
}
fn responsible(p: &Value) -> ApiResult<i64> {
    Ok(p["guarantor_id"].as_i64().unwrap_or(integer(p, "id")?))
}
fn roster(c: &Connection, lead: i64, ids: &Value, d: &Value) -> ApiResult<Value> {
    let people = ids
        .as_array()
        .filter(|x| (1..=20).contains(&x.len()) && x[0] == lead)
        .ok_or_else(|| bad("Choose 1–20 household members. Begin with the selected patient."))?;
    let head = responsible(&record(c, "patients", lead)?)?;
    let signer = record(c, "patients", head)?;
    if responsible(&signer)? != head {
        return Err(conflict("Check the responsible person."));
    }
    let mut total = 0;
    let mut members = vec![];
    let mut seen = BTreeSet::new();
    for id in people {
        let id = id.as_i64().ok_or_else(|| bad("Invalid member."))?;
        let p = record(c, "patients", id)?;
        if !seen.insert(id) || responsible(&p)? != head {
            return Err(bad("Select each patient once from this household."));
        }
        let identity = portal::billing::identity(c, &p)?;
        let standard = integer(d, "price_cents")?;
        let price = if id == lead {
            standard
        } else {
            d["family_cents"].as_i64().unwrap_or(standard)
        };
        total += price;
        members.push(json!({"id":id,"name":p["name"],"identity":identity,"price_cents":price}));
    }
    if total > 100_000_000 {
        return Err(bad("Use a household total of at most $1,000,000."));
    }
    Ok(
        json!({"members":members,"guarantor_id":head,"signer_name":signer["name"],"price_cents":total}),
    )
}
pub(crate) fn insured(
    c: &Connection,
    pid: i64,
    start: NaiveDate,
    end: NaiveDate,
) -> ApiResult<bool> {
    for e in list(c, "enrollments")?
        .iter()
        .filter(|e| e["patient_id"] == pid)
    {
        if date(e, "effective_date")? <= end
            && (e["end_date"].as_str().unwrap_or("").is_empty() || date(e, "end_date")? >= start)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn proposal(c: &Connection, q: &Value, own: Option<i64>) -> ApiResult<Value> {
    object(
        q,
        &[
            "plan_id",
            "patient_id",
            "member_ids",
            "renewal_of",
            "start",
            "valid_through",
            "billing",
        ],
    )?;
    let id = integer(q, "plan_id")?;
    let p = record(c, PLAN, id)?;
    let d = &p["definition"];
    let last = list(c, PLAN)?
        .into_iter()
        .rev()
        .find(|plan| plan["definition"]["code"] == d["code"]);
    if p["status"] != "published" || last.is_none_or(|latest| latest["id"] != id) {
        return Err(conflict("Review the current version of this plan."));
    }
    let lead = integer(q, "patient_id")?;
    register::renewal(c, q)?;
    let household = roster(c, lead, &q["member_ids"], d)?;
    let today = Local::now().date_naive();
    let from = canonical_day(text(q, "start")?)?;
    let until = canonical_day(text(q, "valid_through")?)?;
    if from < today
        || from > today + chrono::Duration::days(90)
        || until < today
        || until > from
        || until > today + chrono::Duration::days(30)
    {
        return Err(conflict(
            "Start within 90 days and set a decision deadline by the start date and within 30 days.",
        ));
    }
    let months = integer(d, "months")?;
    let end = through(from, months as u32)?;
    let other = list(c, OFFER)?;
    for m in household["members"].as_array().unwrap() {
        let pid = integer(m, "id")?;
        if insured(c, pid, from, end)? {
            return Err(conflict(
                "Self-pay membership cannot overlap this household member’s insurance. Review coverage and dates.",
            ));
        }
        for item in &other {
            if own.is_some_and(|n| item["id"] == n)
                || !matches!(
                    item["status"].as_str(),
                    Some("offered" | "signed" | "active" | "ended")
                )
            {
                continue;
            }
            let s = &item["snapshot"];
            if !matches!(item["status"].as_str(), Some("active" | "ended"))
                && date(s, "valid_through")? < today
            {
                continue;
            }
            if from <= date(s, "through")?
                && end >= date(s, "start")?
                && item["selection"]["member_ids"]
                    .as_array()
                    .is_some_and(|a| a.contains(&m["id"]))
                && ending::holds(c, item, pid, from)?
            {
                return Err(conflict(
                    "A member already has an overlapping offer or term. Review it before continuing.",
                ));
            }
        }
    }
    choice(q, "billing", &["once", "monthly"])?;
    let total = integer(&household, "price_cents")?;
    let count = if q["billing"] == "monthly" {
        if months < 2 {
            return Err(bad("Use a single payment for a one-month term."));
        }
        months
    } else {
        1
    };
    let schedule = payment_plans::build_schedule(from, "monthly", count, total, 0)?;
    Ok(
        json!({"plan_id":id,"code":d["code"],"name":d["name"],"edition":p["edition"],"plan_digest":sha256_hex(&d.to_string()),"household":household,"start":from,"through":end,"valid_through":until,"billing":q["billing"],"schedule":schedule}),
    )
}
pub(super) fn require_current(c: &Connection, r: &Value) -> ApiResult<()> {
    if proposal(c, &r["selection"], Some(integer(r, "id")?))? != r["snapshot"] {
        return Err(conflict(
            "Membership details changed. Prepare a fresh offer.",
        ));
    }
    Ok(())
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let s = proposal(&c, &v, None)?;
    audit(
        &c,
        "review_membership",
        "patients",
        integer(&v, "patient_id")?,
    )?;
    Ok(Json(
        json!({"snapshot":s,"digest":sha256_hex(&s.to_string())}),
    ))
}
async fn offer(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["selection", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, OFFER, &v)?;
    if let Some(x) = prior {
        return Ok(Json(x));
    }
    let s = proposal(&tx, &v["selection"], None)?;
    if text(&v, "digest")? != sha256_hex(&s.to_string()) {
        return Err(conflict("Review the household and terms again."));
    }
    let saved = create(
        &tx,
        OFFER,
        json!({"patient_id":v["selection"]["patient_id"],"selection":v["selection"],"snapshot":s,"status":"offered","events":[],
   "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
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
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut r = on_patient(&tx, integer(&v, "patient_id")?, OFFER, integer(&v, "id")?)?;
    check_revision(&r, &v)?;
    if !matches!(r["status"].as_str(), Some("signed" | "offered")) {
        return Err(conflict("Check the current agreement status."));
    }
    transition(
        &tx,
        OFFER,
        &mut r,
        json!({"status":"withdrawn","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(r))
}
fn personal(r: &Value) -> bool {
    let h = &r["snapshot"]["household"];
    h["guarantor_id"] == r["patient_id"] && h["members"].as_array().is_some_and(|a| a.len() == 1)
}
fn authorized(c: &Connection, r: &Value) -> ApiResult<Value> {
    let q = &r["selection"];
    let s = &r["snapshot"];
    let p = record(c, PLAN, integer(s, "plan_id")?)?;
    let d = &p["definition"];
    let people = roster(c, integer(r, "patient_id")?, &q["member_ids"], d)?;
    if people != s["household"] || sha256_hex(&d.to_string()) != s["plan_digest"] {
        return Err(conflict(
            "Check the household and original agreement before sharing.",
        ));
    }
    let terms = list(c, TERM)?;
    let members = people["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let ended = terms
                .iter()
                .find(|t| t["offer_id"] == r["id"] && t["patient_id"] == m["id"])
                .and_then(|t| t.get("ended_on"));
            json!({"name":m["name"],"price_cents":m["price_cents"],"ended_on":ended})
        })
        .collect::<Vec<_>>();
    let mut terms = json!({});
    for k in [
        "name",
        "code",
        "terms",
        "months",
        "cap_cents",
        "default_bps",
        "groups",
        "price_cents",
        "family_cents",
    ] {
        terms[k] = d[k].clone();
    }
    terms["sites"] = json!(
        d["sites"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| json!({"name":o["name"]}))
            .collect::<Vec<_>>()
    );
    if !d["schedule"].is_null() {
        terms["schedule"] =
            json!({"name":d["schedule"]["name"],"revision":d["schedule"]["revision"]});
    }
    let mut doc = json!({"id":r["id"],"revision":r["revision"],"status":r["status"],"edition":s["edition"],"terms":terms,"signer_name":people["signer_name"],"members":members,"total_cents":people["price_cents"],
    "start":s["start"],"through":s["through"],"valid_through":s["valid_through"],"schedule":s["schedule"],"billing":s["billing"]});
    if let Some(id) = r["decision_id"].as_i64() {
        let x = on_patient(c, integer(r, "patient_id")?, DECISION, id)?;
        if x["offer_id"] != r["id"] || x["agreement_digest"] != sha256_hex(&s.to_string()) {
            return Err(conflict("Review the original signature."));
        }
        doc["decision"] = json!({"choice":x["choice"],"name":x["signer_name"],"received":x["created_at"],"channel":x["channel"]});
    }
    Ok(doc)
}
fn normalized(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn decide(c: &Connection, mut r: Value, v: &Value, paper: Option<&str>) -> ApiResult<Value> {
    check_revision(&r, v)?;
    if r["status"] != "offered" || v["id"] != r["id"] {
        return Err(conflict("Review this offer again."));
    }
    if v["confirm"] != true {
        return Err(bad("Confirm the decision."));
    }
    require_current(c, &r)?;
    choice(v, "choice", &["signed", "declined"])?;
    let signer = text(v, "signer_name")?;
    if signer.len() > 300
        || signer.chars().any(char::is_control)
        || normalized(signer) != normalized(text(&r["snapshot"]["household"], "signer_name")?)
    {
        return Err(bad("Use the responsible person’s full name as recorded."));
    }
    let mut decision = json!({"patient_id":r["patient_id"],"offer_id":r["id"],"offer_revision":r["revision"],"choice":v["choice"],"signer_name":signer,
  "agreement_digest":sha256_hex(&r["snapshot"].to_string()),"channel":if paper.is_some(){"paper"}else{"portal"}});
    if let Some(fp) = paper {
        let reference = text(v, "reference")?;
        if reference.len() > 140 || reference.chars().any(char::is_control) {
            return Err(bad("Use a short signed form reference."));
        }
        decision["reference"] = json!(reference);
        decision["fingerprint"] = json!(fp);
        decision["request_id"] = v["request_id"].clone();
    }
    let signed = create(c, DECISION, decision)?;
    r["decision_id"] = signed["id"].clone();
    transition(
        c,
        OFFER,
        &mut r,
        json!({"status":signed["choice"],"decision_id":signed["id"]}),
    )?;
    Ok(signed)
}
async fn record_choice(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "id",
            "revision",
            "choice",
            "signer_name",
            "reference",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, DECISION, &v)?;
    if let Some(x) = prior {
        return Ok(Json(x));
    }
    let r = on_patient(&tx, integer(&v, "patient_id")?, OFFER, integer(&v, "id")?)?;
    let saved = decide(&tx, r, &v, Some(&fp))?;
    tx.commit()?;
    Ok(Json(saved))
}
async fn copy(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "id", "revision"])?;
    let c = lock(&db)?;
    let id = integer(&v, "id")?;
    let r = on_patient(&c, integer(&v, "patient_id")?, OFFER, id)?;
    check_revision(&r, &v)?;
    if r["status"] == "withdrawn" {
        return Err(conflict("The offer has been withdrawn."));
    }
    if r["status"] == "offered" {
        require_current(&c, &r)?
    }
    let doc = authorized(&c, &r)?;
    auth::permissions::guard(&c, OFFER, Some(id), &r)?;
    audit(&c, "print_membership", OFFER, id)?;
    Ok(Json(doc))
}
pub(crate) fn release(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    if v["membership_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "membership_id")?;
    let r = on_patient(c, pid, OFFER, id)?;
    if !personal(&r) || r["status"] != "offered" {
        return Err(conflict(
            "Use a paper agreement for a family offer. Choose one current personal offer for the portal.",
        ));
    }
    require_current(c, &r)?;
    audit(c, "release_membership", OFFER, id)?;
    Ok(json!({"id":id,"revision":r["revision"],"digest":sha256_hex(&r["snapshot"].to_string())}))
}
fn scoped(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    let id = scope["id"]
        .as_i64()
        .ok_or_else(|| conflict("Ask for a new membership offer."))?;
    let r = on_patient(c, pid, OFFER, id)?;
    if !personal(&r) || scope["digest"] != sha256_hex(&r["snapshot"].to_string()) {
        return Err(conflict("Review the original personal offer."));
    }
    Ok(r)
}
pub(crate) fn view(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    if scope.is_null() {
        return Ok(Value::Null);
    }
    let r = scoped(c, pid, scope)?;
    let can_read = if r["status"] == "offered" {
        r["revision"] == scope["revision"] && require_current(c, &r).is_ok()
    } else if r["status"] != "withdrawn" && r["decision_id"].is_i64() {
        let x = on_patient(c, pid, DECISION, integer(&r, "decision_id")?)?;
        x["channel"] == "portal" && x["offer_revision"] == scope["revision"]
    } else {
        false
    };
    if !can_read {
        return Ok(Value::Null);
    }
    match authorized(c, &r) {
        Err(ApiError(StatusCode::CONFLICT, _)) => Ok(Value::Null),
        other => other,
    }
}
pub(crate) fn respond(c: &Connection, pid: i64, scope: &Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &[
            "action",
            "id",
            "revision",
            "choice",
            "signer_name",
            "confirm",
        ],
    )?;
    let r = scoped(c, pid, scope)?;
    if r["revision"] != scope["revision"] {
        return Err(conflict("Review the current membership status."));
    }
    decide(c, r, v, None)?;
    Ok(())
}
