//! Nonblocking schedule advisories for configured benefit rules. Keep the
//! preview and move summary free of financial and clinical record details.
use super::*;
use std::collections::BTreeSet;
pub(crate) const REVIEW: &str = "visit_limit_reviews";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/coverage-visits.js",
            asset(
                "text/javascript",
                include_str!("../../static/coverage-visits.js"),
            ),
        )
        .route("/api/benefits/visit", post(preview))
        .route("/api/benefits/schedule", post(schedule))
        .route("/api/benefits/action", post(review))
}
struct Context {
    enrollment: Vec<Value>,
    calendar: Vec<Value>,
    reviews: Vec<Value>,
    appointments: Vec<Value>,
    configured: bool,
}
impl Context {
    fn load(c: &Connection) -> ApiResult<Self> {
        let configured = !list(c, limits::EDITION)?.is_empty();
        Ok(Self {
            enrollment: if configured {
                list(c, "enrollments")?
            } else {
                Vec::new()
            },
            calendar: if configured {
                list(c, POLICY)?
            } else {
                Vec::new()
            },
            reviews: list(c, REVIEW)?,
            appointments: list(c, "appointments")?,
            configured,
        })
    }
    fn evaluate(
        &self,
        c: &Connection,
        pid: i64,
        service: NaiveDateTime,
        ids: &[i64],
        exclude: Option<i64>,
    ) -> ApiResult<Value> {
        let day = service.date();
        let mut plans = 0;
        let mut tested = BTreeSet::new();
        let mut flags = BTreeSet::new();
        let mut messages = BTreeSet::new();
        let mut next = BTreeSet::new();
        let mut evidence = Vec::new();
        let mut selected = Vec::new();
        let mut seen = BTreeSet::new();
        for id in ids {
            if !seen.insert(*id) {
                return Err(bad("Select each service only once."));
            }
            let p = on_patient(c, pid, "procedures", *id)?;
            if matches!(p["status"].as_str(), Some("planned" | "accepted")) {
                selected.push(p);
            }
        }
        if self.configured && !selected.is_empty() {
            for e in self.enrollment.iter().filter(|x| x["patient_id"] == pid) {
                if !finance::coverage_contains(e, day)? {
                    continue;
                }
                let month = latest(&self.calendar, &json!({"id":e["plan_id"]}))
                    .and_then(|v| v["terms"]["renewal_month"].as_u64())
                    .unwrap_or(1) as u32;
                let Some(mut rules) = limits::Limits::load(c, e, day, period(month, day)?, true)?
                else {
                    continue;
                };
                plans += 1;
                let mut included = seen.clone();
                // Earlier *scheduled* work may also use a frequency allowance. Count
                // the service once, separately from completed work on a claim.
                for earlier in self.appointments.iter().filter(|a| {
                    a["patient_id"] == pid
                        && a["status"] == "scheduled"
                        && a["id"].as_i64() != exclude
                }) {
                    let when = timestamp(earlier, "start")?;
                    if when >= service || !finance::coverage_contains(e, when.date())? {
                        continue;
                    }
                    for id in service_ids(earlier)? {
                        if !included.insert(id) {
                            continue;
                        }
                        let p = on_patient(c, pid, "procedures", id)?;
                        if matches!(p["status"].as_str(), Some("planned" | "accepted")) {
                            rules.tentative(&p, when.date())?;
                        }
                    }
                }
                for p in &selected {
                    let id = integer(p, "id")?;
                    let result = rules.scheduling(p)?;
                    if !result.is_null() {
                        tested.insert(id);
                        evidence.push(json!([e["id"], p["code"], p["tooth"], id, &result]));
                        if result["blocked"] == true || result["review_needed"] == true {
                            flags.insert(id);
                            for category in result["causes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                            {
                                messages.insert(category.to_string());
                            }
                            for r in result["rules"].as_array().into_iter().flatten() {
                                if let Some(d) = r["next"].as_str() {
                                    next.insert(d.to_string());
                                }
                            }
                        } else {
                            rules.tentative(p, day)?;
                        }
                    } else {
                        rules.tentative(p, day)?;
                    }
                }
            }
        }
        let status = if !flags.is_empty() {
            "flagged"
        } else if !tested.is_empty() {
            "checked"
        } else {
            "none"
        };
        Ok(
            json!({"status":status,"tested":tested.len(),"flagged":flags.len(),"messages":messages,"dates":next,
        "day":day,"digest":sha256_hex(&json!([pid,service,ids,plans,evidence]).to_string())}),
        )
    }
    fn visit(&self, c: &Connection, a: &Value) -> ApiResult<Value> {
        let pid = integer(a, "patient_id")?;
        let id = integer(a, "id")?;
        let service = timestamp(a, "start")?;
        let assessment = self.evaluate(c, pid, service, &service_ids(a)?, Some(id))?;
        let p = record(c, "patients", pid)?;
        let digest = sha256_hex(
            &json!([
                id,
                assessment["digest"],
                a["provider"],
                a["operatory"],
                a["start"],
                a["end"],
                a["status"],
                p["name"]
            ])
            .to_string(),
        );
        let mut log = Vec::new();
        for item in self
            .reviews
            .iter()
            .rev()
            .filter(|x| x["patient_id"] == pid && x["appointment_id"] == id)
        {
            log.push(json!({"id":item["id"],"status":item["status"],"current":item["digest"]==digest,"actor":item["recorded_by"]["name"],"date":item["created_at"]}));
        }
        let status = log
            .first()
            .filter(|x| x["current"] == true)
            .map(|x| x["status"].clone())
            .unwrap_or(json!("open"));
        Ok(
            json!({"patient_id":pid,"name":p["name"],"appointment_id":id,"provider":a["provider"],"operatory":a["operatory"],"start":a["start"],
       "assessment":assessment,"status":status,"digest":digest,"history":log}),
        )
    }
}
fn service_ids(v: &Value) -> ApiResult<Vec<i64>> {
    if v["procedure_ids"].is_null() {
        return Ok(Vec::new());
    }
    serde_json::from_value::<Vec<i64>>(v["procedure_ids"].clone())
        .map_err(|_| bad("Check the selected services."))
}
pub(crate) fn moving(c: &Connection, a: &Value) -> ApiResult<Value> {
    let ids = service_ids(a)?;
    if ids.is_empty() {
        return Ok(Value::Null);
    }
    let review = Context::load(c)?.evaluate(
        c,
        integer(a, "patient_id")?,
        timestamp(a, "start")?,
        &ids,
        Some(integer(a, "id")?),
    )?;
    Ok(if review["status"] == "flagged" {
        review
    } else {
        Value::Null
    })
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["patient_id", "procedure_ids", "start", "appointment_id"],
    )?;
    let c = lock(&db)?;
    let pid = integer(&v, "patient_id")?;
    record(&c, "patients", pid)?;
    let ids = service_ids(&v)?;
    if ids.is_empty() || ids.len() > 100 {
        return Err(bad("Select 1–100 services."));
    }
    let exclude = workflow::linked(&c, &v, "appointment_id", "appointments")?
        .map(|a| integer(&a, "id"))
        .transpose()?;
    let report = Context::load(&c)?.evaluate(&c, pid, timestamp(&v, "start")?, &ids, exclude)?;
    audit(&c, "visit_benefit_check", "patients", pid)?;
    Ok(Json(report))
}
async fn schedule(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["from", "through"])?;
    let start = date(&v, "from")?;
    let end = date(&v, "through")?;
    if end < start || (end - start).num_days() > 30 {
        return Err(bad("Review up to 31 days at once."));
    }
    let c = lock(&db)?;
    let ctx = Context::load(&c)?;
    let mut rows = Vec::new();
    let mut visits = 0;
    let mut attached = 0;
    for a in ctx
        .appointments
        .iter()
        .filter(|x| x["status"] == "scheduled")
    {
        let day = timestamp(a, "start")?.date();
        if day < start || day > end {
            continue;
        }
        visits += 1;
        if service_ids(a)?.is_empty() {
            continue;
        }
        attached += 1;
        if !ctx.configured {
            continue;
        }
        let report = ctx.visit(&c, a)?;
        if report["assessment"]["status"] != "none"
            || report["history"].as_array().is_some_and(|x| !x.is_empty())
        {
            rows.push(report);
        }
    }
    rows.sort_by_key(|r| r["start"].as_str().unwrap_or_default().to_string());
    audit(&c, "schedule_benefit_check", "appointments", 0)?;
    Ok(Json(
        json!({"visits":visits,"attached":attached,"rows":rows,"configured":ctx.configured}),
    ))
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "appointment_id",
            "status",
            "previous_id",
            "digest",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(old) = old {
        return Ok(Json(old));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "appointment_id")?;
    let a = on_patient(&tx, pid, "appointments", id)?;
    let live = Context::load(&tx)?.visit(&tx, &a)?;
    if live["digest"] != v["digest"]
        || a["status"] != "scheduled"
        || live["history"][0]["id"] != v["previous_id"]
        || live["assessment"]["status"] != "flagged"
    {
        return Err(conflict(
            "The visit, review or coverage check changed. Refresh the list.",
        ));
    }
    choice(&v, "status", &["open", "discuss", "verified", "informed"])?;
    if v["status"] == live["status"] {
        return Err(bad("Choose a different follow-up status."));
    }
    let entry = create(
        &tx,
        REVIEW,
        json!({"patient_id":pid,"appointment_id":id,"digest":v["digest"],"status":v["status"],
    "previous_id":v["previous_id"],"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(entry))
}
