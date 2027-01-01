//! The reporting date is a worklist target. The claim uses the actual service
//! date from the charge, never a target or the day a batch happens to run.
use super::*;
use chrono::{Datelike, Months};

fn keyed(c: &Connection, k: &str) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, k)?
        .into_iter()
        .map(|v| Ok((integer(&v, "id")?, v)))
        .collect()
}
struct Context {
    today: NaiveDate,
    procedures: BTreeMap<i64, Value>,
    charges: BTreeMap<i64, Value>,
    billed: BTreeMap<(i64, i64), Value>,
    by_stage: BTreeMap<(i64, i64, String), Value>,
}
impl Context {
    fn load(c: &Connection) -> ApiResult<Self> {
        let mut billed = BTreeMap::new();
        let mut by_stage = BTreeMap::new();
        for claim in list(c, "claims")?
            .into_iter()
            .filter(|v| v["status"] != "void")
        {
            let Some(e) = claim["enrollment_id"].as_i64() else {
                continue;
            };
            if let Some(ortho) = claim.get("orthodontics") {
                by_stage.insert(
                    (
                        e,
                        integer(ortho, "case_id")?,
                        text(ortho, "key")?.to_owned(),
                    ),
                    claim.clone(),
                );
            }
            for line in claim["lines"].as_array().into_iter().flatten() {
                if let Some(id) = line["procedure_id"].as_i64() {
                    billed.insert((e, id), claim.clone());
                }
            }
        }
        let charges = list(c, "ledger")?
            .into_iter()
            .filter(|l| l["kind"] == "charge")
            .filter_map(|l| l["procedure_id"].as_i64().map(|id| (id, l)))
            .collect();
        Ok(Self {
            today: Local::now().date_naive(),
            procedures: keyed(c, "procedures")?,
            charges,
            billed,
            by_stage,
        })
    }
}

