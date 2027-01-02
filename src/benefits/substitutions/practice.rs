//! Shared alternate benefits are opt-in. Each plan keeps the last edition
//! that actually changed its terms, including an explicit removal.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn includes(x: &Value, id: &Value) -> bool {
    x.as_array().is_some_and(|ids| ids.contains(id))
}
pub(crate) fn change<'a>(versions: &'a [Value], plan: &Value) -> Option<&'a Value> {
    versions
        .iter()
        .rev()
        .find(|v| v["scope"] == "practice" && includes(&v["affected"], &plan["id"]))
}
pub(crate) fn active<'a>(versions: &'a [Value], plan: &Value) -> Option<&'a Value> {
    change(versions, plan)
        .filter(|v| plan["is_medical"] != true && includes(&v["plan_ids"], &plan["id"]))
}
fn selection(ids: &Value) -> ApiResult<BTreeSet<i64>> {
    let selected = ids
        .as_array()
        .filter(|v| v.len() <= 500)
        .ok_or_else(|| bad("Select up to 500 dental plans."))?;
    let mut set = BTreeSet::new();
    for id in selected {
        let key = id
            .as_i64()
            .filter(|x| *x > 0)
            .ok_or_else(|| bad("Choose a dental plan."))?;
        if !set.insert(key) {
            return Err(bad("Select each plan once."));
        }
    }
    Ok(set)
}
pub(super) fn review(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["scope", "previous_id", "plan_ids", "rules"])?;
    let versions = list(c, VERSION)?;
    let previous = versions.iter().rfind(|x| x["scope"] == "practice");
    if previous.map(|p| &p["id"]).unwrap_or(&Value::Null) != &v["previous_id"] {
        return Err(conflict(
            "The practice list changed. Reopen the shared substitutions.",
        ));
    }
    let selected = selection(&v["plan_ids"])?;
    let prior = if let Some(prev) = previous {
        selection(&prev["plan_ids"])?
    } else {
        BTreeSet::new()
    };
    let rules = json!(parse(&v["rules"])?);
    if rules == json!([]) && !selected.is_empty() {
        return Err(bad("Remove all plans before retiring the shared rules."));
    }
    let edited = previous.map_or(rules != json!([]), |prev| prev["rules"] != rules);
    let plans = list(c, "insurance_plans")?
        .into_iter()
        .map(|p| Ok((integer(&p, "id")?, p)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let mut impact = Vec::new();
    let mut affected = Vec::new();
    let mut gap_cache = BTreeMap::new();
    for id in prior.union(&selected) {
        let p = plans
            .get(id)
            .ok_or_else(|| bad("Choose plans from the current directory."))?;
        let include = selected.contains(id);
        if include && p["is_medical"] == true {
            return Err(bad("Choose only dental plans for shared substitutions."));
        }
        let status = match (include, prior.contains(id), edited) {
            (false, _, _) => "remove",
            (true, false, _) => "add",
            (true, true, true) => "revise",
            _ => "unchanged",
        };
        if status != "unchanged" {
            affected.push(*id);
        }
        let fees = p["fee_schedule_version_id"].as_i64();
        let mut row = json!({"id":id,"carrier":p["carrier"],"name":p["plan_name"],"status":status,
            "schedule_version_id":fees,"local_id":latest(&versions,p).map(|x|&x["id"])});
        if include {
            let gap = match gap_cache.entry(fees) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(gaps(c, fees, &rules)?)
                }
                std::collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
            };
            row["gap_count"] = json!(gap.len());
            row["first_gap"] = json!(gap.first());
        }
        impact.push(row);
    }
    let mut report = json!({"scope":"practice","previous_id":v["previous_id"],"plan_ids":selected,"affected":affected,"impact":impact,
    "changed":edited||selected!=prior,"rules":rules});
    report["digest"] = json!(sha256_hex(&json!([&report, v]).to_string()));
    Ok(report)
}
