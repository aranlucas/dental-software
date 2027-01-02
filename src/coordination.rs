//! Nonposting multi-coverage planning with explicit per-procedure prior outcomes.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Rule {
    Basic,
    Standard,
    Traditional,
    Maintenance,
    CarveOut,
    SecondaryMedicaid,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AllowedFee {
    procedure_id: i64,
    cents: i64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Outcome {
    procedure_id: i64,
    payment_cents: i64,
    writeoff_cents: i64,
    deductible_cents: i64,
    source: OutcomeSource,
    note: String,
    adjudication_id: Option<i64>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum OutcomeSource {
    StaffRecordedPaid,
    StaffRecordedEstimate,
    RecordedClaim,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Coverage {
    enrollment_id: i64,
    expected: Value,
    expected_plan: Option<Value>,
    annual_used_cents: i64,
    deductible_met_cents: i64,
    rule: Rule,
    #[serde(default)]
    allowed_fees: Vec<AllowedFee>,
    #[serde(default)]
    outcomes: Vec<Outcome>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    patient_id: i64,
    service_date: String,
    procedure_ids: Vec<i64>,
    coverages: Vec<Coverage>,
}
pub(super) struct Line {
    pub fee_selection: Value,
    pub prior_payment_cents: i64,
    pub prior_writeoff_cents: i64,
    pub sources: Vec<Value>,
    pub outcome: Option<(i64, i64)>,
}
pub(super) struct Context {
    pub rule: Rule,
    pub ordinal: usize,
    pub lines: HashMap<i64, Line>,
}
impl Context {
    // Maintenance of benefits reduces the secondary basis before applying
    // this plan's deductible, fixed share or coinsurance. Other methods
    // coordinate the full-benefit estimate after the percentage calculation.
    pub fn adjusted_basis(&self, id: i64, allowed: i64) -> ApiResult<Option<i64>> {
        if self.ordinal == 1 || !matches!(self.rule, Rule::Maintenance) {
            return Ok(None);
        }
        let line = self
            .lines
            .get(&id)
            .ok_or_else(|| bad("Missing coordination line"))?;
        Ok(Some((allowed - line.prior_payment_cents).max(0)))
    }
    pub fn apply(
        &self,
        id: i64,
        fee: i64,
        base: i64,
        allowed: i64,
        adjusted: i64,
    ) -> ApiResult<(i64, Value)> {
        let line = self
            .lines
            .get(&id)
            .ok_or_else(|| bad("Missing coordination line"))?;
        let ceiling = if self.ordinal == 1 {
            base
        } else {
            match self.rule {
                Rule::Basic => allowed - line.prior_payment_cents,
                Rule::Standard => {
                    base.min(fee - line.prior_payment_cents - line.prior_writeoff_cents)
                }
                Rule::Traditional => fee - line.prior_payment_cents,
                Rule::Maintenance => adjusted,
                Rule::CarveOut => base - line.prior_payment_cents,
                Rule::SecondaryMedicaid if self.ordinal == 2 => allowed - line.prior_payment_cents,
                Rule::SecondaryMedicaid => {
                    base.min(fee - line.prior_payment_cents - line.prior_writeoff_cents)
                }
            }
        }
        .max(0);
        let amount = base.min(ceiling);
        Ok((
            amount,
            json!({"rule":self.rule,"ordinal":self.ordinal,"allowed_cents":allowed,"adjusted_allowed_cents":self.adjusted_basis(id,allowed)?,"prior_payment_cents":line.prior_payment_cents,"prior_writeoff_cents":line.prior_writeoff_cents,"prior_sources":line.sources,"base_estimate_cents":base,"ceiling_cents":ceiling,"before_annual_limit_cents":amount}),
        ))
    }
}
fn amount(n: i64) -> ApiResult<()> {
    if !(0..=100_000_000).contains(&n) {
        return Err(bad("Amounts must be 0–100,000,000 cents"));
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ContextQuery {
    patient_id: i64,
    service_date: String,
}
pub(super) async fn context(
    State(db): State<Db>,
    axum::extract::Query(q): axum::extract::Query<ContextQuery>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    record(&c, "patients", q.patient_id)?;
    let service = date(&json!({"date":q.service_date}), "date")?;
    if service.to_string() != q.service_date {
        return Err(bad("Use canonical YYYY-MM-DD service date"));
    }
    let mut coverages = Vec::new();
    for e in list(&c, "enrollments")? {
        if e["patient_id"] == q.patient_id && finance::coverage_contains(&e, service)? {
            let plan = record(&c, "insurance_plans", integer(&e, "plan_id")?)?;
            coverages.push(json!({"enrollment":e,"plan":plan}));
        }
    }
    coverages.sort_by_key(|v| {
        (
            v["enrollment"]["priority"].as_i64().unwrap_or(0),
            v["enrollment"]["id"].as_i64().unwrap_or(0),
        )
    });
    let procedures: Vec<_> = list(&c,"procedures")?.into_iter().filter(|p|p["patient_id"] == q.patient_id && matches!(p["status"].as_str(),Some("planned"|"accepted"|"completed"))).map(|p|json!({"id":p["id"],"code":p["code"],"description":p["description"],"tooth":p["tooth"],"status":p["status"],"fee_cents":p["fee_cents"]})).collect();
    let mut saved_outcomes = Vec::new();
    for event in list(&c, "claim_outcomes")? {
        if event["patient_id"] != q.patient_id || event["service_date"] != q.service_date {
            continue;
        }
        let claim = record(&c, "claims", integer(&event, "claim_id")?)?;
        if claim["status"] != "received"
            || claim["outcome_id"] != event["id"]
            || !claim_outcomes::order_matches(&c, &event)?
            || claim_receipts::check_legacy_returns(&c, &claim).is_err()
        {
            continue;
        }
        for line in event["lines"]
            .as_array()
            .ok_or_else(|| bad("Invalid recorded claim breakdown"))?
        {
            saved_outcomes.push(json!({"adjudication_id":event["id"],"claim_id":event["claim_id"],"revision":event["revision"],"enrollment_id":event["enrollment_id"],"line":line,"note":event["note"]}));
        }
    }
    Ok(Json(
        json!({"patient_id":q.patient_id,"service_date":q.service_date,"coverages":coverages,"procedures":procedures,"saved_outcomes":saved_outcomes}),
    ))
}
fn calculate(c: &Connection, q: Request) -> ApiResult<Value> {
    let patient = record(c, "patients", q.patient_id)?;
    let service = date(&json!({"date":q.service_date}), "date")?;
    if service.to_string() != q.service_date {
        return Err(bad("Use canonical YYYY-MM-DD service date"));
    }
    let ids: HashSet<_> = q.procedure_ids.iter().copied().collect();
    if ids.is_empty() || ids.len() > 100 || ids.len() != q.procedure_ids.len() {
        return Err(bad("Select 1–100 distinct procedures"));
    }
    let mut enrollments = Vec::new();
    for e in list(c, "enrollments")? {
        if e["patient_id"] == q.patient_id && finance::coverage_contains(&e, service)? {
            enrollments.push(e);
        }
    }
    enrollments.sort_by_key(|e| {
        (
            e["priority"].as_i64().unwrap_or(0),
            e["id"].as_i64().unwrap_or(0),
        )
    });
    if enrollments.is_empty() || q.coverages.len() != enrollments.len() {
        return Err(conflict(
            "Include every coverage active on the service date; reload coverage inputs",
        ));
    }
    let mut fees = HashMap::new();
    let mut total_fee = 0;
    for id in &q.procedure_ids {
        let p = record(c, "procedures", *id)?;
        if p["patient_id"] != q.patient_id {
            return Err(bad("Procedure belongs to another patient"));
        }
        let fee = integer(&p, "fee_cents")?;
        amount(fee)?;
        total_fee += fee;
        amount(total_fee)?;
        fees.insert(*id, fee);
    }
    let mut sources: HashMap<i64, Vec<Value>> = ids.iter().map(|id| (*id, Vec::new())).collect();
    let mut totals: HashMap<i64, (i64, i64)> = ids.iter().map(|id| (*id, (0, 0))).collect();
    let mut results = Vec::new();
    for (index, (input, enrollment)) in q.coverages.iter().zip(&enrollments).enumerate() {
        if enrollment["id"] != input.enrollment_id || *enrollment != input.expected {
            return Err(conflict(
                "Coverage order or details changed; reopen the coordinated estimate",
            ));
        }
        let plan = record(c, "insurance_plans", integer(enrollment, "plan_id")?)?;
        if input.expected_plan.as_ref().is_some_and(|p| *p != plan)
            || (plan["fee_schedule_version_id"].as_i64().is_some() && input.expected_plan.is_none())
        {
            return Err(conflict(
                "Plan or fee assignment changed; reopen the coordinated estimate",
            ));
        }
        amount(input.annual_used_cents)?;
        amount(input.deductible_met_cents)?;
        let mut allowed = HashMap::new();
        for a in &input.allowed_fees {
            amount(a.cents)?;
            if !ids.contains(&a.procedure_id)
                || a.cents > fees[&a.procedure_id]
                || allowed.insert(a.procedure_id, a.cents).is_some()
            {
                return Err(bad(
                    "Allowed fees require distinct selected procedures and cannot exceed their billed fees",
                ));
            }
        }
        let mut outcomes = HashMap::new();
        for o in &input.outcomes {
            if matches!(o.source, OutcomeSource::RecordedClaim) {
                let saved = claim_outcomes::resolve(
                    c,
                    o.adjudication_id
                        .ok_or_else(|| bad("Recorded claim outcome ID required"))?,
                    q.patient_id,
                    input.enrollment_id,
                    &q.service_date,
                    o.procedure_id,
                )?;
                for (key, n) in [
                    ("payment_cents", o.payment_cents),
                    ("writeoff_cents", o.writeoff_cents),
                    ("deductible_cents", o.deductible_cents),
                ] {
                    if saved["line"][key] != n {
                        return Err(conflict("Recorded claim amounts changed; reload planning"));
                    }
                }
                if saved["note"] != o.note {
                    return Err(conflict("Recorded claim source changed; reload planning"));
                }
            } else if o.adjudication_id.is_some() {
                return Err(bad("Claim outcome IDs require the recorded_claim source"));
            }
            amount(o.payment_cents)?;
            amount(o.writeoff_cents)?;
            amount(o.deductible_cents)?;
            if !ids.contains(&o.procedure_id)
                || outcomes.insert(o.procedure_id, o).is_some()
                || o.note.trim().is_empty()
                || o.note.chars().count() > 2000
            {
                return Err(bad(
                    "Payer outcomes require distinct selected procedures and a source note (1–2000 characters)",
                ));
            }
            if o.payment_cents + o.writeoff_cents + o.deductible_cents > fees[&o.procedure_id] {
                return Err(bad("A payer outcome exceeds the billed procedure fee"));
            }
        }
        let mut fee_selections = HashMap::new();
        for id in &q.procedure_ids {
            let procedure = record(c, "procedures", *id)?;
            let selection = if let Some(cents) = allowed.get(id) {
                json!({"source":"manual_allowed_fee","allowed_cents":cents})
            } else {
                fee_schedules::select(c, &plan, text(&procedure, "code")?, service, fees[id])?
            };
            fee_selections.insert(*id, selection);
        }
        let context = Context {
            rule: input.rule,
            ordinal: index + 1,
            lines: ids
                .iter()
                .map(|id| {
                    (
                        *id,
                        Line {
                            fee_selection: fee_selections[id].clone(),
                            prior_payment_cents: totals[id].0,
                            prior_writeoff_cents: totals[id].1,
                            sources: sources[id].clone(),
                            outcome: outcomes
                                .get(id)
                                .map(|o| (o.payment_cents, o.deductible_cents)),
                        },
                    )
                })
                .collect(),
        };
        let request = json!({"expected_plan":plan,"patient_id":q.patient_id,"enrollment_id":input.enrollment_id,"procedure_ids":q.procedure_ids,"service_date":q.service_date,"annual_used_cents":input.annual_used_cents,"deductible_met_cents":input.deductible_met_cents});
        let mut result = insurance::calculate_with(c, &request, Some(&context))?;
        result["totals"]
            .as_object_mut()
            .unwrap()
            .remove("patient_cents");
        result["coordination_inputs"] =
            serde_json::to_value(input).map_err(|_| bad("Invalid coverage inputs"))?;
        for line in result["lines"]
            .as_array_mut()
            .ok_or_else(|| bad("Missing estimate lines"))?
        {
            line.as_object_mut().unwrap().remove("patient_cents");
            let id = integer(line, "procedure_id")?;
            let (payment, writeoff, source) = if let Some(o) = outcomes.get(&id) {
                (
                    o.payment_cents,
                    o.writeoff_cents,
                    json!({"source":o.source,"note":o.note.trim(),"adjudication_id":o.adjudication_id}),
                )
            } else {
                (
                    integer(line, "insurance_cents")?,
                    0,
                    json!({"source":"calculated_estimate","note":"No contractual write-off inferred"}),
                )
            };
            let contribution = json!({"enrollment_id":input.enrollment_id,"ordinal":index+1,"payment_cents":payment,"writeoff_cents":writeoff,"provenance":source});
            line["carried_forward"] = contribution.clone();
            sources.get_mut(&id).unwrap().push(contribution);
            let total = totals.get_mut(&id).unwrap();
            total.0 = total
                .0
                .checked_add(payment)
                .ok_or_else(|| bad("Payment total overflow"))?;
            total.1 = total
                .1
                .checked_add(writeoff)
                .ok_or_else(|| bad("Write-off total overflow"))?;
            amount(total.0)?;
            amount(total.1)?;
        }
        results.push(result);
    }
    let lines: Vec<_> = q.procedure_ids.iter().map(|id| {
        let (payments, writeoffs) = totals[id];
        let residual = fees[id] - payments - writeoffs;
        json!({"procedure_id":id,"fee_cents":fees[id],"payment_cents":payments,"writeoff_cents":writeoffs,"remaining_cents":residual.max(0),"excess_cents":(-residual).max(0),"sources":sources[id]})
    }).collect();
    let remaining: i64 = lines
        .iter()
        .map(|l| l["remaining_cents"].as_i64().unwrap())
        .sum();
    let excess: i64 = lines
        .iter()
        .map(|l| l["excess_cents"].as_i64().unwrap())
        .sum();
    Ok(
        json!({"patient_id":q.patient_id,"patient_name":patient["name"],"service_date":q.service_date,"coverage_results":results,"lines":lines,"totals":{"fee_cents":total_fee,"remaining_cents":remaining,"excess_cents":excess},"notice":"Nonposting coordinated planning estimate. Coverage order uses current enrollments active on the service date. All usage, selected rules, allowed fees and supplied payer outcomes are unverified. Usage must exclude the selected procedures; their supplied payment/deductible amounts or calculated estimates consume remaining benefits in selection order. Manual allowances take priority over the plan schedule and substitutions. Missing dated fees use the original or billed allowance as shown. A write-off is zero unless entered with a payer outcome. Claim receipts are not allocated automatically. Family and lifetime limits, waiting periods and contractual write-offs are outside this calculation. This is not a payer response or payment guarantee."}),
    )
}
pub(super) async fn estimate(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Request>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    Ok(Json(calculate(&c, q)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Connection, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let patient = ok(insert(&c, "patients", json!({"name":"COB fixture"})));
        let mut coverages = Vec::new();
        for (i, percent) in [80, 50, 50].into_iter().enumerate() {
            let plan = ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":format!("Payer {i}"),"plan_name":"Fixture","coverage_percent":percent,"annual_max_cents":100000,"deductible_cents":0}),
            ));
            let enrollment = ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":patient["id"],"plan_id":plan["id"],"subscriber_id":format!("S{i}"),"subscriber_name":"Fixture","effective_date":"2020-01-01","priority":(i+1)*10}),
            ));
            coverages.push(json!({"enrollment_id":enrollment["id"],"expected":enrollment,"annual_used_cents":0,"deductible_met_cents":0,"rule":"standard","allowed_fees":[],"outcomes":[]}));
        }
        let procedure = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":patient["id"],"code":"FIXTURE","description":"Fictional procedure","fee_cents":10000}),
        ));
        (
            c,
            json!({"patient_id":patient["id"],"procedure_ids":[procedure["id"]],"service_date":"2030-01-01","coverages":coverages}),
        )
    }
    fn run(c: &Connection, q: &Value) -> ApiResult<Value> {
        calculate(c, serde_json::from_value(q.clone()).unwrap())
    }
    #[tokio::test]
    async fn context_is_minimal_and_successful_planning_has_no_writes() {
        let (c, q) = fixture();
        let id = q["procedure_ids"][0].as_i64().unwrap();
        let mut p = ok(record(&c, "procedures", id));
        p["private_clinical_text"] = json!("not a financial field");
        ok(save(&c, "procedures", id, &p));
        let counts = |c: &Connection| {
            c.query_row(
                "SELECT (SELECT count(*) FROM records),(SELECT count(*) FROM audit)",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .unwrap()
        };
        let before = counts(&c);
        let db = Arc::new(Mutex::new(c));
        let Json(ctx) = ok(context(
            State(db.clone()),
            axum::extract::Query(ContextQuery {
                patient_id: q["patient_id"].as_i64().unwrap(),
                service_date: q["service_date"].as_str().unwrap().into(),
            }),
        )
        .await);
        assert_eq!(ctx["coverages"].as_array().unwrap().len(), 3);
        assert_eq!(ctx["procedures"].as_array().unwrap().len(), 1);
        assert!(ctx["procedures"][0].get("private_clinical_text").is_none());
        let _ = ok(estimate(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(q).unwrap()),
        )
        .await);
        let c = ok(lock(&db));
        assert_eq!(counts(&c), before);
    }
    #[test]
    fn every_rule_uses_dated_ordinal_not_priority_number() {
        let (c, q) = fixture();
        for (rule, expected) in [
            ("basic", 1000),
            ("standard", 2000),
            ("traditional", 2000),
            ("maintenance", 500),
            ("carve_out", 0),
            ("secondary_medicaid", 1000),
        ] {
            let mut request = q.clone();
            request["coverages"][1]["rule"] = json!(rule);
            request["coverages"][1]["allowed_fees"] =
                json!([{"procedure_id":q["procedure_ids"][0],"cents":9000}]);
            request["coverages"][2]["rule"] = json!("secondary_medicaid");
            let r = ok(run(&c, &request));
            assert_eq!(
                r["coverage_results"][0]["lines"][0]["insurance_cents"],
                8000
            );
            assert_eq!(
                r["coverage_results"][1]["lines"][0]["insurance_cents"], expected,
                "{rule}"
            );
            assert_eq!(
                r["coverage_results"][2]["lines"][0]["insurance_cents"],
                2000 - expected
            );
            assert_eq!(
                r["coverage_results"][1]["lines"][0]["coordination"]["ordinal"],
                2
            );
            assert_eq!(r["totals"]["remaining_cents"], 0);
        }
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn maintenance_reprices_the_unpaid_allowance_for_every_prior_payer_before_rounding() {
        let (c, mut q) = fixture();
        let id = q["procedure_ids"][0].clone();
        q["coverages"][0]["outcomes"] = json!([{"procedure_id":id,"payment_cents":2101,"writeoff_cents":900,"deductible_cents":400,"source":"staff_recorded_paid","note":"Paid outside the office"}]);
        q["coverages"][1]["rule"] = json!("maintenance");
        q["coverages"][1]["allowed_fees"] = json!([{"procedure_id":id,"cents":9000}]);
        q["coverages"][2]["rule"] = json!("maintenance");
        let result = ok(run(&c, &q));
        let first = &result["coverage_results"][1]["lines"][0];
        assert_eq!(first["insurance_cents"], 3449);
        assert_eq!(first["coordination"]["adjusted_allowed_cents"], 6899);
        assert_eq!(first["coordination"]["base_estimate_cents"], 4500);
        let next = &result["coverage_results"][2]["lines"][0];
        assert_eq!(next["coordination"]["adjusted_allowed_cents"], 4450);
        assert_eq!(next["insurance_cents"], 2225);
        assert_eq!(result["totals"]["remaining_cents"], 1325);
        q["coverages"][1]["annual_used_cents"] = json!(99999);
        let capped = ok(run(&c, &q));
        assert_eq!(
            capped["coverage_results"][1]["lines"][0]["insurance_cents"],
            1
        );
        assert_eq!(
            capped["coverage_results"][2]["lines"][0]["insurance_cents"],
            3949
        );
        q["coverages"][1]["allowed_fees"][0]["cents"] = json!(1700);
        let zero = ok(run(&c, &q));
        assert_eq!(
            zero["coverage_results"][1]["lines"][0]["insurance_cents"],
            0
        );
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[test]
    fn traditional_caps_at_billed_less_payments_and_does_not_absorb_known_adjustments() {
        let (c, mut q) = fixture();
        let id = q["procedure_ids"][0].clone();
        q["coverages"][0]["outcomes"] = json!([{"procedure_id":id,"payment_cents":7000,"writeoff_cents":1500,"deductible_cents":0,"source":"staff_recorded_paid","note":"Paid"}]);
        q["coverages"][1]["allowed_fees"] = json!([{"procedure_id":id,"cents":8000}]);
        for (rule, expected) in [
            ("traditional", 3000),
            ("basic", 1000),
            ("standard", 1500),
            ("maintenance", 500),
            ("carve_out", 0),
        ] {
            q["coverages"][1]["rule"] = json!(rule);
            let r = ok(run(&c, &q));
            assert_eq!(
                r["coverage_results"][1]["lines"][0]["insurance_cents"], expected,
                "{rule}"
            );
            assert_eq!(
                r["totals"]["excess_cents"],
                if rule == "traditional" { 1500 } else { 0 }
            );
        }
    }
    #[test]
    fn explicit_zero_paid_estimated_writeoffs_and_excess_are_preserved() {
        let (c, mut q) = fixture();
        let id = q["procedure_ids"][0].clone();
        q["coverages"][0]["outcomes"] = json!([{"procedure_id":id,"payment_cents":0,"writeoff_cents":0,"deductible_cents":0,"source":"staff_recorded_paid","note":"Zero payer payment"}]);
        let r = ok(run(&c, &q));
        assert_eq!(r["coverage_results"][0]["lines"][0]["insurance_cents"], 0);
        assert_eq!(
            r["coverage_results"][1]["lines"][0]["insurance_cents"],
            5000
        );
        assert_eq!(r["lines"][0]["sources"][0]["payment_cents"], 0);
        assert_eq!(
            r["lines"][0]["sources"][0]["provenance"]["source"],
            "staff_recorded_paid"
        );
        q["coverages"][0]["outcomes"][0]["payment_cents"] = json!(6000);
        q["coverages"][0]["outcomes"][0]["writeoff_cents"] = json!(4000);
        q["coverages"][0]["outcomes"][0]["source"] = json!("staff_recorded_estimate");
        let r = ok(run(&c, &q));
        assert_eq!(r["coverage_results"][1]["lines"][0]["insurance_cents"], 0);
        q["coverages"][1]["rule"] = json!("basic");
        let r = ok(run(&c, &q));
        assert_eq!(
            r["coverage_results"][1]["lines"][0]["insurance_cents"],
            4000
        );
        assert_eq!(r["totals"]["excess_cents"], 4000);
        assert_eq!(r["totals"]["remaining_cents"], 0);
    }
    #[test]
    fn annual_limit_consumes_coordinated_amounts_in_procedure_order() {
        let (c, mut q) = fixture();
        let p = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":q["patient_id"],"code":"SECOND","description":"Second","fee_cents":10000}),
        ));
        let first = q["procedure_ids"][0].clone();
        q["procedure_ids"]
            .as_array_mut()
            .unwrap()
            .push(p["id"].clone());
        q["coverages"][0]["outcomes"] = json!([
            {"procedure_id":first,"payment_cents":9000,"writeoff_cents":0,"deductible_cents":0,"source":"staff_recorded_paid","note":"Fixture first"},
            {"procedure_id":p["id"],"payment_cents":0,"writeoff_cents":0,"deductible_cents":0,"source":"staff_recorded_paid","note":"Fixture second"}]);
        q["coverages"][1]["annual_used_cents"] = json!(95000);
        let r = ok(run(&c, &q));
        let second = &r["coverage_results"][1];
        assert_eq!(second["lines"][0]["insurance_cents"], 1000);
        assert_eq!(second["lines"][1]["insurance_cents"], 4000);
        assert_eq!(second["remaining_annual_cents"], 0);
    }
    #[test]
    fn supplied_outcomes_consume_actual_usage_before_later_procedures() {
        let (c, mut q) = fixture();
        let first = q["procedure_ids"][0].clone();
        let p = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":q["patient_id"],"code":"SECOND","description":"Second","fee_cents":10000}),
        ));
        q["procedure_ids"]
            .as_array_mut()
            .unwrap()
            .push(p["id"].clone());
        q["coverages"][0]["annual_used_cents"] = json!(90000);
        q["coverages"][0]["outcomes"] = json!([{"procedure_id":first,"payment_cents":2000,"writeoff_cents":0,"deductible_cents":0,"source":"staff_recorded_paid","note":"Actual paid"}]);
        let r = ok(run(&c, &q));
        let primary = &r["coverage_results"][0];
        assert_eq!(primary["lines"][0]["calculated_insurance_cents"], 8000);
        assert_eq!(primary["lines"][0]["insurance_cents"], 2000);
        assert_eq!(primary["lines"][1]["insurance_cents"], 8000);
        assert_eq!(primary["remaining_annual_cents"], 0);
        assert!(primary["totals"].get("patient_cents").is_none());
        assert!(primary["lines"][0].get("patient_cents").is_none());
        let plan_id = q["coverages"][0]["expected"]["plan_id"].as_i64().unwrap();
        let mut plan = ok(record(&c, "insurance_plans", plan_id));
        plan["deductible_cents"] = json!(5000);
        ok(save(&c, "insurance_plans", plan_id, &plan));
        q["coverages"][0]["outcomes"][0]["deductible_cents"] = json!(1000);
        let r = ok(run(&c, &q));
        let primary = &r["coverage_results"][0];
        assert_eq!(primary["lines"][0]["deductible_cents"], 1000);
        assert_eq!(primary["lines"][1]["deductible_cents"], 4000);
        assert_eq!(primary["lines"][1]["insurance_cents"], 4800);
    }
    #[test]
    fn supplied_outcome_works_with_unknown_coinsurance_without_invented_comparison() {
        let (c, mut q) = fixture();
        let id = q["procedure_ids"][0].clone();
        ok(insert(
            &c,
            "insurance_benefit_versions",
            json!({"scope":"enrollment","target_id":q["coverages"][0]["enrollment_id"],"revision":1,"rules":[{"label":"Unknown","matcher":{"kind":"all"},"percent":null,"priority":1,"effective_from":"2020-01-01","effective_through":""}]}),
        ));
        assert!(run(&c, &q).is_err());
        q["coverages"][0]["outcomes"] = json!([{"procedure_id":id,"payment_cents":2000,"writeoff_cents":0,"deductible_cents":0,"source":"staff_recorded_paid","note":"é".repeat(2000)}]);
        let r = ok(run(&c, &q));
        let first = &r["coverage_results"][0]["lines"][0];
        assert_eq!(first["insurance_cents"], 2000);
        assert!(first["calculated_insurance_cents"].is_null());
        assert!(first["coordination"]["base_estimate_cents"].is_null());
        assert!(first["coinsurance"]["percent"].is_null());
        assert_eq!(
            r["coverage_results"][1]["lines"][0]["insurance_cents"],
            5000
        );
    }
    #[test]
    fn invalid_inputs_and_stale_or_omitted_coverage_are_rejected_without_writes() {
        let (c, q) = fixture();
        let id = q["procedure_ids"][0].clone();
        let before: i64 = c
            .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        let mut variants = Vec::new();
        let mut v = q.clone();
        v["coverages"].as_array_mut().unwrap().pop();
        variants.push(v);
        let mut v = q.clone();
        v["coverages"].as_array_mut().unwrap().swap(0, 1);
        variants.push(v);
        let mut v = q.clone();
        v["coverages"][0]["expected"]["revision"] = json!(999);
        variants.push(v);
        let mut v = q.clone();
        v["coverages"][0]["allowed_fees"] = json!([{"procedure_id":id,"cents":10001}]);
        variants.push(v);
        let mut v = q.clone();
        v["coverages"][0]["outcomes"] = json!([{"procedure_id":id,"payment_cents":-1,"writeoff_cents":0,"deductible_cents":0,"source":"staff_recorded_paid","note":"Invalid"}]);
        variants.push(v);
        let mut v = q.clone();
        v["coverages"][0]["outcomes"] = json!([{"procedure_id":id,"payment_cents":0,"writeoff_cents":0,"deductible_cents":0,"source":"staff_recorded_paid","note":" "}]);
        variants.push(v);
        let mut v = q.clone();
        v["procedure_ids"] = json!([id, id]);
        variants.push(v);
        let mut v = q.clone();
        v["service_date"] = json!("2010-01-01");
        variants.push(v);
        for v in variants {
            assert!(run(&c, &v).is_err(), "{v}");
        }
        let other = ok(insert(&c, "patients", json!({"name":"Other"})));
        let mut v = q.clone();
        v["patient_id"] = other["id"].clone();
        assert!(run(&c, &v).is_err());
        let after: i64 = c
            .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after, before + 1); // Only the explicit fixture patient insertion.
        let mut v = q;
        v["unknown"] = json!(true);
        assert!(serde_json::from_value::<Request>(v).is_err());
    }
}
