//! Versioned, manually entered coinsurance rules. No payer request or posting.
use super::code_rules::{Matcher, latest};
use super::*;
use axum::extract::Query;
use serde::{Deserialize, Serialize};
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    label: String,
    matcher: Matcher,
    percent: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copay_cents: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waive_deductible: Option<bool>,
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
        _ => Err(bad("Benefit scope must be plan or enrollment")),
    }
}
fn normalize_rules(rules: &mut [Rule]) -> ApiResult<()> {
    if rules.len() > 200 {
        return Err(bad("A benefit revision supports up to 200 rules"));
    }
    for rule in rules.iter_mut() {
        rule.label = rule.label.trim().to_owned();
        if rule.label.is_empty()
            || rule.label.len() > 200
            || rule.priority < 1
            || rule.percent.is_some_and(|p| !(0..=100).contains(&p))
        {
            return Err(bad(
                "Rules need a label up to 200 bytes, positive priority and percentage 0–100 or unknown",
            ));
        }
        if rule
            .copay_cents
            .is_some_and(|v| !(0..=100_000_000).contains(&v))
            || rule.copay_cents.is_some() && rule.percent.is_some()
        {
            return Err(bad(
                "Choose a percentage or a fixed patient copayment of 0–100,000,000 cents, never both.",
            ));
        }
        if rule.waive_deductible == Some(false) {
            rule.waive_deductible = None;
        }
        if rule.percent.is_none() && rule.copay_cents.is_none() && rule.waive_deductible.is_some() {
            return Err(bad(
                "Enter a percentage or copayment before waiving the deductible.",
            ));
        }
        let from = canonical_day(&rule.effective_from)?;
        if !rule.effective_through.is_empty() && canonical_day(&rule.effective_through)? < from {
            return Err(bad("Benefit dates must be ordered"));
        }
        rule.matcher.normalize()?;
    }
    for (i, a) in rules.iter().enumerate() {
        for b in &rules[i + 1..] {
            let dates = (a.effective_through.is_empty() || b.effective_from <= a.effective_through)
                && (b.effective_through.is_empty() || a.effective_from <= b.effective_through);
            if dates
                && a.matcher.rank() == b.matcher.rank()
                && a.priority == b.priority
                && a.matcher.overlaps(&b.matcher)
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
    let events = list(&tx, "insurance_benefit_versions")?;
    let prior = latest(&events, &q.scope, q.target_id);
    if current != q.expected
        || prior.and_then(|e| e["revision"].as_i64()).unwrap_or(0) != q.revision
    {
        return Err(conflict(
            "Coverage or benefit rules changed; reopen the editor",
        ));
    }
    let rules = serde_json::to_value(&q.rules).map_err(|_| bad("Invalid benefit rules"))?;
    if prior.is_some_and(|p| p["rules"] == rules) {
        return Err(bad("Change at least one benefit rule"));
    }
    let revision = q
        .revision
        .checked_add(1)
        .ok_or_else(|| bad("Revision limit"))?;
    let actor = auth::actor_snapshot();
    let event = insert(
        &tx,
        "insurance_benefit_versions",
        json!({"scope":q.scope,"target_id":q.target_id,"revision":revision,"target_snapshot":current,"rules":rules,"reason":q.reason.trim(),"actor":actor,"previous_id":prior.map(|e|e["id"].clone()),"source":"staff_entered_unverified"}),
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
    let mut versions: Vec<_> = list(&c, "insurance_benefit_versions")?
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
        return Err(bad("Invalid benefit target or revision"));
    }
    Ok(())
}
pub(super) fn with_revision(mut target: Value, scope: &str, events: &[Value]) -> Value {
    if let Some(v) = target["id"]
        .as_i64()
        .and_then(|id| latest(events, scope, id))
    {
        target["benefit_version_id"] = v["id"].clone();
    }
    target
}
pub(super) fn select(
    events: &[Value],
    enrollment: &Value,
    plan: &Value,
    procedure_code: &str,
    service: NaiveDate,
) -> ApiResult<Value> {
    let code = procedure_code.trim().to_ascii_uppercase();
    let date = service.to_string();
    for (scope, id) in [
        ("enrollment", integer(enrollment, "id")?),
        ("plan", integer(plan, "id")?),
    ] {
        let Some(version) = latest(events, scope, id) else {
            continue;
        };
        let rules: Vec<Rule> = serde_json::from_value(version["rules"].clone())
            .map_err(|_| bad("Stored benefit rules invalid"))?;
        let selected = rules
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.effective_from <= date
                    && (r.effective_through.is_empty() || date <= r.effective_through)
                    && r.matcher.matches(&code)
            })
            .max_by_key(|(_, r)| (r.matcher.rank(), std::cmp::Reverse(r.priority)));
        if let Some((index, rule)) = selected {
            return Ok(
                json!({"percent":rule.percent,"source":"benefit_rule","scope":scope,"target_id":id,"version_id":version["id"],"revision":version["revision"],"rule_index":index,"rule":rule}),
            );
        }
    }
    Ok(
        json!({"percent":plan["coverage_percent"],"source":"plan_default","scope":"plan","target_id":plan["id"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn rule(matcher: Matcher, percent: Option<i64>, priority: i64) -> Rule {
        Rule {
            label: "Fixture rule".into(),
            matcher,
            percent,
            copay_cents: None,
            waive_deductible: None,
            priority,
            effective_from: "2020-01-01".into(),
            effective_through: "".into(),
        }
    }
    #[test]
    fn selection_respects_scope_specificity_priority_dates_and_unknown() {
        let plan = json!({"id":1,"coverage_percent":80});
        let e = json!({"id":2});
        let date = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        let mut rules = vec![
            rule(Matcher::All, Some(70), 1),
            rule(
                Matcher::Range {
                    from: "D0000".into(),
                    to: "D0999".into(),
                },
                Some(90),
                1,
            ),
            rule(
                Matcher::Codes {
                    codes: vec!["D0120".into()],
                },
                Some(100),
                2,
            ),
            rule(
                Matcher::Codes {
                    codes: vec!["D0120".into()],
                },
                Some(0),
                1,
            ),
        ];
        ok(normalize_rules(&mut rules));
        let mut events =
            vec![json!({"id":3,"scope":"plan","target_id":1,"revision":1,"rules":rules})];
        assert_eq!(ok(select(&events, &e, &plan, "d0120", date))["percent"], 0);
        assert_eq!(ok(select(&events, &e, &plan, "D0500", date))["percent"], 90);
        assert_eq!(ok(select(&events, &e, &plan, "OTHER", date))["percent"], 70);
        assert_eq!(
            ok(select(
                &events,
                &e,
                &plan,
                "D0120",
                NaiveDate::from_ymd_opt(2019, 1, 1).unwrap()
            ))["percent"],
            80
        );
        events.push(json!({"id":4,"scope":"enrollment","target_id":2,"revision":1,"rules":[rule(Matcher::All,None,1)]}));
        let unknown = ok(select(&events, &e, &plan, "D0120", date));
        assert!(unknown["percent"].is_null());
        assert_eq!(unknown["scope"], "enrollment");
        events.push(json!({"id":5,"scope":"enrollment","target_id":2,"revision":2,"rules":[]}));
        assert_eq!(ok(select(&events, &e, &plan, "D0120", date))["percent"], 0);
        let mut tied = vec![
            rule(Matcher::All, Some(70), 1),
            rule(Matcher::All, Some(90), 1),
        ];
        assert!(normalize_rules(&mut tied).is_err());
        tied[1].effective_from = "2030-01-01".into();
        tied[0].effective_through = "2029-12-31".into();
        ok(normalize_rules(&mut tied));
        let mut duplicates = vec![rule(
            Matcher::Codes {
                codes: vec!["d0120".into(), "D0120".into()],
            },
            Some(80),
            1,
        )];
        assert!(normalize_rules(&mut duplicates).is_err());
    }
    #[tokio::test]
    async fn rule_versions_preserve_history_reject_stale_and_rollback() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Fixture","plan_name":"Versioned benefits"}),
        ));
        let id = plan["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let request = |revision, percent| SaveRules {
            scope: "plan".into(),
            target_id: id,
            revision,
            expected: plan.clone(),
            rules: vec![rule(Matcher::All, Some(percent), 1)],
            reason: "Fictional payer information".into(),
        };
        let Json(first) =
            ok(save_rules(State(db.clone()), HeaderMap::new(), Json(request(0, 80))).await);
        assert!(
            save_rules(State(db.clone()), HeaderMap::new(), Json(request(0, 90)))
                .await
                .is_err()
        );
        let Json(second) =
            ok(save_rules(State(db.clone()), HeaderMap::new(), Json(request(1, 90))).await);
        assert_eq!(second["previous_id"], first["id"]);
        let Json(history) = ok(detail(
            State(db.clone()),
            Query(Target {
                scope: "plan".into(),
                target_id: id,
            }),
        )
        .await);
        assert_eq!(history["versions"].as_array().unwrap().len(), 2);
        assert_eq!(history["rules"][0]["percent"], 90);
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_benefits BEFORE INSERT ON audit WHEN NEW.entity='insurance_benefit_versions' BEGIN SELECT RAISE(ABORT,'fixture rollback'); END;").unwrap();
        }
        assert!(
            save_rules(State(db.clone()), HeaderMap::new(), Json(request(2, 100)))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "insurance_benefit_versions")).len(), 2);
        assert!(ok(list(&c, "ledger")).is_empty());
        assert_eq!(ok(record(&c, "insurance_plans", id)), plan);
    }
}
