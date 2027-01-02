//! Nonposting planning estimates from manual inputs or a checked benefit balance.
use super::*;
use chrono::Datelike;
use std::collections::HashSet;

fn cents(v: &Value, key: &str) -> ApiResult<i64> {
    let n = integer(v, key)?;
    if !(0..=100_000_000).contains(&n) {
        return Err(bad(&format!("{key} must be 0–100,000,000 cents")));
    }
    Ok(n)
}
fn calculate(c: &Connection, v: &Value) -> ApiResult<Value> {
    calculate_with(c, v, None)
}
pub(super) fn calculate_with(
    c: &Connection,
    v: &Value,
    coordination: Option<&coordination::Context>,
) -> ApiResult<Value> {
    calculation(c, v, coordination, None)
}
pub(crate) fn planned(
    c: &Connection,
    v: &Value,
    pending: bool,
    balance: &Value,
    coordination: Option<&coordination::Context>,
) -> ApiResult<Value> {
    calculation(c, v, coordination, Some((pending, balance)))
}
fn calculation(
    c: &Connection,
    v: &Value,
    coordination: Option<&coordination::Context>,
    review: Option<(bool, &Value)>,
) -> ApiResult<Value> {
    reference(c, v, "patient_id", "patients")?;
    reference(c, v, "enrollment_id", "enrollments")?;
    let enrollment = record(c, "enrollments", integer(v, "enrollment_id")?)?;
    if enrollment["patient_id"] != v["patient_id"] {
        return Err(bad("Enrollment belongs to another patient"));
    }
    let service = date(v, "service_date")?;
    if service < date(&enrollment, "effective_date")?
        || enrollment["end_date"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
            && service > date(&enrollment, "end_date")?
    {
        return Err(bad("Service date is outside enrollment coverage dates"));
    }
    let plan = record(c, "insurance_plans", integer(&enrollment, "plan_id")?)?;
    if v.get("expected_plan")
        .is_some_and(|expected| *expected != plan)
        || (plan["fee_schedule_version_id"].as_i64().is_some() && v.get("expected_plan").is_none())
    {
        return Err(conflict(
            "Plan or fee assignment changed; reopen the estimate",
        ));
    }
    let percent = integer(&plan, "coverage_percent")?;
    if !(0..=100).contains(&percent) {
        return Err(bad("Coverage percent must be 0–100"));
    }
    let annual = cents(&plan, "annual_max_cents")?;
    let deductible = cents(&plan, "deductible_cents")?;
    let annual_used = cents(v, "annual_used_cents")?;
    let deductible_met = cents(v, "deductible_met_cents")?;
    let mut annual_remaining = (annual - annual_used).max(0);
    let mut deductible_remaining = (deductible - deductible_met).max(0);
    let policies = list(c, benefits::POLICY)?;
    let month = benefits::latest(&policies, &plan)
        .and_then(|r| r["terms"]["renewal_month"].as_u64())
        .unwrap_or(1);
    let period = benefits::period(month as u32, service)?;
    let pending = review.map(|(include, _)| include);
    let mut categories = match review {
        Some((include, s)) => benefits::categories::Cap::load(s, include)?,
        None => Vec::new(),
    };
    let mut limits = match pending {
        Some(include) => benefits::limits::Limits::load(c, &enrollment, service, period, include)?,
        None => None,
    };
    let ids = v["procedure_ids"]
        .as_array()
        .filter(|ids| !ids.is_empty() && ids.len() <= 100)
        .ok_or_else(|| bad("Select 1–100 procedures"))?;
    let benefit_versions = list(c, "insurance_benefit_versions")?;
    let exclusion_versions = list(c, "insurance_exclusion_versions")?;
    let substitutions = benefits::substitutions::Table::load(c, &plan)?;
    let contract = if coordination.is_none() || review.is_some() {
        benefits::contracts::Contract::load(c, &plan, service)?
    } else {
        None
    };
    let mut reduction_total = 0i64;
    let mut seen = HashSet::new();
    let mut lines = Vec::new();
    let (mut fee_total, mut deductible_total, mut insurance_total, mut patient_total) =
        (0i64, 0i64, 0i64, 0i64);
    for id in ids {
        let id = id
            .as_i64()
            .ok_or_else(|| bad("Procedure IDs must be integers"))?;
        if !seen.insert(id) {
            return Err(bad("Duplicate procedure ID"));
        }
        let p = record(c, "procedures", id)?;
        if p["patient_id"] != v["patient_id"] {
            return Err(bad("Procedure belongs to another patient"));
        }
        let extra = if pending.is_some() {
            "proposed"
        } else {
            "completed"
        };
        if !matches!(p["status"].as_str(), Some("planned" | "accepted")) && p["status"] != extra {
            return Err(bad("Procedure status is not eligible for estimation"));
        }
        let fee = cents(&p, "fee_cents")?;
        fee_total = fee_total
            .checked_add(fee)
            .ok_or_else(|| bad("Fee total overflow"))?;
        if fee_total > 100_000_000 {
            return Err(bad("Fee total exceeds 100,000,000 cents"));
        }
        let selection = insurance_benefits::select(
            &benefit_versions,
            &enrollment,
            &plan,
            text(&p, "code")?,
            service,
        )?;
        let outcome = coordination
            .and_then(|ctx| ctx.lines.get(&id))
            .and_then(|l| l.outcome);
        let exclusion =
            insurance_exclusions::select(&exclusion_versions, &enrollment, &plan, &p, service)?;
        let checks = match limits.as_ref() {
            Some(r) => r.assess(&p)?,
            None => Value::Null,
        };
        let blocked = exclusion["excluded"] == true
            || checks["blocked"] == true
            || checks["review_needed"] == true;
        let percent = selection["percent"].as_i64();
        let copay = selection["rule"]["copay_cents"].as_i64();
        let known = blocked || percent.is_some() || copay.is_some();
        if !known && outcome.is_none() {
            return Err(bad(&format!(
                "Coinsurance is unknown for procedure #{} ({}); review benefit rules before estimating",
                id, p["code"]
            )));
        }
        let fee_selection = match coordination.and_then(|ctx| ctx.lines.get(&id)) {
            Some(line) => line.fee_selection.clone(),
            None => fee_schedules::select(c, &plan, text(&p, "code")?, service, fee)?,
        };
        let fee_selection = substitutions.allowance(c, &plan, &p, service, fee_selection)?;
        let basis = integer(&fee_selection, "allowed_cents")?;
        let waived = checks["waived"] == true || selection["rule"]["waive_deductible"] == true;
        let price = |allowance: i64| {
            let applied = if blocked || waived || !known || percent == Some(0) {
                0
            } else {
                allowance.min(deductible_remaining)
            };
            let remaining = allowance - applied;
            let share = copay.map(|n| if blocked { 0 } else { n.min(remaining) });
            let payment = if blocked {
                0
            } else if let Some(fixed) = share {
                remaining - fixed
            } else {
                remaining * percent.unwrap_or(0) / 100
            };
            (applied, share, payment)
        };
        let full = price(basis);
        let (applied, share, adjusted) = match coordination {
            Some(ctx) => ctx.adjusted_basis(id, basis)?.map_or(full, price),
            None => full,
        };
        let (coordinated, mut provenance) = match coordination {
            Some(context) => context.apply(id, fee, full.2, basis, adjusted)?,
            None => (adjusted, Value::Null),
        };
        let category = benefits::categories::Cap::select(&mut categories, text(&p, "code")?);
        let ceiling = category
            .as_ref()
            .map_or(annual_remaining, |cap| cap.ceiling(annual_remaining));
        let calculated_insurance = known.then(|| coordinated.min(ceiling));
        if let Some(object) = provenance.as_object_mut().filter(|_| !known) {
            for key in [
                "base_estimate_cents",
                "ceiling_cents",
                "before_annual_limit_cents",
            ] {
                object.insert(key.into(), Value::Null);
            }
        }
        let (insurance, applied) = outcome.unwrap_or((calculated_insurance.unwrap_or(0), applied));
        let exceeds_remaining = insurance > ceiling || applied > deductible_remaining;
        let bucket = category.map(|cap| cap.apply(insurance));
        if !bucket.as_ref().is_some_and(|v| v["separate"] == true) {
            annual_remaining = (annual_remaining - insurance).max(0);
        }
        deductible_remaining = (deductible_remaining - applied).max(0);
        let patient = fee - insurance;
        deductible_total += applied;
        insurance_total += insurance;
        let mut line = json!({"procedure_id":id,"code":p["code"],"description":p["description"],"tooth":p["tooth"],"fee_cents":fee,"allowed_fee":fee_selection,"deductible_cents":applied,"coinsurance":selection,"exclusion":exclusion,"coordination":provenance,"calculated_insurance_cents":calculated_insurance,"supplied_outcome":outcome.is_some(),"supplied_outcome_exceeds_remaining_benefits":exceeds_remaining,"insurance_cents":insurance,"patient_cents":patient});
        if let Some(fixed) = share {
            line["copayment"] = json!({"scheduled_cents":copay,"applied_cents":fixed,"waived_deductible":waived,"blocked":blocked});
        }
        if let Some(detail) = bucket {
            line["category"] = detail;
        }
        if !checks.is_null() {
            line["limits"] = checks;
        }
        if let Some(policy) = &contract {
            reduction_total += policy.apply(&mut line)?;
        }
        patient_total += integer(&line, "patient_cents")?;
        if insurance > 0
            && let Some(ctx) = &mut limits
        {
            ctx.add(&p)?;
        }
        lines.push(line);
    }
    let notice = if coordination.is_some() {
        "Coordinated nonposting estimate. This coverage result uses staff-selected rules and prior-payer inputs; see the enclosing coordination summary for assumptions and combined remaining amounts."
    } else if contract.is_some() {
        "Planning estimate only. Estimated contractual reductions use the original service fee schedule. Check any flagged prices and coverage terms before sharing. Payer decisions can change these amounts. No write-off, charge or payment has been posted."
    } else {
        "Planning estimate only. Individual benefit usage and coinsurance rules are staff supplied. Shared family limits and local usage are not automatically applied here. Eligibility is unverified. Remaining billed amounts are before contractual adjustments; the billed-versus-allowed difference is not treated as a write-off. Explicit exclusion rules are applied when recorded. No contractual write-offs, waiting periods, frequency limits, or coordination of benefits are assumed. Annual maximum zero means no benefit. No billing records are posted."
    };
    let mut result = json!({"patient_id":v["patient_id"],"enrollment_id":v["enrollment_id"],"service_date":service.to_string(),"benefit_year":period.0.year(),"benefit_from":period.0,"benefit_through":period.1,"usage_source":"user_supplied_unverified","eligibility_verified":false,"plan_snapshot":plan,"enrollment_snapshot":enrollment,"inputs":{"annual_used_cents":annual_used,"deductible_met_cents":deductible_met},"lines":lines,"totals":{"fee_cents":fee_total,"deductible_cents":deductible_total,"insurance_cents":insurance_total,"patient_cents":patient_total},"remaining_annual_cents":annual_remaining,"remaining_deductible_cents":deductible_remaining,"notice":notice});
    if contract.is_some() {
        result["totals"]["reduction_cents"] = json!(reduction_total);
    }
    Ok(result)
}
pub(super) async fn estimate(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    let c = lock(&db)?;
    Ok(Json(calculate(&c, &v)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture(max: i64, deductible: i64, percent: i64) -> (Connection, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Example"})));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Demo","plan_name":"Demo","annual_max_cents":max,"deductible_cents":deductible,"coverage_percent":percent}),
        ));
        let enrollment = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_name":"Example","subscriber_id":"S1","effective_date":"2020-01-01","end_date":"2099-12-31"}),
        ));
        let ids:Vec<_>=[10001,10000].into_iter().map(|fee|ok(insert(&c,"procedures",json!({"patient_id":p["id"],"code":"DEMO","description":"Example","fee_cents":fee})))["id"].clone()).collect();
        (
            c,
            json!({"patient_id":p["id"],"enrollment_id":enrollment["id"],"procedure_ids":ids,"service_date":"2030-06-01","annual_used_cents":0,"deductible_met_cents":0}),
        )
    }
    #[test]
    fn deductible_then_percentage_floor_then_annual_cap_in_input_order() {
        let (c, v) = fixture(10000, 5000, 80);
        let result = ok(calculate(&c, &v));
        assert_eq!(result["lines"][0]["deductible_cents"], 5000);
        assert_eq!(result["lines"][0]["insurance_cents"], 4000);
        assert_eq!(result["lines"][1]["insurance_cents"], 6000);
        assert_eq!(result["totals"]["patient_cents"], 10001);
        assert_eq!(result["remaining_annual_cents"], 0);
        assert_eq!(result["remaining_deductible_cents"], 0);
        assert_eq!(result["benefit_year"], 2030);
    }
    #[test]
    fn exhausted_usage_and_zero_max_or_coverage_pay_nothing() {
        for (max, percent) in [(0, 80), (10000, 0)] {
            let (c, v) = fixture(max, 0, percent);
            assert_eq!(ok(calculate(&c, &v))["totals"]["insurance_cents"], 0);
        }
        let (c, mut v) = fixture(10000, 5000, 100);
        v["annual_used_cents"] = json!(12000);
        v["deductible_met_cents"] = json!(6000);
        let result = ok(calculate(&c, &v));
        assert_eq!(result["totals"]["insurance_cents"], 0);
        assert_eq!(result["totals"]["deductible_cents"], 0);
    }
    #[test]
    fn coverage_dates_duplicates_cross_patient_and_bad_usage_rejected() {
        let (c, v) = fixture(10000, 5000, 80);
        for (key, value) in [
            ("service_date", json!("2019-12-31")),
            ("service_date", json!("2100-01-01")),
            ("annual_used_cents", json!(-1)),
            ("deductible_met_cents", json!(100000001)),
            (
                "procedure_ids",
                json!([v["procedure_ids"][0], v["procedure_ids"][0]]),
            ),
        ] {
            let mut bad = v.clone();
            bad[key] = value;
            assert!(calculate(&c, &bad).is_err());
        }
        let other = ok(insert(&c, "patients", json!({"name":"Other"})));
        let mut bad = v.clone();
        bad["patient_id"] = other["id"].clone();
        assert!(calculate(&c, &bad).is_err());
        let procedure = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":other["id"],"code":"DEMO","description":"Other","fee_cents":100}),
        ));
        let mut bad = v;
        bad["procedure_ids"] = json!([procedure["id"]]);
        assert!(calculate(&c, &bad).is_err());
    }
    #[tokio::test]
    async fn estimate_handler_has_no_record_or_audit_side_effects() {
        let (c, v) = fixture(10000, 5000, 80);
        let before: (i64, i64) = c
            .query_row(
                "SELECT (SELECT count(*) FROM records),(SELECT count(*) FROM audit)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let db = Arc::new(Mutex::new(c));
        let _ = ok(estimate(State(db.clone()), HeaderMap::new(), Json(v)).await);
        let c = ok(lock(&db));
        let after: (i64, i64) = c
            .query_row(
                "SELECT (SELECT count(*) FROM records),(SELECT count(*) FROM audit)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(before, after);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn benefit_rules_drive_line_amounts_zero_deductible_and_unknown_rejection() {
        let (c, v) = fixture(100000, 5000, 80);
        let enrollment = ok(record(
            &c,
            "enrollments",
            v["enrollment_id"].as_i64().unwrap(),
        ));
        let pid = v["procedure_ids"][0].as_i64().unwrap();
        let mut p = ok(record(&c, "procedures", pid));
        p["code"] = json!("ZERO");
        ok(save(&c, "procedures", pid, &p));
        let rule = |matcher: Value, percent: Value| json!({"label":"Fixture","matcher":matcher,"percent":percent,"priority":1,"effective_from":"2020-01-01","effective_through":""});
        ok(insert(
            &c,
            "insurance_benefit_versions",
            json!({"scope":"plan","target_id":enrollment["plan_id"],"revision":1,"rules":[rule(json!({"kind":"all"}),json!(100)),rule(json!({"kind":"codes","codes":["ZERO"]}),json!(0))]}),
        ));
        let result = ok(calculate(&c, &v));
        assert_eq!(result["lines"][0]["deductible_cents"], 0);
        assert_eq!(result["lines"][0]["insurance_cents"], 0);
        assert_eq!(result["lines"][1]["deductible_cents"], 5000);
        assert_eq!(result["lines"][1]["insurance_cents"], 5000);
        assert_eq!(result["lines"][0]["coinsurance"]["source"], "benefit_rule");
        ok(insert(
            &c,
            "insurance_benefit_versions",
            json!({"scope":"enrollment","target_id":enrollment["id"],"revision":1,"rules":[rule(json!({"kind":"all"}),Value::Null)]}),
        ));
        assert!(calculate(&c, &v).is_err());
        assert!(ok(list(&c, "ledger")).is_empty());
    }
}
