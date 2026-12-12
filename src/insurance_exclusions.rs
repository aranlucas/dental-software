//! Versioned explicit exclusion decisions, independent of coinsurance.
use super::*;
use axum::extract::Query;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Matcher {
    All,
    Codes { codes: Vec<String> },
    Range { from: String, to: String },
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    label: String,
    matcher: Matcher,
    excluded: bool,
    #[serde(default)]
    teeth: Vec<String>,
    priority: i64,
    effective_from: String,
    effective_through: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SaveRules {
    scope: String,
    target_id: i64,
    revision: i64,
    expected: Value,
    rules: Vec<Rule>,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    scope: String,
    target_id: i64,
}
fn target(c: &Connection, scope: &str, id: i64) -> ApiResult<Value> {
    match scope {
        "plan" => record(c, "insurance_plans", id),
        "enrollment" => record(c, "enrollments", id),
        _ => Err(bad("Exclusion scope must be plan or enrollment")),
    }
}
fn latest<'a>(events: &'a [Value], scope: &str, id: i64) -> Option<&'a Value> {
    events
        .iter()
        .filter(|e| e["scope"] == scope && e["target_id"] == id)
        .max_by_key(|e| e["revision"].as_i64().unwrap_or(0))
}
fn code(s: &str) -> ApiResult<String> {
    let s = s.trim().to_ascii_uppercase();
    if s.is_empty()
        || s.len() > 24
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err(bad(
            "Procedure codes require 1–24 ASCII letters, numbers, dots or hyphens",
        ));
    }
    Ok(s)
}
fn day(s: &str) -> ApiResult<NaiveDate> {
    let d = date(&json!({"date":s}), "date")?;
    if d.to_string() != s {
        return Err(bad("Use canonical YYYY-MM-DD dates"));
    }
    Ok(d)
}
fn rank(m: &Matcher) -> i64 {
    match m {
        Matcher::All => 0,
        Matcher::Range { .. } => 1,
        Matcher::Codes { .. } => 2,
    }
}
fn matches(m: &Matcher, s: &str) -> bool {
    match m {
        Matcher::All => true,
        Matcher::Codes { codes } => codes.iter().any(|c| c == s),
        Matcher::Range { from, to } => s >= from.as_str() && s <= to.as_str(),
    }
}
fn overlaps(a: &Matcher, b: &Matcher) -> bool {
    match (a, b) {
        (Matcher::All, _) | (_, Matcher::All) => true,
        (Matcher::Codes { codes }, m) | (m, Matcher::Codes { codes }) => {
            codes.iter().any(|c| matches(m, c))
        }
        (Matcher::Range { from: a, to: b }, Matcher::Range { from: c, to: d }) => a <= d && c <= b,
    }
}
fn normalize_rules(rules: &mut [Rule]) -> ApiResult<()> {
    if rules.len() > 200 {
        return Err(bad("An exclusion revision supports up to 200 rules"));
    }
    for rule in rules.iter_mut() {
        rule.label = rule.label.trim().to_owned();
        if rule.label.is_empty() || rule.label.len() > 200 || rule.priority < 1 {
            return Err(bad("Rules need a label up to 200 bytes, positive priority"));
        }
        let mut seen_teeth = HashSet::new();
        for tooth in &rule.teeth {
            if !teeth::universal(tooth) || !seen_teeth.insert(tooth.clone()) {
                return Err(bad(
                    "Teeth must be distinct canonical Universal identifiers",
                ));
            }
        }
        rule.teeth.sort();
        let from = day(&rule.effective_from)?;
        if !rule.effective_through.is_empty() && day(&rule.effective_through)? < from {
            return Err(bad("Benefit dates must be ordered"));
        }
        match &mut rule.matcher {
            Matcher::All => (),
            Matcher::Codes { codes } => {
                if codes.is_empty() || codes.len() > 100 {
                    return Err(bad("Select 1–100 procedure codes for a code group"));
                }
                let mut seen = HashSet::new();
                for s in codes {
                    *s = code(s)?;
                    if !seen.insert(s.clone()) {
                        return Err(bad("Duplicate procedure code in rule"));
                    }
                }
            }
            Matcher::Range { from, to } => {
                *from = code(from)?;
                *to = code(to)?;
                if from > to {
                    return Err(bad("Code ranges use ascending alphabetical order"));
                }
            }
        }
    }
    for (i, a) in rules.iter().enumerate() {
        for b in &rules[i + 1..] {
            let dates = (a.effective_through.is_empty() || b.effective_from <= a.effective_through)
                && (b.effective_through.is_empty() || a.effective_from <= b.effective_through);
            if dates
                && rank(&a.matcher) == rank(&b.matcher)
                && a.priority == b.priority
                && overlaps(&a.matcher, &b.matcher)
                && (a.teeth.is_empty()
                    || b.teeth.is_empty()
                    || a.teeth.iter().any(|t| b.teeth.contains(t)))
            {
                return Err(conflict(
                    "Overlapping rules at the same specificity need different priorities",
                ));
            }
        }
    }
    Ok(())
}
pub(super) async fn save_rules(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut q): Json<SaveRules>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    if q.reason.trim().is_empty() || q.reason.len() > 2000 || q.revision < 0 {
        return Err(bad(
            "Reason required (up to 2000 bytes) and revision must be nonnegative",
        ));
    }
    normalize_rules(&mut q.rules)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let current = target(&tx, &q.scope, q.target_id)?;
    let events = list(&tx, "insurance_exclusion_versions")?;
    let prior = latest(&events, &q.scope, q.target_id);
    if current != q.expected
        || prior.and_then(|e| e["revision"].as_i64()).unwrap_or(0) != q.revision
    {
        return Err(conflict(
            "Coverage or exclusion rules changed; reopen the editor",
        ));
    }
    let rules = serde_json::to_value(&q.rules).map_err(|_| bad("Invalid exclusion rules"))?;
    if prior.is_some_and(|p| p["rules"] == rules) {
        return Err(bad("Change at least one exclusion rule"));
    }
    let revision = q
        .revision
        .checked_add(1)
        .ok_or_else(|| bad("Revision limit"))?;
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let event = insert(
        &tx,
        "insurance_exclusion_versions",
        json!({"scope":q.scope,"target_id":q.target_id,"revision":revision,"target_snapshot":current,"rules":rules,"reason":q.reason.trim(),"actor":actor,"previous_id":prior.map(|e|e["id"].clone()),"source":"staff_entered_unverified"}),
    )?;
    audit(
        &tx,
        "exclusion_rules_saved",
        "insurance_exclusion_versions",
        integer(&event, "id")?,
    )?;
    tx.commit()?;
    Ok(Json(event))
}
pub(super) async fn detail(
    State(db): State<Db>,
    Query(q): Query<Target>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let expected = target(&c, &q.scope, q.target_id)?;
    let mut versions: Vec<_> = list(&c, "insurance_exclusion_versions")?
        .into_iter()
        .filter(|e| e["scope"] == q.scope && e["target_id"] == q.target_id)
        .collect();
    versions.sort_by_key(|e| std::cmp::Reverse(e["revision"].as_i64().unwrap_or(0)));
    Ok(Json(
        json!({"scope":q.scope,"target_id":q.target_id,"expected":expected,"revision":versions.first().and_then(|e|e["revision"].as_i64()).unwrap_or(0),"rules":versions.first().map(|e|e["rules"].clone()).unwrap_or(json!([])),"versions":versions}),
    ))
}
pub(super) fn validate(v: &Value) -> ApiResult<()> {
    choice(v, "scope", &["plan", "enrollment"])?;
    if integer(v, "target_id")? < 1 || integer(v, "revision")? < 1 {
        return Err(bad("Invalid exclusion target or revision"));
    }
    Ok(())
}
pub(super) fn select(
    events: &[Value],
    enrollment: &Value,
    plan: &Value,
    procedure: &Value,
    service: NaiveDate,
) -> ApiResult<Value> {
    let code = text(procedure, "code")?.trim().to_ascii_uppercase();
    let date = service.to_string();
    for (scope, id) in [
        ("enrollment", integer(enrollment, "id")?),
        ("plan", integer(plan, "id")?),
    ] {
        let Some(version) = latest(events, scope, id) else {
            continue;
        };
        let rules: Vec<Rule> = serde_json::from_value(version["rules"].clone())
            .map_err(|_| bad("Stored exclusion rules invalid"))?;
        let selected = rules
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.effective_from <= date
                    && (r.effective_through.is_empty() || date <= r.effective_through)
                    && matches(&r.matcher, &code)
                    && (r.teeth.is_empty()
                        || procedure["tooth"]
                            .as_str()
                            .is_some_and(|t| r.teeth.iter().any(|x| x == t)))
            })
            .max_by_key(|(_, r)| (rank(&r.matcher), std::cmp::Reverse(r.priority)));
        if let Some((index, rule)) = selected {
            return Ok(
                json!({"excluded":rule.excluded,"source":"exclusion_rule","scope":scope,"target_id":id,"version_id":version["id"],"revision":version["revision"],"rule_index":index,"rule":rule}),
            );
        }
    }
    Ok(json!({"excluded":false,"source":"no_matching_exclusion"}))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn rule(excluded: bool, teeth: Value) -> Value {
        json!({"label":"Fixture exclusion","matcher":{"kind":"codes","codes":["FIX"]},"excluded":excluded,"teeth":teeth,"priority":1,"effective_from":"2026-01-01","effective_through":"2026-12-31"})
    }
    #[test]
    fn member_override_dates_and_teeth_preserve_explicit_decisions() {
        let plan = json!({"id":1});
        let member = json!({"id":2});
        let mut procedure = json!({"code":"FIX","tooth":"4"});
        let day = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut events = vec![
            json!({"id":3,"scope":"plan","target_id":1,"revision":1,"rules":[rule(true,json!(["4"]))]}),
        ];
        assert_eq!(
            ok(select(&events, &member, &plan, &procedure, day))["excluded"],
            true
        );
        procedure["tooth"] = json!("5");
        assert_eq!(
            ok(select(&events, &member, &plan, &procedure, day))["excluded"],
            false
        );
        procedure["tooth"] = json!("4");
        events.push(json!({"id":4,"scope":"enrollment","target_id":2,"revision":1,"rules":[rule(false,json!([]))]}));
        let selected = ok(select(&events, &member, &plan, &procedure, day));
        assert_eq!(selected["excluded"], false);
        assert_eq!(selected["scope"], "enrollment");
        assert_eq!(
            ok(select(
                &events,
                &member,
                &plan,
                &procedure,
                NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
            ))["source"],
            "no_matching_exclusion"
        );
    }
    #[test]
    fn ambiguous_rules_and_invalid_teeth_are_rejected() {
        let mut rules: Vec<Rule> =
            serde_json::from_value(json!([rule(true, json!(["4"])), rule(false, json!(["4"]))]))
                .unwrap();
        assert!(normalize_rules(&mut rules).is_err());
        rules[1].teeth = vec!["5".into()];
        ok(normalize_rules(&mut rules));
        rules[1].teeth = vec!["04".into()];
        assert!(normalize_rules(&mut rules).is_err());
    }
    #[tokio::test]
    async fn exclusion_estimate_uses_no_deductible_and_publication_is_atomic() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Exclusion fixture"})));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Fixture","plan_name":"Fixture","coverage_percent":80,"deductible_cents":5000,"annual_max_cents":100000}),
        ));
        let e = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_name":"Fixture","subscriber_id":"EXC","effective_date":"2020-01-01"}),
        ));
        let proc = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":p["id"],"code":"FIX","description":"Fixture","tooth":"4","fee_cents":10000}),
        ));
        let db = Arc::new(Mutex::new(c));
        let request = json!({"scope":"plan","target_id":plan["id"],"expected":plan,"revision":0,"reason":"Fixture","rules":[rule(true,json!(["4"]))]});
        let event = ok(save_rules(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(request.clone()).unwrap()),
        )
        .await)
        .0;
        assert!(
            save_rules(
                State(db.clone()),
                HeaderMap::new(),
                Json(serde_json::from_value(request.clone()).unwrap())
            )
            .await
            .is_err()
        );
        let estimate=ok(insurance::estimate(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":p["id"],"enrollment_id":e["id"],"procedure_ids":[proc["id"]],"service_date":"2026-06-01","annual_used_cents":0,"deductible_met_cents":0}))).await).0;
        assert_eq!(estimate["totals"]["insurance_cents"], 0);
        assert_eq!(estimate["totals"]["deductible_cents"], 0);
        assert_eq!(estimate["lines"][0]["exclusion"]["version_id"], event["id"]);
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_exclusions BEFORE INSERT ON audit WHEN NEW.action='exclusion_rules_saved' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        let mut next = request;
        next["revision"] = json!(1);
        next["rules"] = json!([]);
        assert!(
            save_rules(
                State(db.clone()),
                HeaderMap::new(),
                Json(serde_json::from_value(next).unwrap())
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "insurance_exclusion_versions")).len(), 1);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
}
