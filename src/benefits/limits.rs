//! Dated, versioned rules for staff benefit projections. A patient-specific
//! edition replaces the plan's complete rule set until explicitly released.
use super::*;
use crate::code_rules::Matcher;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
mod evaluate;
pub(crate) use evaluate::Limits;
pub(crate) const EDITION: &str = "benefit_limit_editions";
pub(crate) const EVENT: &str = "benefit_service_dates";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/benefit-limits.js",
            asset(
                "text/javascript",
                include_str!("../../static/benefit-limits.js"),
            ),
        )
        .route("/api/benefits/limits", post(publish))
        .route("/api/benefits/dates", post(history))
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    label: String,
    matcher: Matcher,
    start: NaiveDate,
    through: Option<NaiveDate>,
    minimum_age: Option<u32>,
    through_age: Option<u32>,
    wait_months: u32,
    waive_deductible: bool,
    frequency: Option<Frequency>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Frequency {
    period: String,
    quantity: u32,
    months: Option<u32>,
    tooth: bool,
}
impl Rule {
    fn normalize(&mut self) -> ApiResult<()> {
        self.label = self.label.trim().to_string();
        if self.label.is_empty() || self.label.chars().count() > 100 {
            return Err(bad("Use a 1–100 character rule name."));
        }
        self.matcher.normalize()?;
        if !(1..=9998).contains(&self.start.year())
            || self
                .through
                .is_some_and(|day| day < self.start || day.year() > 9998)
        {
            return Err(bad("Check the rule’s effective dates."));
        }
        if self.minimum_age.unwrap_or(0) > self.through_age.unwrap_or(150)
            || self.through_age.is_some_and(|n| n > 150)
            || self.wait_months > 1200
        {
            return Err(bad(
                "Check the ages (0–150) and waiting period (0–1,200 months).",
            ));
        }
        if let Some(f) = &self.frequency {
            let period = matches!(f.period.as_str(), "benefit_year" | "lifetime")
                && f.months.is_none()
                || f.period == "rolling" && f.months.is_some_and(|n| (1..=1200).contains(&n));
            if !period || !(1..=100).contains(&f.quantity) {
                return Err(bad(
                    "Use 1–100 services per plan year, lifetime or rolling period of 1–1,200 months.",
                ));
            }
        } else if self.wait_months == 0
            && self.through_age.is_none()
            && self.minimum_age.is_none()
            && !self.waive_deductible
        {
            return Err(bad(
                "Set an age limit, waiting period, frequency or deductible waiver.",
            ));
        }
        Ok(())
    }
}
fn normalize(input: &Value) -> ApiResult<Vec<Rule>> {
    let mut rules = serde_json::from_value::<Vec<Rule>>(input.clone())
        .map_err(|_| bad("Check the rule fields, code group and date format."))?;
    if rules.len() > 40 {
        return Err(bad("Use at most 40 benefit rules per edition."));
    }
    let mut labels = BTreeSet::new();
    for rule in &mut rules {
        rule.normalize()?;
        if !labels.insert(rule.label.to_lowercase()) {
            return Err(bad("Give each rule a different name."));
        }
    }
    Ok(rules)
}
fn edition<'a>(versions: &'a [Value], scope: &str, id: i64) -> Option<&'a Value> {
    versions
        .iter()
        .rev()
        .find(|x| x["scope"] == scope && x["target_id"] == id)
}
pub(crate) fn stamp(mut v: Value, scope: &str, versions: &[Value]) -> Value {
    if let Some(item) = v["id"].as_i64().and_then(|id| edition(versions, scope, id)) {
        v["limit_edition_id"] = item["id"].clone();
    }
    v
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "scope",
            "target_id",
            "expected",
            "previous_id",
            "plan_edition_id",
            "inherit",
            "rules",
            "source",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, EDITION, &v)?;
    if let Some(old) = old {
        return Ok(Json(old));
    }
    choice(&v, "scope", &["plan", "enrollment"])?;
    let scope = text(&v, "scope")?;
    let personal = scope == "enrollment";
    let id = integer(&v, "target_id")?;
    let target = record(
        &tx,
        if personal {
            "enrollments"
        } else {
            "insurance_plans"
        },
        id,
    )?;
    let plan_id = if personal {
        integer(&target, "plan_id")?
    } else {
        id
    };
    let entries = list(&tx, EDITION)?;
    let last = edition(&entries, scope, id);
    let plan = edition(&entries, "plan", plan_id);
    if v["expected"] != target
        || json!(last.map(|x| &x["id"])) != v["previous_id"]
        || json!(plan.map(|x| &x["id"])) != v["plan_edition_id"]
    {
        return Err(conflict(
            "The coverage or benefit rules changed. Reopen the editor.",
        ));
    }
    let rules = normalize(&v["rules"])?;
    let inherit = v["inherit"]
        .as_bool()
        .ok_or_else(|| bad("Choose the rule source."))?;
    if inherit && (!personal || !rules.is_empty()) {
        return Err(bad(
            "Inheriting plan limits requires an enrollment without custom rules.",
        ));
    }
    if last.is_some_and(|x| x["rules"] == json!(rules) && x["inherit"] == inherit)
        || last.is_none() && (inherit || !personal && rules.is_empty())
    {
        return Err(bad("Change at least one benefit rule or the rule source."));
    }
    let edition = last.and_then(|x| x["edition"].as_i64()).unwrap_or(0) + 1;
    let entry = create(
        &tx,
        EDITION,
        json!({"scope":scope,"target_id":id,"patient_id":target["patient_id"],"plan_id":plan_id,"edition":edition,
    "previous_id":v["previous_id"],"plan_edition_id":v["plan_edition_id"],"inherit":inherit,"rules":rules,"source":source(&v)?,
    "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(entry))
}
fn live_events(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut out = BTreeMap::new();
    for event in list(c, EVENT)? {
        if let Some(id) = event["void_id"].as_i64() {
            out.remove(&id);
        } else {
            out.insert(integer(&event, "id")?, event);
        }
    }
    Ok(out)
}
async fn history(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "enrollment_id",
            "expected",
            "void_id",
            "day",
            "code",
            "tooth",
            "source",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(old) = old {
        return Ok(Json(old));
    }
    let pid = integer(&v, "patient_id")?;
    let eid = integer(&v, "enrollment_id")?;
    let e = on_patient(&tx, pid, "enrollments", eid)?;
    if v["expected"] != e {
        return Err(conflict("Enrollment changed. Check the coverage again."));
    }
    let key = balance::coverage_key(&e);
    let events = live_events(&tx)?;
    let mut row = json!({"patient_id":pid,"enrollment_id":eid,"plan_id":e["plan_id"],"coverage_key":key,
   "source":source(&v)?,"request_id":v["request_id"],"fingerprint":fp});
    if !v["void_id"].is_null() {
        let id = integer(&v, "void_id")?;
        if !events
            .get(&id)
            .is_some_and(|x| x["patient_id"] == pid && x["enrollment_id"] == eid)
        {
            return Err(conflict(
                "Choose a current outside date for this enrollment.",
            ));
        }
        if ["day", "code", "tooth"].iter().any(|k| !v[k].is_null()) {
            return Err(bad(
                "Void a date without replacement fields. Add any corrected date separately.",
            ));
        }
        row["void_id"] = json!(id);
    } else {
        let day = workflow::past_day(&v, "day")?;
        let patient = record(&tx, "patients", pid)?;
        if patient["dob"].as_str().is_some_and(|s| !s.is_empty()) && day < date(&patient, "dob")? {
            return Err(bad(
                "An outside service cannot precede the patient’s date of birth.",
            ));
        }
        let code = code_rules::code(text(&v, "code")?)?;
        let tooth = workflow::optional(&v, "tooth")?.trim().to_ascii_uppercase();
        if !tooth.is_empty() && !teeth::universal(&tooth) {
            return Err(bad("Choose a valid tooth or leave it blank."));
        }
        if events.values().any(|x| {
            x["patient_id"] == pid
                && x["coverage_key"] == key
                && x["day"] == day.to_string()
                && x["code"] == code
                && x["tooth"] == tooth
        }) {
            return Err(conflict("This outside service date is already recorded."));
        }
        row["day"] = json!(day);
        row["code"] = json!(code);
        row["tooth"] = json!(tooth);
    }
    let out = create(&tx, EVENT, row)?;
    tx.commit()?;
    Ok(Json(out))
}
