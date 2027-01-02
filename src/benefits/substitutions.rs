//! A plan may use a lower allowance for the actual procedure. No rule
//! changes the charted code, billed charge, submitted claim or ledger.
use super::*;
use serde::{Deserialize, Serialize};
pub(crate) mod practice;

pub(crate) const VERSION: &str = "benefit_substitution_versions";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/substitutions.js",
            asset(
                "text/javascript",
                include_str!("../../static/substitutions.js"),
            ),
        )
        .route(
            "/substitutions.css",
            asset("text/css", include_str!("../../static/substitutions.css")),
        )
        .route("/api/benefits/substitutions/check", post(preview))
        .route("/api/benefits/substitutions/save", post(publish))
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialOrd, Ord, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Area {
    All,
    Posterior,
    Molar,
    SecondMolar,
}
impl Area {
    // Universal tooth designations. No inference for missing site data
    // or supernumerary teeth, which are eligible only for an all-site rule.
    fn for_tooth(v: &str) -> Self {
        match v {
            "2" | "15" | "18" | "31" | "A" | "J" | "K" | "T" => Self::SecondMolar,
            "1" | "3" | "14" | "16" | "17" | "19" | "30" | "32" | "B" | "I" | "L" | "S" => {
                Self::Molar
            }
            "4" | "5" | "12" | "13" | "20" | "21" | "28" | "29" => Self::Posterior,
            _ => Self::All,
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    code: String,
    area: Area,
    substitute: Option<String>,
    effective_from: NaiveDate,
    effective_through: Option<NaiveDate>,
}
impl Rule {
    fn eligible(&self, code: &str, area: Area, day: NaiveDate) -> bool {
        self.code == code
            && area >= self.area
            && self.effective_from <= day
            && self.effective_through.is_none_or(|last| last >= day)
    }
    fn overlaps(&self, other: &Self) -> bool {
        self.code == other.code
            && self.area == other.area
            && self
                .effective_through
                .is_none_or(|day| other.effective_from <= day)
            && other
                .effective_through
                .is_none_or(|day| self.effective_from <= day)
    }
}
fn parse(v: &Value) -> ApiResult<Vec<Rule>> {
    let all = v
        .as_array()
        .filter(|a| a.len() <= 200)
        .ok_or_else(|| bad("Use up to two hundred substitution rules."))?;
    let mut rules = Vec::<Rule>::new();
    for item in all {
        canonical_day(text(item, "effective_from")?)?;
        if !item["effective_through"].is_null() {
            canonical_day(text(item, "effective_through")?)?;
        }
        let mut r: Rule = serde_json::from_value(item.clone())
            .map_err(|_| bad("Check the procedure, tooth group and dates for this rule."))?;
        r.code = code_rules::code(&r.code)?;
        if item.get("substitute").is_none() {
            return Err(bad(
                "Choose a substitute code or explicitly keep the charted fee.",
            ));
        }
        if let Some(s) = &mut r.substitute {
            *s = code_rules::code(s)?;
            if *s == r.code {
                return Err(bad(
                    "Choose a different substitute code or keep the charted fee.",
                ));
            }
        }
        if !(1..=9999).contains(&r.effective_from.year())
            || r.effective_through
                .is_some_and(|to| to < r.effective_from || to.year() > 9999)
        {
            return Err(bad("The end date must be on or after the effective date."));
        }
        if rules.iter().any(|x| x.overlaps(&r)) {
            return Err(bad(
                "Dates overlap within the same charted code and tooth group.",
            ));
        }
        rules.push(r);
    }
    rules.sort_by(|a, b| {
        (&a.code, a.area, a.effective_from).cmp(&(&b.code, b.area, b.effective_from))
    });
    Ok(rules)
}

#[derive(Default)]
pub(crate) struct Table {
    version_id: Option<i64>,
    rules: Vec<Rule>,
    fallback_id: Option<i64>,
    fallback: Vec<Rule>,
}
impl Table {
    pub(crate) fn load(c: &Connection, plan: &Value) -> ApiResult<Self> {
        let rows = list(c, VERSION)?;
        let mut table = Self::default();
        if let Some(entry) = latest(&rows, plan) {
            table.version_id = Some(integer(entry, "id")?);
            table.rules = parse(&entry["rules"])?;
        }
        table.fallback(&rows, plan)?;
        Ok(table)
    }
    fn fallback(&mut self, rows: &[Value], plan: &Value) -> ApiResult<()> {
        if let Some(entry) = practice::active(rows, plan) {
            self.fallback_id = Some(integer(entry, "id")?);
            self.fallback = parse(&entry["rules"])?;
        }
        Ok(())
    }
    pub(crate) fn allowance(
        &self,
        c: &Connection,
        plan: &Value,
        p: &Value,
        day: NaiveDate,
        mut normal: Value,
    ) -> ApiResult<Value> {
        if self.rules.is_empty() && self.fallback.is_empty() {
            return Ok(normal);
        }
        let tooth = p["tooth"].as_str().unwrap_or("");
        let code = text(p, "code")?.to_ascii_uppercase();
        let group = Area::for_tooth(tooth);
        let chosen = self
            .rules
            .iter()
            .filter(|r| r.eligible(&code, group, day))
            .max_by_key(|r| r.area)
            .map(|r| (r, "plan", self.version_id))
            .or_else(|| {
                self.fallback
                    .iter()
                    .filter(|r| r.eligible(&code, group, day))
                    .max_by_key(|r| r.area)
                    .map(|r| (r, "practice", self.fallback_id))
            });
        let Some((rule, scope, version)) = chosen else {
            return Ok(normal);
        };
        let original = integer(&normal, "allowed_cents")?;
        let mut detail = json!({"version_id":version,"scope":scope,"rule":rule,"original_cents":original,"service_date":day,"tooth":tooth});
        let mut adjusted = original;
        let outcome = if normal["source"] == "manual_allowed_fee" {
            "manual"
        } else if let Some(code) = &rule.substitute {
            let selected = fee_schedules::select(c, plan, code, day, integer(p, "fee_cents")?)?;
            let scheduled = selected["scheduled_cents"].as_i64();
            detail["fee"] = selected;
            match scheduled {
                None => "missing",
                Some(fee) if fee >= original => "no_reduction",
                Some(fee) => {
                    if fee < 0 {
                        return Err(bad("Check the substitute allowance."));
                    }
                    adjusted = fee;
                    "applied"
                }
            }
        } else {
            "original"
        };
        detail["outcome"] = json!(outcome);
        detail["reduction_cents"] = json!(original - adjusted);
        normal["substitution"] = detail;
        normal["allowed_cents"] = json!(adjusted);
        Ok(normal)
    }
}
fn check(c: &Connection, v: &Value) -> ApiResult<Value> {
    if v["scope"] == "practice" {
        return practice::review(c, v);
    }
    object(
        v,
        &["plan_id", "expected_plan", "previous_id", "rules", "sample"],
    )?;
    let plan = record(c, "insurance_plans", integer(v, "plan_id")?)?;
    let editions = list(c, VERSION)?;
    let previous = latest(&editions, &plan);
    if v["expected_plan"] != plan
        || previous.map(|p| &p["id"]).unwrap_or(&Value::Null) != &v["previous_id"]
    {
        return Err(conflict(
            "This plan or its substitution rules changed. Reopen the plan.",
        ));
    }
    let rules = parse(&v["rules"])?;
    let prior = previous.map_or(&Value::Null, |p| &p["rules"]);
    let candidate = json!(rules);
    let mut table = Table {
        rules,
        ..Table::default()
    };
    table.fallback(&editions, &plan)?;
    let mut report = json!({"plan_id":plan["id"],"name":plan["plan_name"],"rules":candidate,"changed":if previous.is_none(){!table.rules.is_empty()}else{prior!=&candidate},
        "previous_id":v["previous_id"],"schedule_version_id":plan["fee_schedule_version_id"]});
    report["shared_id"] = json!(table.fallback_id);
    report["fee_gaps"] = json!(gaps(
        c,
        plan["fee_schedule_version_id"].as_i64(),
        &candidate
    )?);
    if !v["sample"].is_null() {
        let test = &v["sample"];
        object(test, &["code", "tooth", "billed_cents", "service_date"])?;
        let fee = amount(test, "billed_cents")?;
        let code = code_rules::code(text(test, "code")?)?;
        let tooth = test["tooth"]
            .as_str()
            .ok_or_else(|| bad("Enter a tooth or leave it blank."))?
            .trim()
            .to_ascii_uppercase();
        if !tooth.is_empty() && !teeth::universal(&tooth) {
            return Err(bad("Use a Universal tooth number or leave it blank."));
        }
        let service = canonical_day(text(test, "service_date")?)?;
        let procedure = json!({"code":code,"tooth":tooth,"fee_cents":fee});
        let selection = fee_schedules::select(c, &plan, &code, service, fee)?;
        report["sample"] = json!({"service_date":service,"code":code,"tooth":tooth,"billed_cents":fee,
           "current":Table::load(c,&plan)?.allowance(c,&plan,&procedure,service,selection.clone())?,
           "proposed":table.allowance(c,&plan,&procedure,service,selection)?});
    }
    report["digest"] = json!(sha256_hex(&json!([&report, v]).to_string()));
    Ok(report)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(check(&c, &v)?))
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["selection", "digest", "source", "request_id", "confirm"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, VERSION, &v)?;
    if let Some(saved) = old {
        return Ok(Json(saved));
    }
    let input = &v["selection"];
    let view = check(&tx, input)?;
    if view["digest"] != v["digest"] {
        return Err(conflict("Review the changed allowance rules again."));
    }
    if view["changed"] != true {
        return Err(bad("Change at least one substitution rule."));
    }
    let edition = if let Some(id) = view["previous_id"].as_i64() {
        integer(&record(&tx, VERSION, id)?, "edition")?
            .checked_add(1)
            .ok_or_else(|| bad("Edition limit reached."))?
    } else {
        1
    };
    let mut entry = json!({"previous_id":view["previous_id"],"edition":edition,"rules":view["rules"],"source":source(&v)?,"request_id":v["request_id"],"fingerprint":fp});
    let keys: &[&str] = if view["scope"] == "practice" {
        &["scope", "plan_ids", "affected", "impact"]
    } else {
        &["plan_id", "schedule_version_id", "shared_id"]
    };
    for k in keys {
        entry[*k] = view[*k].clone();
    }
    let entry = create(&tx, VERSION, entry)?;
    tx.commit()?;
    Ok(Json(entry))
}
// Report the first uncovered day per alternate before a table is published.
// Adjacent price intervals are continuous. A zero fee still prices that day.
pub(crate) fn gaps(c: &Connection, version: Option<i64>, rules: &Value) -> ApiResult<Vec<Value>> {
    let rules = parse(rules)?;
    if !rules.iter().any(|r| r.substitute.is_some()) {
        return Ok(Vec::new());
    }
    let last = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap();
    let mut prices = std::collections::BTreeMap::<String, Vec<(NaiveDate, NaiveDate)>>::new();
    if let Some(id) = version {
        let v = record(c, "fee_schedule_versions", id)?;
        if v["purpose"].as_str().unwrap_or("allowed") != "allowed" {
            return Err(bad("Select an allowed fee schedule."));
        }
        for fee in v["fees"].as_array().into_iter().flatten() {
            let from = date(fee, "effective_from")?;
            let through = if fee["effective_through"] == "" {
                last
            } else {
                date(fee, "effective_through")?
            };
            prices
                .entry(text(fee, "code")?.to_string())
                .or_default()
                .push((from, through));
        }
        for ranges in prices.values_mut() {
            ranges.sort_unstable();
        }
    }
    let mut missing = Vec::new();
    'rule: for r in rules {
        let Some(code) = r.substitute else { continue };
        let mut day = r.effective_from;
        for &(start, end) in prices.get(&code).into_iter().flatten() {
            if end < day {
                continue;
            }
            if start > day {
                break;
            }
            if end >= r.effective_through.unwrap_or(last) {
                continue 'rule;
            }
            day = end
                .succ_opt()
                .ok_or_else(|| bad("Fee date is out of range."))?;
        }
        missing.push(json!({"code":r.code,"area":r.area,"substitute":code,"missing_from":day}));
    }
    Ok(missing)
}
