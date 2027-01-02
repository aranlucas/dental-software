//! Importing a reply or confirming dated eligibility leaves all plan terms
//! alone. Reconciliation is a separate, signed billing workflow.
use super::*;
use axum::extract::Query;
use insurance_verification as verification;
use serde::Deserialize;
use std::collections::BTreeMap;
use workflow::{check_revision, create, object, transition};
mod message;
pub(crate) mod reconcile;
mod selection;
const QUERY: &str = "eligibility_inquiries";
const REPLY: &str = "eligibility_replies";
pub(super) const RECORDS: &[&str] = &[QUERY, REPLY];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(reconcile::routes())
        .route(
            "/eligibility.js",
            asset("text/javascript", include_str!("../static/eligibility.js")),
        )
        .route(
            "/eligibility.css",
            asset("text/css", include_str!("../static/eligibility.css")),
        )
        .route("/api/eligibility/queue", get(queue))
        .route("/api/eligibility/prepare", post(prepare))
        .route("/api/eligibility/{id}/import", post(import))
        .route("/api/eligibility/{id}/review", post(review))
        .route("/api/eligibility/{id}/retire", post(retire))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    date_from: String,
    date_to: String,
    patient_id: Option<i64>,
}
fn settings(c: &Connection, expected: &Value) -> ApiResult<Value> {
    let plan = &expected["plan"];
    if plan["is_medical"] == true {
        return Err(bad("Dental plans only"));
    }
    let profile = list(c, exchange::PROFILE)?
        .into_iter()
        .rfind(|f| f["plan_id"] == plan["id"])
        .filter(|f| {
            f["format"] != "837P"
                && f["carrier"] == plan["carrier"]
                && f["plan_name"] == plan["plan_name"]
        })
        .ok_or_else(|| {
            bad("An administrator needs to add a matching test payer profile in Claim files")
        })?;
    let mut result = json!({"profile_id":profile["id"]});
    for k in [
        "sender",
        "receiver",
        "payer_id",
        "billing_npi",
        "organization",
    ] {
        result[k] = profile["values"][k].clone();
    }
    Ok(result)
}
fn active<'a>(all: &'a [Value], enrollment: i64, service: &str) -> Option<&'a Value> {
    all.iter().rfind(|q| {
        q["enrollment_id"] == enrollment
            && q["service_date"] == service
            && matches!(q["status"].as_str(), Some("prepared" | "review"))
    })
}
fn identity(expected: &Value) -> ApiResult<()> {
    let p = &expected["patient_identity"];
    canonical_day(text(p, "dob")?)
        .map_err(|_| bad("Check the date of birth on the patient record"))?;
    exchange::validation::checked(
        text(&expected["enrollment"], "subscriber_id")?,
        "member ID",
        80,
    )?;
    exchange::validation::checked(text(&expected["plan"], "carrier")?, "carrier", 60)
}
fn scope(c: &Connection, id: i64, service: NaiveDate) -> ApiResult<Value> {
    let s = verification::snapshot(c, "eligibility", id)?;
    if !finance::coverage_contains(&s["enrollment"], service)? {
        return Err(conflict("Coverage does not include this service date"));
    }
    if date(&s["patient_identity"], "dob")? > service {
        return Err(bad("The date of birth is after this service date"));
    }
    Ok(s)
}
async fn queue(State(db): State<Db>, Query(f): Query<Filter>) -> ApiResult<Json<Value>> {
    let from = canonical_day(&f.date_from)?;
    let to = canonical_day(&f.date_to)?;
    if from > to || (to - from).num_days() > 31 {
        return Err(bad("Choose up to 32 calendar days"));
    }
    let c = lock(&db)?;
    let mut visits: BTreeMap<(String, i64), Vec<String>> = BTreeMap::new();
    if let Some(pid) = f.patient_id {
        record(&c, "patients", pid)?;
        visits.entry((f.date_from.clone(), pid)).or_default();
    } else {
        for a in list(&c, "appointments")?
            .iter()
            .filter(|a| !matches!(a["status"].as_str(), Some("cancelled" | "broken")))
        {
            let time = timestamp(a, "start")?;
            if time.date() >= from && time.date() <= to {
                visits
                    .entry((time.date().to_string(), integer(a, "patient_id")?))
                    .or_default()
                    .push(time.format("%H:%M").to_string())
            }
        }
    }
    let inquiries = list(&c, QUERY)?;
    let reviews = list(&c, "insurance_verifications")?;
    let enrollments = list(&c, "enrollments")?;
    let mut results = vec![];
    for ((service, pid), times) in visits {
        let date = canonical_day(&service)?;
        let mut found = false;
        for enrollment in enrollments.iter().filter(|e| e["patient_id"] == pid) {
            if !finance::coverage_contains(enrollment, date)? {
                continue;
            }
            let id = integer(enrollment, "id")?;
            let snapshot = verification::snapshot(&c, "eligibility", id)?;
            let plan = &snapshot["plan"];
            if plan["is_medical"] == true {
                continue;
            }
            found = true;
            let last = verification::for_date(&reviews, "eligibility", id, date);
            let status = verification::review_state(last, &snapshot, date);
            let open = active(&inquiries, id, &service);
            let (profile_issue, profile_id) = match identity(&snapshot)
                .and_then(|_| settings(&c, &snapshot))
            {
                Ok(route) => (String::new(), route["profile_id"].clone()),
                Err(e)
                    if matches!(e.0, StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY) =>
                {
                    (e.1, Value::Null)
                }
                Err(e) => return Err(e),
            };
            let digest = sha256_hex(&snapshot.to_string());
            results.push(json!({"patient_id":pid,"name":snapshot["patient_identity"]["name"],"dob":snapshot["patient_identity"]["dob"],"member":enrollment["subscriber_id"],
         "subscriber":enrollment["subscriber_name"],"relationship":enrollment["relationship"],"enrollment_id":id,"carrier":plan["carrier"],"plan_name":plan["plan_name"],
         "service_date":service,"times":times,"status":status,"profile_id":profile_id,"issue":profile_issue,"snapshot_digest":digest,
         "last_review_id":last.map(|e|&e["id"]),"inquiry_id":open.map(|q|&q["id"]),"stale":open.is_some_and(|q|q["snapshot_digest"]!=digest||q["route"]["profile_id"]!=profile_id)}));
        }
        if !found {
            let p = record(&c, "patients", pid)?;
            results.push(json!({"patient_id":pid,"name":p["name"],"service_date":service,"times":times,"status":"missing coverage","issue":"No dated dental coverage on file"}))
        }
    }
    Ok(Json(json!(results)))
}
async fn prepare(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "patient_id",
            "enrollment_id",
            "service_date",
            "snapshot_digest",
            "profile_id",
            "given",
            "family",
            "last_review_id",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad(
            "Review the patient and demo payer before preparing a test file",
        ));
    }
    let service = canonical_day(text(&v, "service_date")?)?;
    for (k, max) in [("given", 35), ("family", 60)] {
        exchange::validation::checked(text(&v, k)?, k, max)?
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(q) = cashier::previous(&tx, QUERY, &v)? {
        return Ok(Json(q));
    }
    let id = integer(&v, "enrollment_id")?;
    let pid = integer(&v, "patient_id")?;
    let all = list(&tx, QUERY)?;
    if active(&all, id, &service.to_string()).is_some() {
        return Err(conflict(
            "An inquiry is already open for this date and member",
        ));
    }
    let s = scope(&tx, id, service)?;
    let patient = &s["patient_identity"];
    identity(&s)?;
    let route = settings(&tx, &s)?;
    let reviews = list(&tx, "insurance_verifications")?;
    let last = verification::for_date(&reviews, "eligibility", id, service);
    if patient["id"] != pid
        || sha256_hex(&s.to_string()) != v["snapshot_digest"]
        || route["profile_id"] != v["profile_id"]
        || last.map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["last_review_id"]
    {
        return Err(conflict(
            "Profile, patient, enrollment, benefits or review changed. Refresh first.",
        ));
    }
    let n = all.len() + 1;
    let now = Local::now();
    let mut inquiry = json!({"patient_id":pid,"enrollment_id":id,"service_date":service,"snapshot_digest":v["snapshot_digest"],"route":route,"request":v,
  "carrier":s["plan"]["carrier"],"plan_name":s["plan"]["plan_name"],"member":s["enrollment"]["subscriber_id"],"relationship":s["enrollment"]["relationship"],
  "name":patient["name"],"dob":patient["dob"],"given":text(&v,"given")?,"family":text(&v,"family")?,"last_review_id":v["last_review_id"],
  "status":"prepared","events":[],"date":now.format("%Y%m%d").to_string(),"time":now.format("%H%M").to_string(),"control":n,"trace":format!("DENT-{n:09}")});
    let content = message::encode(&inquiry)?;
    inquiry["content"] = json!(content);
    let q = create(&tx, QUERY, inquiry)?;
    tx.commit()?;
    Ok(Json(q))
}
fn current(c: &Connection, q: &Value) -> ApiResult<Value> {
    let id = integer(q, "enrollment_id")?;
    let service = date(q, "service_date")?;
    let s = scope(c, id, service)?;
    let reviews = list(c, "insurance_verifications")?;
    let last = verification::for_date(&reviews, "eligibility", id, service);
    if sha256_hex(&s.to_string()) != q["snapshot_digest"]
        || settings(c, &s)? != q["route"]
        || last.map(|x| &x["id"]).unwrap_or(&Value::Null) != &q["last_review_id"]
    {
        return Err(conflict(
            "Insurance, profile or review changed. Retire this inquiry and start a fresh one.",
        ));
    }
    Ok(s)
}
async fn import(
    State(db): State<Db>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["content", "revision", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut q = record(&tx, QUERY, id)?;
    check_revision(&q, &v)?;
    if q["status"] != "prepared" || v["confirm"] != true {
        return Err(conflict(
            "Choose a pending inquiry and confirm a fictional test file",
        ));
    }
    current(&tx, &q)?;
    let mut parsed = message::parse(
        &q,
        v["content"]
            .as_str()
            .ok_or_else(|| bad("Choose a test 271 file"))?,
    )?;
    if list(&tx, REPLY)?
        .iter()
        .any(|a| a["digest"] == parsed["digest"])
    {
        return Err(conflict("This response already exists"));
    }
    parsed["patient_id"] = q["patient_id"].clone();
    parsed["inquiry_id"] = q["id"].clone();
    let result = create(&tx, REPLY, parsed)?;
    q["response_id"] = result["id"].clone();
    transition(
        &tx,
        QUERY,
        &mut q,
        json!({"status":"review","note":"271 imported for review"}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["response_id", "revision", "status", "note", "confirm"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut q = record(&tx, QUERY, id)?;
    check_revision(&q, &v)?;
    if q["status"] != "review" || v["response_id"] != q["response_id"] || v["confirm"] != true {
        return Err(conflict("Review the current payer response first"));
    }
    let reply = record(&tx, REPLY, integer(&v, "response_id")?)?;
    let status = text(&v, "status")?;
    if !matches!(
        (reply["indication"].as_str(), status),
        (Some("active"), "verified") | (Some("inactive"), "not_eligible") | (_, "needs_follow_up")
    ) {
        return Err(bad(
            "Select a result consistent with the response, or request follow-up",
        ));
    }
    let expected = current(&tx, &q)?;
    let target_id = integer(&q, "enrollment_id")?;
    let history = list(&tx, "insurance_verifications")?;
    let last = code_rules::latest(&history, "eligibility", target_id);
    let revision = last.map_or(0, |e| e["revision"].as_i64().unwrap_or(0));
    let service = date(&q, "service_date")?;
    let reviewed = Local::now().date_naive();
    let from = service.min(reviewed);
    let input=serde_json::from_value(json!({"scope":"eligibility","target_id":target_id,"revision":revision,"expected":expected,"status":status,"source":"document","note":text(&v,"note")?,
 "assignee_id":last.map(|v|&v["assignee"]["id"]),"verified_on":(status=="verified").then_some(from),"valid_through":(status=="verified").then_some(service)})).map_err(|_|bad("Invalid review data"))?;
    let item = verification::record_review(&tx, input, Some((integer(&reply, "id")?, service)))?;
    q["verification_id"] = item["id"].clone();
    transition(
        &tx,
        QUERY,
        &mut q,
        json!({"status":"reviewed","note":status}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
async fn retire(
    State(db): State<Db>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "note"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut q = record(&tx, QUERY, id)?;
    check_revision(&q, &v)?;
    if !matches!(q["status"].as_str(), Some("prepared" | "review")) {
        return Err(conflict("This inquiry was already closed"));
    }
    transition(
        &tx,
        QUERY,
        &mut q,
        json!({"status":"retired","note":text(&v,"note")?}),
    )?;
    tx.commit()?;
    Ok(Json(q))
}
