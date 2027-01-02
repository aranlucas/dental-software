//! Immutable allowed-fee versions, explicitly pinned to plans. No ledger posting.
use super::*;
use serde::{Deserialize, Serialize};

pub(super) mod tools;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Fee {
    code: String,
    cents: i64,
    effective_from: String,
    effective_through: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clinic_id: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SaveSchedule {
    #[serde(default = "allowed_purpose")]
    purpose: String,
    #[serde(default)]
    is_global: bool,
    schedule_id: Option<i64>,
    expected_version_id: Option<i64>,
    name: String,
    fees: Vec<Fee>,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assign {
    plan_id: i64,
    expected: Value,
    version_id: Option<i64>,
    reason: String,
}
fn allowed_purpose() -> String {
    "allowed".into()
}
fn reason(s: &str) -> ApiResult<()> {
    if s.trim().is_empty() || s.len() > 2000 {
        return Err(bad("Source / reason required, up to 2000 bytes"));
    }
    Ok(())
}
fn latest(versions: &[Value], id: i64) -> Option<&Value> {
    versions
        .iter()
        .filter(|v| v["schedule_id"] == id)
        .max_by_key(|v| v["revision"].as_i64().unwrap_or(0))
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value) -> ApiResult<()> {
    match k {
        "fee_schedules" => {
            text(v, "name")?;
        }
        "fee_schedule_versions" => {
            reference(c, v, "schedule_id", "fee_schedules")?;
        }
        "fee_schedule_assignments" => {
            reference(c, v, "plan_id", "insurance_plans")?;
        }
        _ => return Err(bad("Unknown fee collection")),
    }
    Ok(())
}
pub(super) async fn catalog(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    Ok(Json(
        json!({"providers":list(&c,"providers")?,"clinics":list(&c,"clinics")?,"billed_assignments":list(&c,"billed_fee_assignments")?,"schedules":list(&c,"fee_schedules")?,"versions":list(&c,"fee_schedule_versions")?,"assignments":list(&c,"fee_schedule_assignments")?,"plans":list(&c,"insurance_plans")?}),
    ))
}
pub(super) async fn save_schedule(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<SaveSchedule>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let result = publish(&tx, q, None)?;
    tx.commit()?;
    Ok(Json(result))
}

fn validate_rows(q: &mut SaveSchedule) -> ApiResult<()> {
    reason(&q.reason)?;
    q.name = q.name.trim().to_owned();
    if !["allowed", "billed"].contains(&q.purpose.as_str()) {
        return Err(bad("Fee purpose must be allowed or billed"));
    }
    if q.name.is_empty() || q.name.len() > 200 || q.fees.is_empty() || q.fees.len() > 2000 {
        return Err(bad(
            "Schedule needs a name up to 200 bytes and 1–2000 dated fees",
        ));
    }
    for fee in &mut q.fees {
        fee.code = fee.code.trim().to_ascii_uppercase();
        if fee.code.is_empty()
            || fee.code.len() > 24
            || !fee
                .code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
            || !(0..=100_000_000).contains(&fee.cents)
        {
            return Err(bad(
                "Codes require 1–24 ASCII letters, digits, dots or hyphens; fees must be 0–100,000,000 cents",
            ));
        }
        if (q.purpose == "allowed" || q.is_global)
            && (fee.provider_id.is_some() || fee.clinic_id.is_some())
        {
            return Err(bad(
                "Allowed or global schedules cannot contain provider/clinic overrides",
            ));
        }
        let from = canonical_day(&fee.effective_from)?;
        if !fee.effective_through.is_empty() && canonical_day(&fee.effective_through)? < from {
            return Err(bad("Fee end date precedes start"));
        }
    }
    q.fees.sort_by(|a, b| {
        (&a.code, a.provider_id, a.clinic_id, &a.effective_from).cmp(&(
            &b.code,
            b.provider_id,
            b.clinic_id,
            &b.effective_from,
        ))
    });
    for pair in q.fees.windows(2) {
        if pair[0].code == pair[1].code
            && pair[0].provider_id == pair[1].provider_id
            && pair[0].clinic_id == pair[1].clinic_id
            && (pair[0].effective_through.is_empty()
                || pair[1].effective_from <= pair[0].effective_through)
        {
            return Err(conflict("Fee dates for the same code cannot overlap"));
        }
    }
    Ok(())
}

fn publish(tx: &Connection, mut q: SaveSchedule, bulk: Option<Value>) -> ApiResult<Value> {
    validate_rows(&mut q)?;
    for fee in &q.fees {
        if let Some(id) = fee.provider_id {
            record(tx, "providers", id)?;
        }
        if let Some(id) = fee.clinic_id {
            record(tx, "clinics", id)?;
        }
    }
    let versions = list(tx, "fee_schedule_versions")?;
    let (schedule, prior) = if let Some(id) = q.schedule_id {
        (record(tx, "fee_schedules", id)?, latest(&versions, id))
    } else {
        if q.expected_version_id.is_some() {
            return Err(bad("New schedules cannot specify an existing version"));
        }
        (
            insert(
                tx,
                "fee_schedules",
                json!({"name":q.name,"purpose":q.purpose}),
            )?,
            None,
        )
    };
    if schedule["purpose"].as_str().unwrap_or("allowed") != q.purpose {
        return Err(bad("Schedule purpose cannot change"));
    }
    if prior.and_then(|v| v["id"].as_i64()) != q.expected_version_id {
        return Err(conflict("Schedule changed; reopen its editor"));
    }
    let fees = serde_json::to_value(q.fees).map_err(|_| bad("Invalid fees"))?;
    if prior.is_some_and(|p| {
        p["name"] == q.name
            && p["fees"] == fees
            && p["is_global"].as_bool().unwrap_or(false) == q.is_global
    }) {
        return Err(conflict("No schedule changes to save"));
    }
    let actor = auth::actor_snapshot();
    let mut value = json!({"purpose":q.purpose,"is_global":q.is_global,"schedule_id":schedule["id"],"revision":prior.and_then(|v|v["revision"].as_i64()).unwrap_or(0)+1,"previous_id":q.expected_version_id,"name":q.name,"fees":fees,"reason":q.reason.trim(),"actor":actor});
    if let Some(info) = bulk {
        value["bulk"] = info;
    }
    let result = insert(tx, "fee_schedule_versions", value)?;
    audit(
        tx,
        "fee_schedule_version_saved",
        "fee_schedules",
        integer(&schedule, "id")?,
    )?;
    Ok(result)
}
pub(super) async fn assign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Assign>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let before = record(&tx, "insurance_plans", q.plan_id)?;
    if before != q.expected {
        return Err(conflict("Plan changed; reopen fee assignment"));
    }
    let result = assign_checked(&tx, &before, q.version_id, &q.reason)?;
    tx.commit()?;
    Ok(Json(result))
}
pub(crate) fn assign_checked(
    c: &Connection,
    before: &Value,
    version_id: Option<i64>,
    source: &str,
) -> ApiResult<Value> {
    reason(source)?;
    let plan_id = integer(before, "id")?;
    if let Some(id) = version_id {
        let version = record(c, "fee_schedule_versions", id)?;
        if version["purpose"].as_str().unwrap_or("allowed") != "allowed" {
            return Err(bad(
                "Insurance allowed-fee assignments require an allowed schedule",
            ));
        }
    }
    if before["fee_schedule_version_id"].as_i64() == version_id {
        return Err(conflict("This fee version is already assigned"));
    }
    let mut after = before.clone();
    after["fee_schedule_version_id"] = json!(version_id);
    after["updated_at"] = json!(Utc::now().to_rfc3339());
    let actor = auth::actor_snapshot();
    let result = insert(
        c,
        "fee_schedule_assignments",
        json!({"plan_id":plan_id,"version_id":version_id,"before":before,"after":after,"reason":source.trim(),"actor":actor}),
    )?;
    save(c, "insurance_plans", plan_id, &after)?;
    audit(c, "fee_schedule_assigned", "insurance_plans", plan_id)?;
    Ok(result)
}
pub(super) fn select(
    c: &Connection,
    plan: &Value,
    code: &str,
    service: NaiveDate,
    billed: i64,
) -> ApiResult<Value> {
    let Some(id) = plan["fee_schedule_version_id"].as_i64() else {
        return Ok(json!({"source":"billed_fee","allowed_cents":billed}));
    };
    let version = record(c, "fee_schedule_versions", id)?;
    if version["purpose"].as_str().unwrap_or("allowed") != "allowed" {
        return Err(bad(
            "Billed schedule cannot be used as an allowed fee table",
        ));
    }
    let code = code.trim().to_ascii_uppercase();
    let date = service.to_string();
    let fee = version["fees"].as_array().and_then(|fees| {
        fees.iter().find(|f| {
            f["code"] == code
                && f["effective_from"]
                    .as_str()
                    .is_some_and(|d| d <= date.as_str())
                && f["effective_through"]
                    .as_str()
                    .is_some_and(|d| d.is_empty() || d >= date.as_str())
        })
    });
    let raw = fee.and_then(|f| f["cents"].as_i64());
    Ok(
        json!({"source":if raw.is_some(){"fee_schedule"}else{"billed_fee_missing_schedule_entry"},"schedule_id":version["schedule_id"],"version_id":id,"revision":version["revision"],"name":version["name"],"entry":fee,"scheduled_cents":raw,"allowed_cents":raw.unwrap_or(billed).min(billed),"capped_to_billed":raw.is_some_and(|n|n>billed)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Db, Value, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Fee fixture"})));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Fixture","plan_name":"Fixture","coverage_percent":80,"annual_max_cents":100000,"deductible_cents":0}),
        ));
        let e = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_name":"Fixture","subscriber_id":"FIX","effective_date":"2020-01-01"}),
        ));
        let proc = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":p["id"],"code":"FIX","description":"Fixture","fee_cents":10000}),
        ));
        (
            Arc::new(Mutex::new(c)),
            plan,
            json!({"patient_id":p["id"],"enrollment_id":e["id"],"procedure_ids":[proc["id"]],"service_date":"2026-06-01","annual_used_cents":0,"deductible_met_cents":0}),
        )
    }
    fn schedule(cents: i64) -> Value {
        json!({"schedule_id":null,"expected_version_id":null,"name":"Fixture allowed fees","reason":"Published payer table","fees":[{"code":" fix ","cents":cents,"effective_from":"2026-01-01","effective_through":"2026-12-31"}]})
    }
    async fn publish(db: &Db, v: Value) -> Value {
        ok(save_schedule(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(v).unwrap()),
        )
        .await)
        .0
    }
    async fn pin(db: &Db, plan: &Value, id: Option<i64>) -> Value {
        ok(assign(
            State(db.clone()),
            HeaderMap::new(),
            Json(Assign {
                plan_id: plan["id"].as_i64().unwrap(),
                expected: plan.clone(),
                version_id: id,
                reason: "Reviewed assignment".into(),
            }),
        )
        .await)
        .0["after"]
            .clone()
    }
    #[tokio::test]
    async fn versions_are_pinned_and_estimates_carry_fee_provenance_without_posting() {
        let (db, plan, mut request) = fixture();
        let first = publish(&db, schedule(8000)).await;
        let pinned = pin(&db, &plan, first["id"].as_i64()).await;
        assert!(
            insurance::estimate(State(db.clone()), HeaderMap::new(), Json(request.clone()))
                .await
                .is_err()
        );
        {
            let c = ok(lock(&db));
            let events = ok(list(&c, "fee_schedule_assignments"));
            assert_eq!(events[0]["before"], plan);
            assert_eq!(events[0]["after"], pinned);
            assert_eq!(
                ok(record(&c, "insurance_plans", plan["id"].as_i64().unwrap())),
                pinned
            );
        }
        assert!(
            assign(
                State(db.clone()),
                HeaderMap::new(),
                Json(Assign {
                    plan_id: plan["id"].as_i64().unwrap(),
                    expected: plan.clone(),
                    version_id: None,
                    reason: "Stale assignment".into()
                })
            )
            .await
            .is_err()
        );
        request["expected_plan"] = pinned.clone();
        let Json(estimated) =
            ok(
                insurance::estimate(State(db.clone()), HeaderMap::new(), Json(request.clone()))
                    .await,
            );
        assert_eq!(
            estimated["lines"][0]["allowed_fee"]["version_id"],
            first["id"]
        );
        assert_eq!(estimated["lines"][0]["allowed_fee"]["allowed_cents"], 8000);
        assert_eq!(estimated["totals"]["insurance_cents"], 6400);
        assert_eq!(estimated["totals"]["patient_cents"], 3600);
        let mut revised = schedule(6000);
        revised["schedule_id"] = first["schedule_id"].clone();
        revised["expected_version_id"] = first["id"].clone();
        let second = publish(&db, revised.clone()).await;
        assert!(
            save_schedule(
                State(db.clone()),
                HeaderMap::new(),
                Json(serde_json::from_value(revised).unwrap())
            )
            .await
            .is_err()
        );
        assert_eq!(
            ok(
                insurance::estimate(State(db.clone()), HeaderMap::new(), Json(request.clone()))
                    .await
            )
            .0["totals"]["insurance_cents"],
            6400
        );
        let current = pin(&db, &pinned, second["id"].as_i64()).await;
        assert!(
            insurance::estimate(State(db.clone()), HeaderMap::new(), Json(request.clone()))
                .await
                .is_err()
        );
        request["expected_plan"] = current;
        assert_eq!(
            ok(insurance::estimate(State(db.clone()), HeaderMap::new(), Json(request)).await).0["totals"]
                ["insurance_cents"],
            4800
        );
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
        assert_eq!(ok(list(&c, "fee_schedule_versions")).len(), 2);
        assert_eq!(
            ok(record(
                &c,
                "fee_schedule_versions",
                first["id"].as_i64().unwrap()
            )),
            first
        );
    }
    #[tokio::test]
    async fn dated_selection_distinguishes_zero_missing_and_billed_cap() {
        let (db, plan, _) = fixture();
        let mut q = schedule(0);
        q["fees"].as_array_mut().unwrap().push(json!({"code":"FIX","cents":15000,"effective_from":"2027-01-01","effective_through":""}));
        let v = publish(&db, q).await;
        let plan = pin(&db, &plan, v["id"].as_i64()).await;
        let c = ok(lock(&db));
        for d in ["2026-01-01", "2026-12-31"] {
            let selected = ok(select(&c, &plan, "fix", ok(canonical_day(d)), 10000));
            assert_eq!(selected["allowed_cents"], 0);
            assert_eq!(selected["source"], "fee_schedule");
        }
        let capped = ok(select(
            &c,
            &plan,
            "FIX",
            ok(canonical_day("2027-01-01")),
            10000,
        ));
        assert_eq!(capped["allowed_cents"], 10000);
        assert_eq!(capped["scheduled_cents"], 15000);
        assert_eq!(capped["capped_to_billed"], true);
        for (code, d) in [("OTHER", "2026-01-01"), ("FIX", "2025-12-31")] {
            let missing = ok(select(&c, &plan, code, ok(canonical_day(d)), 10000));
            assert_eq!(missing["source"], "billed_fee_missing_schedule_entry");
            assert_eq!(missing["allowed_cents"], 10000);
        }
    }
    #[tokio::test]
    async fn coordinated_estimates_use_schedule_and_manual_override_with_stale_guard() {
        let (db, plan, request) = fixture();
        let v = publish(&db, schedule(8000)).await;
        let pinned = pin(&db, &plan, v["id"].as_i64()).await;
        let enrollment = {
            let c = ok(lock(&db));
            ok(record(
                &c,
                "enrollments",
                request["enrollment_id"].as_i64().unwrap(),
            ))
        };
        let mut q = json!({"patient_id":request["patient_id"],"service_date":request["service_date"],"procedure_ids":request["procedure_ids"],"coverages":[{"enrollment_id":enrollment["id"],"expected":enrollment,"expected_plan":pinned,"annual_used_cents":0,"deductible_met_cents":0,"rule":"basic","allowed_fees":[],"outcomes":[]}]});
        let result = ok(coordination::estimate(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(q.clone()).unwrap()),
        )
        .await)
        .0;
        assert_eq!(
            result["coverage_results"][0]["lines"][0]["allowed_fee"]["source"],
            "fee_schedule"
        );
        assert_eq!(
            result["coverage_results"][0]["totals"]["insurance_cents"],
            6400
        );
        q["coverages"][0]["allowed_fees"] =
            json!([{"procedure_id":request["procedure_ids"][0],"cents":9000}]);
        let result = ok(coordination::estimate(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(q.clone()).unwrap()),
        )
        .await)
        .0;
        assert_eq!(
            result["coverage_results"][0]["totals"]["insurance_cents"],
            7200
        );
        assert_eq!(
            result["coverage_results"][0]["lines"][0]["allowed_fee"]["source"],
            "manual_allowed_fee"
        );
        let _ = pin(&db, &pinned, None).await;
        assert!(
            coordination::estimate(
                State(db.clone()),
                HeaderMap::new(),
                Json(serde_json::from_value(q).unwrap())
            )
            .await
            .is_err()
        );
    }
    #[tokio::test]
    async fn invalid_overlaps_bypasses_and_failed_audit_leave_no_changes() {
        let (db, plan, _) = fixture();
        let mut overlap = schedule(100);
        overlap["fees"].as_array_mut().unwrap().push(
            json!({"code":"FIX","cents":200,"effective_from":"2026-12-31","effective_through":""}),
        );
        for mut v in [overlap, schedule(-1), schedule(100000001)] {
            assert!(
                save_schedule(
                    State(db.clone()),
                    HeaderMap::new(),
                    Json(serde_json::from_value(v.take()).unwrap())
                )
                .await
                .is_err()
            );
        }
        for kind in [
            "fee_schedules",
            "fee_schedule_versions",
            "fee_schedule_assignments",
        ] {
            assert!(
                create(
                    State(db.clone()),
                    Path(kind.into()),
                    HeaderMap::new(),
                    Json(json!({}))
                )
                .await
                .is_err()
            );
            assert!(
                update(
                    State(db.clone()),
                    Path((kind.into(), 1)),
                    HeaderMap::new(),
                    Json(json!({}))
                )
                .await
                .is_err()
            );
        }
        assert!(
            create(
                State(db.clone()),
                Path("insurance_plans".into()),
                HeaderMap::new(),
                Json(json!({"fee_schedule_version_id":1}))
            )
            .await
            .is_err()
        );
        assert!(
            update(
                State(db.clone()),
                Path(("insurance_plans".into(), plan["id"].as_i64().unwrap())),
                HeaderMap::new(),
                Json(json!({"fee_schedule_version_id":1}))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_fee BEFORE INSERT ON audit WHEN NEW.action='fee_schedule_version_saved' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            save_schedule(
                State(db.clone()),
                HeaderMap::new(),
                Json(serde_json::from_value(schedule(100)).unwrap())
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            assert!(ok(list(&c, "fee_schedules")).is_empty());
            assert!(ok(list(&c, "fee_schedule_versions")).is_empty());
            c.execute_batch("DROP TRIGGER fail_fee").unwrap();
        }
        let v = publish(&db, schedule(100)).await;
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_assign BEFORE INSERT ON audit WHEN NEW.action='fee_schedule_assigned' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            assign(
                State(db.clone()),
                HeaderMap::new(),
                Json(Assign {
                    plan_id: plan["id"].as_i64().unwrap(),
                    expected: plan.clone(),
                    version_id: v["id"].as_i64(),
                    reason: "Fixture".into()
                })
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "insurance_plans", plan["id"].as_i64().unwrap())),
            plan
        );
        assert!(ok(list(&c, "fee_schedule_assignments")).is_empty());
    }
}
