//! Manual insurance review history and appointment-driven work queue.
use super::*;
use axum::extract::Query;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
    scope: String,
    target_id: i64,
    revision: i64,
    expected: Value,
    status: String,
    source: String,
    note: String,
    assignee_id: Option<i64>,
    verified_on: Option<String>,
    valid_through: Option<String>,
}
fn with_revisions(
    target: Value,
    scope: &str,
    benefits: &[Value],
    exclusions: &[Value],
    limits: &[Value],
) -> Value {
    let target = benefits::limits::stamp(target, scope, limits);
    let mut target = insurance_benefits::with_revision(target, scope, benefits);
    if let Some(event) = exclusions
        .iter()
        .filter(|e| e["scope"] == scope && e["target_id"] == target["id"])
        .max_by_key(|e| e["revision"].as_i64().unwrap_or(0))
    {
        target["exclusion_version_id"] = event["id"].clone();
    }
    target
}
pub(super) fn snapshot(c: &Connection, scope: &str, id: i64) -> ApiResult<Value> {
    let versions = list(c, "insurance_benefit_versions")?;
    let exclusions = list(c, "insurance_exclusion_versions")?;
    let limits = list(c, benefits::limits::EDITION)?;
    match scope {
        "benefits" => Ok(with_revisions(
            benefits::stamp(
                record(c, "insurance_plans", id)?,
                &list(c, benefits::POLICY)?,
                &list(c, benefits::categories::VERSION)?,
                &list(c, benefits::substitutions::VERSION)?,
                &list(c, benefits::contracts::VERSION)?,
            ),
            "plan",
            &versions,
            &exclusions,
            &limits,
        )),
        "eligibility" => {
            let e = with_revisions(
                record(c, "enrollments", id)?,
                "enrollment",
                &versions,
                &exclusions,
                &limits,
            );
            let p = with_revisions(
                benefits::stamp(
                    record(c, "insurance_plans", integer(&e, "plan_id")?)?,
                    &list(c, benefits::POLICY)?,
                    &list(c, benefits::categories::VERSION)?,
                    &list(c, benefits::substitutions::VERSION)?,
                    &list(c, benefits::contracts::VERSION)?,
                ),
                "plan",
                &versions,
                &exclusions,
                &limits,
            );
            let patient = record(c, "patients", integer(&e, "patient_id")?)?;
            Ok(eligibility_context(&e, &p, &patient))
        }
        _ => Err(bad("Scope must be benefits or eligibility")),
    }
}
fn eligibility_context(e: &Value, p: &Value, patient: &Value) -> Value {
    json!({"enrollment":e,"plan":p,"patient_identity":{"id":patient["id"],"name":patient["name"],"dob":patient["dob"]}})
}
fn assignees(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut stmt = c.prepare("SELECT id,display_name,role FROM staff WHERE active=1 AND role IN ('admin','billing','receptionist') ORDER BY display_name,id")?;
    Ok(stmt.query_map([], |r| Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"role":r.get::<_,String>(2)?})))?.collect::<Result<Vec<_>,_>>()?)
}
pub(super) async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Review>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let result = record_review(&tx, q, None)?;
    tx.commit()?;
    Ok(Json(result))
}
pub(super) fn record_review(
    tx: &Connection,
    q: Review,
    response: Option<(i64, NaiveDate)>,
) -> ApiResult<Value> {
    if q.revision < 0
        || ![
            "pending",
            "in_progress",
            "verified",
            "not_eligible",
            "needs_follow_up",
        ]
        .contains(&q.status.as_str())
        || !["phone", "payer_portal", "document", "other", "internal"].contains(&q.source.as_str())
        || q.note.trim().is_empty()
        || q.note.len() > 4000
    {
        return Err(bad(
            "Choose a status/source and provide a note of 1–4000 bytes",
        ));
    }
    if q.scope == "benefits" && q.status == "not_eligible" {
        return Err(bad("Patient eligibility is separate from plan benefits"));
    }
    if q.status == "verified" {
        if q.source == "internal" {
            return Err(bad(
                "Verified reviews require an external information source",
            ));
        }
        let from = canonical_day(
            q.verified_on
                .as_deref()
                .ok_or_else(|| bad("Verification date required"))?,
        )?;
        let through = canonical_day(
            q.valid_through
                .as_deref()
                .ok_or_else(|| bad("Valid-through date required"))?,
        )?;
        if from > Local::now().date_naive() || through < from {
            return Err(bad(
                "Verification cannot be future-dated and validity must be ordered",
            ));
        }
    } else if q.verified_on.is_some() || q.valid_through.is_some() {
        return Err(bad("Only verified reviews may have validity dates"));
    }
    let current = snapshot(tx, &q.scope, q.target_id)?;
    if current != q.expected {
        return Err(conflict(
            "Insurance details changed; reload before recording review",
        ));
    }
    let events = list(tx, "insurance_verifications")?;
    let latest = code_rules::latest(&events, &q.scope, q.target_id);
    if latest.and_then(|e| e["revision"].as_i64()).unwrap_or(0) != q.revision {
        return Err(conflict("Verification changed; reload before saving"));
    }
    let assigned = if let Some(id) = q.assignee_id {
        Some(
            assignees(tx)?
                .into_iter()
                .find(|s| s["id"] == id)
                .ok_or_else(|| {
                    bad("Assignee must be active staff with insurance verification permission")
                })?,
        )
    } else {
        None
    };
    let actor = auth::actor_snapshot();
    let revision = q
        .revision
        .checked_add(1)
        .ok_or_else(|| bad("Revision limit"))?;
    let mut data = json!({"scope":q.scope,"target_id":q.target_id,"revision":revision,"previous_id":latest.map(|e|e["id"].clone()),"snapshot":current,"status":q.status,"source":q.source,"note":q.note.trim(),"assignee":assigned,"verified_on":q.verified_on,"valid_through":q.valid_through,"actor":actor,"verification_method":"staff_recorded","electronic_response":false});
    if let Some((id, day)) = response {
        data["electronic_response"] = json!(true);
        data["eligibility_response_id"] = json!(id);
        data["verification_method"] = json!("staff_reviewed_271");
        data["service_date"] = json!(day);
    }
    insert(tx, "insurance_verifications", data)
}
pub(super) fn validate(v: &Value) -> ApiResult<()> {
    choice(v, "scope", &["benefits", "eligibility"])?;
    if integer(v, "revision")? < 1 || integer(v, "target_id")? < 1 {
        return Err(bad("Invalid verification target/revision"));
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct QueueQuery {
    date_from: String,
    date_to: String,
    carrier: Option<String>,
    status: Option<String>,
    assignee: Option<i64>,
    offset: Option<usize>,
    limit: Option<usize>,
}
pub(super) fn for_date<'a>(
    events: &'a [Value],
    scope: &str,
    id: i64,
    service: NaiveDate,
) -> Option<&'a Value> {
    let date = service.to_string();
    events
        .iter()
        .filter(|e| {
            e["scope"] == scope
                && e["target_id"] == id
                && (e["electronic_response"] != true || e["service_date"] == date)
        })
        .max_by_key(|e| e["revision"].as_i64().unwrap_or(0))
}
pub(super) fn review_state(
    latest: Option<&Value>,
    expected: &Value,
    service: NaiveDate,
) -> &'static str {
    let Some(e) = latest else { return "pending" };
    if e["snapshot"] != *expected {
        return "changed";
    }
    if e["status"] == "verified" {
        let valid = e["verified_on"]
            .as_str()
            .and_then(|s| canonical_day(s).ok())
            .zip(
                e["valid_through"]
                    .as_str()
                    .and_then(|s| canonical_day(s).ok()),
            );
        return if valid.is_some_and(|(from, to)| service >= from && service <= to) {
            "verified"
        } else {
            "expired"
        };
    }
    match e["status"].as_str() {
        Some("in_progress") => "in_progress",
        Some("not_eligible") => "not_eligible",
        Some("needs_follow_up") => "needs_follow_up",
        _ => "pending",
    }
}
pub(super) struct ScheduleIndex {
    plans: HashMap<i64, Value>,
    patients: HashMap<i64, Value>,
    enrollments: Vec<Value>,
    events: Vec<Value>,
}
impl ScheduleIndex {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let benefit_versions = list(c, "insurance_benefit_versions")?;
        let exclusions = list(c, "insurance_exclusion_versions")?;
        let calendars = list(c, benefits::POLICY)?;
        let categories = list(c, benefits::categories::VERSION)?;
        let substitutions = list(c, benefits::substitutions::VERSION)?;
        let contracts = list(c, benefits::contracts::VERSION)?;
        let limits = list(c, benefits::limits::EDITION)?;
        let plans: HashMap<i64, Value> = list(c, "insurance_plans")?
            .into_iter()
            .map(|p| {
                (
                    p["id"].as_i64().unwrap(),
                    with_revisions(
                        benefits::stamp(p, &calendars, &categories, &substitutions, &contracts),
                        "plan",
                        &benefit_versions,
                        &exclusions,
                        &limits,
                    ),
                )
            })
            .collect();
        let patients: HashMap<i64, Value> = list(c, "patients")?
            .into_iter()
            .map(|p| (p["id"].as_i64().unwrap(), p))
            .collect();
        let enrollments: Vec<_> = list(c, "enrollments")?
            .into_iter()
            .map(|e| with_revisions(e, "enrollment", &benefit_versions, &exclusions, &limits))
            .collect();
        let events = list(c, "insurance_verifications")?;
        Ok(Self {
            plans,
            patients,
            enrollments,
            events,
        })
    }
    // Only the outcomes are needed in the preparation list. The evidence
    // token changes on corrected policies, enrollments and verification.
    pub(super) fn checks(&self, pid: i64, service: NaiveDate) -> ApiResult<Vec<Value>> {
        let mut results = vec![];
        let prefix = service.to_string();
        for e in self.enrollments.iter().filter(|r| r["patient_id"] == pid) {
            if service < date(e, "effective_date")?
                || e["end_date"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && prefix.as_str() > s)
            {
                continue;
            }
            let plan = self
                .plans
                .get(&integer(e, "plan_id")?)
                .ok_or_else(|| bad("Review the enrollment and plan."))?;
            let expected =
                eligibility_context(e, plan, self.patients.get(&pid).unwrap_or(&Value::Null));
            let eligible = for_date(&self.events, "eligibility", integer(e, "id")?, service);
            let terms = for_date(&self.events, "benefits", integer(plan, "id")?, service);
            results.push(json!({"eligibility":review_state(eligible,&expected,service),"benefits":review_state(terms,plan,service),
      "evidence":sha256_hex(&json!([expected,plan,eligible.map(|r|&r["id"]),terms.map(|r|&r["id"])]).to_string())}));
        }
        Ok(results)
    }
}
fn queue(c: &Connection, q: QueueQuery) -> ApiResult<Value> {
    let from = canonical_day(&q.date_from)?;
    let to = canonical_day(&q.date_to)?;
    if to < from || (to - from).num_days() > 89 {
        return Err(bad("Choose an ordered date range of at most 90 days"));
    }
    let filter = q.status.as_deref().unwrap_or("needs_review");
    if ![
        "all",
        "needs_review",
        "pending",
        "in_progress",
        "verified",
        "expired",
        "changed",
        "not_eligible",
        "needs_follow_up",
    ]
    .contains(&filter)
        || q.assignee.is_some_and(|n| n < 0)
    {
        return Err(bad("Invalid verification filter"));
    }
    let limit = q.limit.unwrap_or(25);
    let offset = q.offset.unwrap_or(0);
    if !(1..=100).contains(&limit) {
        return Err(bad("Page size must be 1–100"));
    }
    let ScheduleIndex {
        plans,
        patients,
        enrollments,
        events,
    } = ScheduleIndex::load(c)?;
    let mut rows: BTreeMap<(String, i64), Value> = BTreeMap::new();
    let mut missing = Vec::new();
    let mut appointments = list(c, "appointments")?;
    appointments.sort_by(|a, b| {
        a["start"]
            .as_str()
            .cmp(&b["start"].as_str())
            .then(a["id"].as_i64().cmp(&b["id"].as_i64()))
    });
    for a in appointments {
        if matches!(a["status"].as_str(), Some("cancelled" | "broken")) {
            continue;
        }
        let Some(start) = a["start"].as_str() else {
            continue;
        };
        let Some(prefix) = start.get(..10) else {
            continue;
        };
        let service = canonical_day(prefix)?;
        if service < from || service > to {
            continue;
        }
        let pid = integer(&a, "patient_id")?;
        let name = patients
            .get(&pid)
            .map(|p| p["name"].clone())
            .unwrap_or(Value::Null);
        let visit = json!({"appointment_id":a["id"],"patient_id":pid,"patient_name":name,"start":start,"status":a["status"]});
        let mut covered = false;
        for e in enrollments.iter().filter(|e| e["patient_id"] == pid) {
            if service < date(e, "effective_date")?
                || e["end_date"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && prefix > s)
            {
                continue;
            }
            covered = true;
            let Some(plan) = plans.get(&integer(e, "plan_id")?) else {
                continue;
            };
            if q.carrier.as_ref().is_some_and(|s| {
                !plan["carrier"]
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&s.to_lowercase())
            }) {
                continue;
            }
            for scope in ["benefits", "eligibility"] {
                let target = if scope == "benefits" { plan } else { e };
                let id = integer(target, "id")?;
                let expected = if scope == "benefits" {
                    plan.clone()
                } else {
                    eligibility_context(e, plan, patients.get(&pid).unwrap_or(&Value::Null))
                };
                let latest = code_rules::latest(&events, scope, id);
                let applicable = for_date(&events, scope, id, service);
                let status = review_state(applicable, &expected, service);
                let assigned = latest
                    .and_then(|e| e["assignee"]["id"].as_i64())
                    .unwrap_or(0);
                if q.assignee.is_some_and(|id| id != assigned)
                    || (filter == "needs_review" && status == "verified")
                    || (filter != "all" && filter != "needs_review" && filter != status)
                {
                    continue;
                }
                let row=rows.entry((scope.into(),id)).or_insert_with(||json!({"scope":scope,"target_id":id,"expected":expected,"revision":latest.and_then(|e|e["revision"].as_i64()).unwrap_or(0),"latest":latest,"carrier":plan["carrier"],"plan_name":plan["plan_name"],"patient_name":if scope=="eligibility"{name.clone()}else{Value::Null},"visits":[],"statuses":[]}));
                if !row["visits"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["appointment_id"] == a["id"])
                {
                    row["visits"].as_array_mut().unwrap().push(visit.clone());
                }
                if !row["statuses"].as_array().unwrap().contains(&json!(status)) {
                    row["statuses"].as_array_mut().unwrap().push(json!(status));
                }
            }
        }
        if !covered {
            missing.push(visit)
        }
    }
    let mut rows: Vec<Value> = rows.into_values().collect();
    rows.sort_by(|a, b| {
        a["visits"][0]["start"]
            .as_str()
            .cmp(&b["visits"][0]["start"].as_str())
            .then(a["scope"].as_str().cmp(&b["scope"].as_str()))
            .then(a["target_id"].as_i64().cmp(&b["target_id"].as_i64()))
    });
    let total = rows.len();
    Ok(
        json!({"rows":rows.into_iter().skip(offset).take(limit).collect::<Vec<_>>(),"total":total,"offset":offset,"limit":limit,"missing_coverage_count":missing.len(),"missing_coverage":missing.into_iter().take(100).collect::<Vec<_>>(),"assignees":assignees(c)?,"notice":"Staff-recorded insurance review. No electronic eligibility request or payment guarantee."}),
    )
}
pub(super) async fn work_queue(
    State(db): State<Db>,
    Query(q): Query<QueueQuery>,
) -> ApiResult<Json<Value>> {
    Ok(Json(queue(&*lock(&db)?, q)?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HistoryQuery {
    scope: String,
    target_id: i64,
}
pub(super) async fn history(
    State(db): State<Db>,
    Query(q): Query<HistoryQuery>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let expected = snapshot(&c, &q.scope, q.target_id)?;
    let mut events: Vec<Value> = list(&c, "insurance_verifications")?
        .into_iter()
        .filter(|e| e["scope"] == q.scope && e["target_id"] == q.target_id)
        .collect();
    events.sort_by_key(|e| std::cmp::Reverse(e["revision"].as_i64().unwrap_or(0)));
    Ok(Json(
        json!({"scope":q.scope,"target_id":q.target_id,"expected":expected,"events":events}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Db, Value, Value, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(
            &c,
            "patients",
            json!({"name":"Verification fixture"}),
        ));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Fixture carrier","plan_name":"Shared plan"}),
        ));
        let e = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_name":"Fixture","subscriber_id":"F1","effective_date":"2020-01-01"}),
        ));
        let today = Local::now().date_naive().to_string();
        ok(insert(
            &c,
            "appointments",
            json!({"patient_id":p["id"],"start":format!("{today}T09:00"),"end":format!("{today}T10:00")}),
        ));
        (Arc::new(Mutex::new(c)), p, plan, e)
    }
    fn current_queue(db: &Db) -> Value {
        let c = ok(lock(db));
        ok(queue(&c, query()))
    }
    fn query() -> QueueQuery {
        let day = Local::now().date_naive().to_string();
        QueueQuery {
            date_from: day.clone(),
            date_to: day,
            carrier: None,
            status: None,
            assignee: None,
            offset: None,
            limit: None,
        }
    }
    fn request(scope: &str, id: i64, expected: Value, revision: i64) -> Review {
        let day = Local::now().date_naive().to_string();
        Review {
            scope: scope.into(),
            target_id: id,
            revision,
            expected,
            status: "verified".into(),
            source: "phone".into(),
            note: "Staff reports payer call reference F1".into(),
            assignee_id: None,
            verified_on: Some(day.clone()),
            valid_through: Some(day),
        }
    }
    #[tokio::test]
    async fn benefits_and_eligibility_are_independent_revisioned_history() {
        let (db, _, plan, e) = fixture();
        let id = plan["id"].as_i64().unwrap();
        let before = current_queue(&db);
        assert_eq!(before["total"], 2);
        let Json(first) = ok(review(
            State(db.clone()),
            HeaderMap::new(),
            Json(request("benefits", id, plan.clone(), 0)),
        )
        .await);
        assert_eq!(first["revision"], 1);
        assert_eq!(first["electronic_response"], false);
        let rows = current_queue(&db);
        assert_eq!(rows["total"], 1);
        assert_eq!(rows["rows"][0]["scope"], "eligibility");
        assert!(
            review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request("benefits", id, plan.clone(), 0))
            )
            .await
            .is_err()
        );
        let eid = e["id"].as_i64().unwrap();
        let expected = {
            let c = ok(lock(&db));
            ok(snapshot(&c, "eligibility", eid))
        };
        let _ = ok(review(
            State(db.clone()),
            HeaderMap::new(),
            Json(request("eligibility", eid, expected, 0)),
        )
        .await);
        assert_eq!(current_queue(&db)["total"], 0);
        let mut followup = request("benefits", id, plan.clone(), 1);
        followup.status = "needs_follow_up".into();
        followup.verified_on = None;
        followup.valid_through = None;
        let Json(next) = ok(review(State(db.clone()), HeaderMap::new(), Json(followup)).await);
        assert_eq!(next["previous_id"], first["id"]);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "insurance_verifications")).len(), 3);
        assert!(ok(list(&c, "ledger")).is_empty());
        assert_eq!(
            ok(queue(&c, query()))["rows"][0]["statuses"][0],
            "needs_follow_up"
        );
    }
    #[tokio::test]
    async fn benefit_rule_versions_invalidate_only_affected_verification_snapshots() {
        let (db, _, plan, enrollment) = fixture();
        let pid = plan["id"].as_i64().unwrap();
        let eid = enrollment["id"].as_i64().unwrap();
        for (scope, id) in [("benefits", pid), ("eligibility", eid)] {
            let expected = {
                let c = ok(lock(&db));
                ok(snapshot(&c, scope, id))
            };
            let _ = ok(review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(scope, id, expected, 0)),
            )
            .await);
        }
        assert_eq!(current_queue(&db)["total"], 0);
        let save_request = serde_json::from_value(json!({"scope":"plan","target_id":pid,"revision":0,"expected":plan,"rules":[],"reason":"Document plan rule fallback"})).unwrap();
        let _ = ok(insurance_benefits::save_rules(
            State(db.clone()),
            HeaderMap::new(),
            Json(save_request),
        )
        .await);
        let changed = current_queue(&db);
        assert_eq!(changed["total"], 2);
        assert!(
            changed["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["statuses"][0] == "changed")
        );
        assert!(
            review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request("benefits", pid, plan.clone(), 1))
            )
            .await
            .is_err()
        );
        for (scope, id) in [("benefits", pid), ("eligibility", eid)] {
            let expected = {
                let c = ok(lock(&db));
                ok(snapshot(&c, scope, id))
            };
            let _ = ok(review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(scope, id, expected, 1)),
            )
            .await);
        }
        let save_request = serde_json::from_value(json!({"scope":"enrollment","target_id":eid,"revision":0,"expected":enrollment,"rules":[],"reason":"Document member rule fallback"})).unwrap();
        let _ = ok(insurance_benefits::save_rules(
            State(db.clone()),
            HeaderMap::new(),
            Json(save_request),
        )
        .await);
        let changed = current_queue(&db);
        assert_eq!(changed["total"], 1);
        assert_eq!(changed["rows"][0]["scope"], "eligibility");
        assert_eq!(changed["rows"][0]["statuses"][0], "changed");
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "insurance_plans", pid)), plan);
        assert_eq!(ok(record(&c, "enrollments", eid)), enrollment);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn exclusion_rule_versions_invalidate_only_affected_verification_snapshots() {
        let (db, _, plan, enrollment) = fixture();
        let pid = plan["id"].as_i64().unwrap();
        let eid = enrollment["id"].as_i64().unwrap();
        for (scope, id) in [("benefits", pid), ("eligibility", eid)] {
            let expected = {
                let c = ok(lock(&db));
                ok(snapshot(&c, scope, id))
            };
            let _ = ok(review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(scope, id, expected, 0)),
            )
            .await);
        }
        assert_eq!(current_queue(&db)["total"], 0);
        let save_request = serde_json::from_value(json!({"scope":"plan","target_id":pid,"revision":0,"expected":plan,"rules":[],"reason":"Document plan rule fallback"})).unwrap();
        let _ = ok(insurance_exclusions::save_rules(
            State(db.clone()),
            HeaderMap::new(),
            Json(save_request),
        )
        .await);
        let changed = current_queue(&db);
        assert_eq!(changed["total"], 2);
        assert!(
            changed["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["statuses"][0] == "changed")
        );
        assert!(
            review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request("benefits", pid, plan.clone(), 1))
            )
            .await
            .is_err()
        );
        for (scope, id) in [("benefits", pid), ("eligibility", eid)] {
            let expected = {
                let c = ok(lock(&db));
                ok(snapshot(&c, scope, id))
            };
            let _ = ok(review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(scope, id, expected, 1)),
            )
            .await);
        }
        let save_request = serde_json::from_value(json!({"scope":"enrollment","target_id":eid,"revision":0,"expected":enrollment,"rules":[],"reason":"Document member rule fallback"})).unwrap();
        let _ = ok(insurance_exclusions::save_rules(
            State(db.clone()),
            HeaderMap::new(),
            Json(save_request),
        )
        .await);
        let changed = current_queue(&db);
        assert_eq!(changed["total"], 1);
        assert_eq!(changed["rows"][0]["scope"], "eligibility");
        assert_eq!(changed["rows"][0]["statuses"][0], "changed");
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "insurance_plans", pid)), plan);
        assert_eq!(ok(record(&c, "enrollments", eid)), enrollment);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn validation_changed_context_expiry_and_assignment() {
        let (db, _, plan, _) = fixture();
        let id = plan["id"].as_i64().unwrap();
        for field in [
            "future",
            "inverted",
            "assignee",
            "internal",
            "not_eligible",
            "snapshot",
        ] {
            let mut q = request("benefits", id, plan.clone(), 0);
            match field {
                "future" => {
                    q.verified_on = Some("2999-01-01".into());
                    q.valid_through = Some("2999-12-31".into());
                }
                "inverted" => q.valid_through = Some("2000-01-01".into()),
                "assignee" => q.assignee_id = Some(1234),
                "internal" => q.source = "internal".into(),
                "not_eligible" => q.status = "not_eligible".into(),
                _ => q.expected["carrier"] = json!("Outdated"),
            }
            assert!(
                review(State(db.clone()), HeaderMap::new(), Json(q))
                    .await
                    .is_err(),
                "{field}"
            );
        }
        let mut expired = request("benefits", id, plan.clone(), 0);
        expired.verified_on = Some("2020-01-01".into());
        expired.valid_through = Some("2020-12-31".into());
        let _ = ok(review(State(db.clone()), HeaderMap::new(), Json(expired)).await);
        let c = ok(lock(&db));
        let rows = ok(queue(&c, query()));
        assert!(
            rows["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["statuses"][0] == "expired")
        );
        let mut changed = plan.clone();
        changed["coverage_percent"] = json!(90);
        ok(save(&c, "insurance_plans", id, &changed));
        assert!(
            ok(queue(&c, query()))["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["statuses"][0] == "changed")
        );
    }
    #[tokio::test]
    async fn shared_plan_dedup_pagination_missing_coverage_and_atomic_rollback() {
        let (db, p, plan, _) = fixture();
        {
            let c = ok(lock(&db));
            let other = ok(insert(&c, "patients", json!({"name":"Other fixture"})));
            let today = Local::now().date_naive().to_string();
            ok(insert(
                &c,
                "appointments",
                json!({"patient_id":other["id"],"start":format!("{today}T10:00"),"end":format!("{today}T11:00")}),
            ));
            assert_eq!(ok(queue(&c, query()))["missing_coverage_count"], 1);
            ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":other["id"],"plan_id":plan["id"],"subscriber_name":"Fixture","subscriber_id":"F2","effective_date":"2020-01-01"}),
            ));
            let all = ok(queue(&c, query()));
            assert_eq!(all["total"], 3);
            assert_eq!(all["missing_coverage_count"], 0);
            let benefits = all["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["scope"] == "benefits")
                .unwrap();
            assert_eq!(benefits["visits"].as_array().unwrap().len(), 2);
            let mut page = query();
            page.offset = Some(1);
            page.limit = Some(1);
            assert_eq!(ok(queue(&c, page))["rows"].as_array().unwrap().len(), 1);
            c.execute_batch("CREATE TRIGGER fail_verify_audit BEFORE INSERT ON audit WHEN NEW.entity='insurance_verifications' BEGIN SELECT RAISE(ABORT,'fixture rollback'); END;").unwrap();
        }
        assert!(
            review(
                State(db.clone()),
                HeaderMap::new(),
                Json(request("benefits", plan["id"].as_i64().unwrap(), plan, 0))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert!(ok(list(&c, "insurance_verifications")).is_empty());
        assert_eq!(
            ok(record(&c, "patients", p["id"].as_i64().unwrap()))["name"],
            "Verification fixture"
        );
    }
}