fn periodic(rule: &Value, key: &str) -> ApiResult<Option<NaiveDate>> {
    let interval = integer(rule, "interval")?;
    let Some(n) = key.strip_prefix("visit-") else {
        return Ok(None);
    };
    if interval == 0 {
        return Ok(None);
    }
    let n = n.parse::<u32>().map_err(|_| bad("Invalid stage"))?;
    let first = date(rule, "first_due")?;
    Ok(Some(
        first
            .checked_add_months(Months::new((n - 1) * interval as u32))
            .ok_or_else(|| bad("Invalid claim schedule"))?,
    ))
}
fn remaining(placement: NaiveDate, service: NaiveDate, total: i64) -> i64 {
    let elapsed = (service.year() - placement.year()) * 12 + service.month() as i32
        - placement.month() as i32;
    let partial = elapsed > 0
        && placement
            .checked_add_months(Months::new(elapsed as u32))
            .is_some_and(|d| d > service);
    (total - i64::from(elapsed) + i64::from(partial)).clamp(0, total)
}
struct Payer<'a> {
    enrollment: &'a Value,
    plan: &'a Value,
    rule: &'a Value,
    case: &'a Value,
    account: &'a ortho_billing::Account,
}
impl Payer<'_> {
    fn rows(&self, ctx: &Context) -> ApiResult<Vec<Value>> {
        let Self {
            enrollment: e,
            plan,
            rule: r,
            case,
            account,
        } = self;
        let pid = integer(case, "patient_id")?;
        let id = integer(case, "id")?;
        let enrolled = integer(e, "id")?;
        let placement = date(r, "placement_date")?;
        let months = integer(r, "months")?;
        let expiry = date(r, "end")?;
        let pending_setup = if account.closed {
            Some("Billing schedule closed")
        } else if r["active"] != true {
            Some("Rule paused")
        } else if account.schedule_id != r["schedule_id"] {
            Some("Review the revised fee schedule")
        } else if r["coverage_version"] != version(e, plan) || plan["is_medical"] == true {
            Some("Review coverage changes")
        } else {
            None
        };
        let mut rows = vec![];
        for stage in account.schedule["stages"].as_array().into_iter().flatten() {
            let key = text(stage, "key")?;
            if key == "start" && account.schedule["is_transfer"] == true {
                continue;
            }
            let proc = account.links.get(key).copied();
            let service = proc.and_then(|p| ctx.procedures.get(&p));
            let charge = proc.and_then(|p| ctx.charges.get(&p));
            let when = charge.map(accounts::ledger_day).transpose()?;
            let target = periodic(r, key)?;
            let due = target.or(when).unwrap_or(date(stage, "target")?);
            let existing = ctx
                .by_stage
                .get(&(enrolled, id, key.to_string()))
                .or_else(|| proc.and_then(|p| ctx.billed.get(&(enrolled, p))));
            let stamp = when.map(|d| remaining(placement, d, months));
            let info = if let Some(s) = service {
                json!({"id":s["id"],"code":s["code"],"fee_cents":s["fee_cents"],"status":s["status"]})
            } else {
                Value::Null
            };
            let reason = if let Some(label) = pending_setup {
                label
            } else if target.is_some_and(|d| d > expiry) {
                "Periodic date exceeds treatment term"
            } else if when.is_none() && due > ctx.today {
                "Scheduled for later"
            } else if service.is_none() {
                "Link a procedure on the fee schedule"
            } else if service.is_some_and(|s| s["patient_id"] != pid) {
                "Review the service link"
            } else if service.is_some_and(|s| s["status"] != "completed") {
                "Service not completed"
            } else if charge.is_none() {
                "No billed charge"
            } else if charge.is_some_and(|ch| {
                ch["patient_id"] != pid || ch["amount_cents"] != info["fee_cents"]
            }) {
                "Reconcile the charge and procedure"
            } else if when.is_some_and(|day| day < placement) {
                "Service predates placement"
            } else if when.is_some_and(|day| day > expiry) {
                "Service follows the treatment term"
            } else if when.is_some_and(|day| day > ctx.today) {
                "Service date is in the future"
            } else if let Some(day) = when
                && !finance::coverage_contains(e, day)?
            {
                "Coverage excludes this service date"
            } else if ctx.today < due {
                "Scheduled for later"
            } else {
                ""
            };
            let attach = existing.is_some_and(|claim| {
                claim["orthodontics"].is_null()
                    && claim["status"] == "draft"
                    && claim["lines"].as_array().is_some_and(|l| l.len() == 1)
                    && claim["service_date"] == json!(when)
                    && claim["total_cents"] == info["fee_cents"]
                    && claim["enrollment_snapshot"]["subscriber_id"] == e["subscriber_id"]
                    && claim["enrollment_snapshot"]["subscriber_name"] == e["subscriber_name"]
                    && claim["enrollment_snapshot"]["relationship"] == e["relationship"]
                    && claim["priority"] == e["priority"]
                    && claim["plan_snapshot"]["carrier"] == plan["carrier"]
            });
            let (status, message) = if existing.is_some() && !attach {
                ("claimed", "Existing claim")
            } else if matches!(reason, "Rule paused" | "Billing schedule closed") {
                ("paused", reason)
            } else if reason == "Scheduled for later" {
                ("future", reason)
            } else if !reason.is_empty() {
                ("review", reason)
            } else if attach {
                ("ready", "Add details to draft")
            } else {
                ("ready", "Create draft")
            };
            rows.push(json!({"patient_id":pid,"case_id":id,"enrollment_id":enrolled,"carrier":plan["carrier"],"priority":e["priority"],"provider":case["provider"],
          "rule_id":r["id"],"schedule_id":account.schedule_id,"key":key,"title":stage["title"],"target_cents":stage["amount_cents"],
          "service":info,"service_date":when,"charge_id":charge.map(|ch|&ch["id"]),"due":due,"placement_date":placement,"months":months,"remaining":stamp,
          "claim_id":existing.map(|c|&c["id"]),"claim_status":existing.map(|c|&c["status"]),"status":status,"message":message}));
        }
        Ok(rows)
    }
}
pub(super) fn build(c: &Connection) -> ApiResult<Value> {
    let context = Context::load(c)?;
    let cases = keyed(c, "ortho_cases")?;
    let plans = keyed(c, "insurance_plans")?;
    let mut memberships = BTreeMap::<i64, Vec<Value>>::new();
    for e in list(c, "enrollments")? {
        memberships
            .entry(integer(&e, "patient_id")?)
            .or_default()
            .push(e);
    }
    let mut rules = BTreeMap::new();
    for r in list(c, RULE)? {
        rules.insert((integer(&r, "case_id")?, integer(&r, "enrollment_id")?), r);
    }
    let mut setups = vec![];
    let mut rows = vec![];
    for (id, account) in ortho_billing::accounts(c, None)? {
        let Some(case) = cases.get(&id) else { continue };
        let pid = integer(case, "patient_id")?;
        let mut payers = vec![];
        for e in memberships.get(&pid).into_iter().flatten() {
            let Some(plan) = plans.get(&integer(e, "plan_id")?) else {
                continue;
            };
            let rule = rules.get(&(id, integer(e, "id")?));
            if let Some(rule) = rule {
                rows.extend(
                    Payer {
                        enrollment: e,
                        plan,
                        rule,
                        case,
                        account: &account,
                    }
                    .rows(&context)?,
                );
            } else if plan["is_medical"] == true {
                continue;
            }
            payers.push(json!({"enrollment_id":e["id"],"carrier":plan["carrier"],"priority":e["priority"],"version":version(e,plan),"rule_id":rule.map(|x|&x["id"]),"medical":plan["is_medical"]==true}));
        }
        setups.push(json!({"patient_id":pid,"case_id":id,"provider":case["provider"],"schedule_id":account.schedule_id,"closed":account.closed,
        "start":account.schedule["terms"]["start"],"end":account.schedule["terms"]["end"],"transfer":account.schedule["is_transfer"],"payers":payers}));
    }
    rows.sort_by(|a, b| {
        a["due"]
            .as_str()
            .cmp(&b["due"].as_str())
            .then_with(|| a["patient_id"].as_i64().cmp(&b["patient_id"].as_i64()))
    });
    Ok(json!({"date":context.today,"setups":setups,"rows":rows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ortho_claims_month_end_is_anchored_to_first_date_and_placement() {
        let placement = NaiveDate::from_ymd_opt(2028, 1, 31).unwrap();
        let rule = json!({"first_due":"2028-01-31","interval":1});
        let date_of = |key| periodic(&rule, key).ok().flatten().unwrap();
        assert_eq!(date_of("visit-2").to_string(), "2028-02-29");
        assert_eq!(date_of("visit-3").to_string(), "2028-03-31");
        assert_eq!(remaining(placement, date_of("visit-2"), 12), 11);
        assert_eq!(
            remaining(placement, date_of("visit-2").pred_opt().unwrap(), 12),
            12
        );
    }
}
