//! Reviewed office estimates for multiple dental contracts. These reuse
//! the same dated balances and procedure ordering as individual quotes.
//! A reduction is selected once per service and never summed across plans.
use super::*;
use std::collections::{HashMap, HashSet};
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/joint-projections.js",
            asset(
                "text/javascript",
                include_str!("../../../static/joint-projections.js"),
            ),
        )
        .route("/api/benefits/coordination", post(options))
}
struct Coverage<'a> {
    enrollment: &'a Value,
    plan: Value,
    balance: Value,
}
fn active<'a>(
    c: &Connection,
    h: &'a balance::History,
    pid: i64,
    day: NaiveDate,
) -> ApiResult<Vec<Coverage<'a>>> {
    let mut plans = Vec::new();
    let mut keys = HashSet::new();
    for enrollment in h.enrollments.iter().filter(|x| x["patient_id"] == pid) {
        if !finance::coverage_contains(enrollment, day)? {
            continue;
        }
        let plan = record(c, "insurance_plans", integer(enrollment, "plan_id")?)?;
        if plan["is_medical"] == true {
            continue;
        }
        let balance = h.summary(c, enrollment, day)?;
        if !keys.insert((integer(&plan, "id")?, balance["member_key"].to_string())) {
            return Err(conflict(
                "Review duplicate enrollment under the same plan and subscriber.",
            ));
        }
        plans.push(Coverage {
            enrollment,
            plan,
            balance,
        });
    }
    plans.sort_by_key(|x| {
        (
            x.enrollment["priority"].as_i64(),
            x.enrollment["id"].as_i64(),
        )
    });
    if !(2..=10).contains(&plans.len()) {
        return Err(conflict(
            "Use two to ten active dental coverages on this service date.",
        ));
    }
    if plans
        .windows(2)
        .any(|s| s[0].enrollment["priority"] == s[1].enrollment["priority"])
    {
        return Err(conflict(
            "Resolve overlapping insurance priorities before coordinating this projection.",
        ));
    }
    Ok(plans)
}
fn validate_anchor(plans: &[Coverage<'_>], q: &Value) -> ApiResult<()> {
    let id = integer(q, "enrollment_id")?;
    if !plans
        .iter()
        .any(|p| p.enrollment["id"] == id && p.balance["digest"] == q["digest"])
    {
        return Err(conflict(
            "Refresh this dental coverage and its benefit balance first.",
        ));
    }
    Ok(())
}
async fn options(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &q,
        &["patient_id", "service_date", "enrollment_id", "digest"],
    )?;
    let c = lock(&db)?;
    let h = balance::History::load(&c)?;
    let plans = active(
        &c,
        &h,
        integer(&q, "patient_id")?,
        date(&q, "service_date")?,
    )?;
    validate_anchor(&plans, &q)?;
    let rows=plans.iter().map(|p|{
        let b=&p.balance;
        json!({"enrollment_id":p.enrollment["id"],"carrier":b["carrier"],"plan_name":b["plan_name"],
          "priority":p.enrollment["priority"],"digest":b["digest"],"remaining_cents":b["remaining_cents"],
          "available_cents":b["available_cents"],"unmet_cents":b["unmet_cents"],"projected_unmet_cents":b["projected_unmet_cents"],
          "from":b["from"],"through":b["through"]})
    }).collect::<Vec<_>>();
    audit(
        &c,
        "review_dental_coverages",
        "enrollments",
        integer(&q, "enrollment_id")?,
    )?;
    Ok(Json(json!({"coverages":rows})))
}
struct Amounts {
    paid: i64,
    reduction: i64,
    position: usize,
}
fn context(
    plan: &Value,
    c: &Connection,
    day: NaiveDate,
    rule: coordination::Rule,
    ordinal: usize,
    totals: &HashMap<i64, Amounts>,
) -> ApiResult<coordination::Context> {
    let mut lines = HashMap::new();
    for (&id, acc) in totals {
        let p = record(c, "procedures", id)?;
        let fee = integer(&p, "fee_cents")?;
        let selection = fee_schedules::select(c, plan, text(&p, "code")?, day, fee)?;
        lines.insert(
            id,
            coordination::Line {
                fee_selection: selection,
                prior_payment_cents: acc.paid,
                prior_writeoff_cents: acc.reduction.min(fee - acc.paid),
                sources: vec![],
                outcome: None,
            },
        );
    }
    Ok(coordination::Context {
        rule,
        ordinal,
        lines,
    })
}
pub(super) fn calculate(c: &Connection, h: &balance::History, q: &Value) -> ApiResult<Value> {
    object(
        q,
        &[
            "patient_id",
            "enrollment_id",
            "digest",
            "service_date",
            "procedure_ids",
            "include_pending",
            "coordination",
        ],
    )?;
    let pid = integer(q, "patient_id")?;
    let day = date(q, "service_date")?;
    let plans = active(c, h, pid, day)?;
    validate_anchor(&plans, q)?;
    let config = &q["coordination"];
    object(config, &["coverages", "contract"])?;
    let policy = text(config, "contract")?;
    if !matches!(policy, "primary" | "lowest" | "none") {
        return Err(bad(
            "Choose how to estimate a single contractual reduction.",
        ));
    }
    let choices = config["coverages"]
        .as_array()
        .filter(|a| a.len() == plans.len())
        .ok_or_else(|| conflict("Review all active dental coverages again."))?;
    let mut totals = HashMap::new();
    let mut reports = Vec::new();
    let mut selected_id = None;
    let mut needs_review = false;
    let mut verified = Vec::new();
    for (i, (p, choice)) in plans.iter().zip(choices).enumerate() {
        object(choice, &["enrollment_id", "rule", "digest"])?;
        let enrollment = &p.enrollment["id"];
        if choice["enrollment_id"] != *enrollment || choice["digest"] != p.balance["digest"] {
            return Err(conflict(
                "Coverage terms, order or usage changed. Reopen the coordination choices.",
            ));
        }
        if *enrollment == q["enrollment_id"] {
            selected_id = Some(integer(&p.plan, "id")?);
        }
        let method = text(choice, "rule")?;
        let ctx = if i == 0 {
            if method != "primary" {
                return Err(bad("Use the first coverage as primary."));
            }
            None
        } else {
            let rule: coordination::Rule = serde_json::from_value(json!(method))
                .map_err(|_| bad("Choose a coordination method for each additional plan."))?;
            if matches!(rule, coordination::Rule::SecondaryMedicaid) {
                return Err(bad(
                    "Use manual coordination to review a required public-plan adjustment.",
                ));
            }
            Some(context(&p.plan, c, day, rule, i + 1, &totals)?)
        };
        let single = json!({"patient_id":pid,"service_date":day,"procedure_ids":q["procedure_ids"],"include_pending":q["include_pending"],"digest":p.balance["digest"],"enrollment_id":enrollment});
        let mut report = project(c, &single, &p.balance, ctx.as_ref())?;
        needs_review |= report["review_needed"] == true;
        for l in report["lines"]
            .as_array()
            .ok_or_else(|| bad("Missing projected services."))?
        {
            let id = integer(l, "procedure_id")?;
            let sum = totals.entry(id).or_insert(Amounts {
                paid: 0,
                reduction: 0,
                position: 0,
            });
            sum.paid += integer(l, "insurance_cents")?;
            let fee = integer(l, "fee_cents")?;
            if !(0..=fee).contains(&sum.paid) {
                return Err(conflict(
                    "Review insurance amounts exceeding the original fee.",
                ));
            }
            let amount = l["contract"]["reduction_cents"].as_i64().unwrap_or(0);
            if (policy == "lowest" || policy == "primary" && i == 0) && amount > sum.reduction {
                sum.reduction = amount;
                sum.position = i + 1;
            }
        }
        verified.push(
            report
                .as_object_mut()
                .and_then(|r| r.remove("digest"))
                .ok_or_else(|| bad("Missing verification of plan terms."))?,
        );
        report["rule"] = json!(method);
        reports.push(report);
    }
    let first = &reports[0];
    let mut lines = Vec::new();
    let mut insurance = 0;
    let mut discount = 0;
    for l in first["lines"].as_array().unwrap() {
        let sum = &totals[&integer(l, "procedure_id")?];
        let fee = integer(l, "fee_cents")?;
        let reduction = sum.reduction.min(fee - sum.paid);
        insurance += sum.paid;
        discount += reduction;
        lines.push(json!({"procedure_id":l["procedure_id"],"description":l["description"],"code":l["code"],"fee_cents":fee,
            "surfaces":l["surfaces"],"tooth":l["tooth"],"deductible_cents":l["deductible_cents"],
            "insurance_cents":sum.paid,"patient_cents":fee-sum.paid-reduction,
            "contract":{"reduction_cents":reduction,"before_cap_cents":sum.reduction,"position":sum.position}}));
    }
    let fee = integer(&first["totals"], "fee_cents")?;
    let mut report = json!({"patient_id":pid,"patient_name":first["patient_name"],"service_date":day,
       "enrollment_id":q["enrollment_id"],"plan_id":selected_id,"include_pending":q["include_pending"],"review_needed":needs_review,
       "carrier":"Coordinated benefits","plan_name":format!("{} dental plans",plans.len()),"plans":reports,"contract_basis":policy,"lines":lines,
       "totals":{"fee_cents":fee,"deductible_cents":first["totals"]["deductible_cents"],"insurance_cents":insurance,
         "reduction_cents":discount,"patient_cents":fee-insurance-discount}});
    report["digest"] = json!(sha256_hex(&json!([q, verified, &report]).to_string()));
    Ok(report)
}
