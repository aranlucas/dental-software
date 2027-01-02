//! Build a review without reserving IDs or touching records. The same review is
//! recomputed in the committing transaction including the full affected set.
use super::*;

fn status(v: &Value) -> ApiResult<&str> {
    choice(v, "status", &["active", "retired"])?;
    text(v, "status")
}
fn optional_id(v: &Value, key: &str) -> ApiResult<Option<i64>> {
    if v[key].is_null() {
        Ok(None)
    } else {
        Ok(Some(integer(v, key)?))
    }
}
fn prior(o: &Value) -> Value {
    json!({"id":o["id"],"revision":o["revision"],"status":o["status"],"values":o["values"]})
}
fn check(old: Option<&Value>, v: &Value, next: &Value) -> ApiResult<()> {
    if let Some(old) = old {
        check_revision(old, v)?;
        if old["status"] == next["status"] && old["values"] == next["values"] {
            return Err(bad("Change at least one field."));
        }
    } else if v["revision"] != 0 || next["status"] != "active" {
        return Err(conflict("Open a new active entry with revision zero."));
    }
    Ok(())
}
fn mark(r: &mut Value, text: String) {
    let a = r["warnings"].as_array_mut().unwrap();
    if !a.iter().any(|s| s == &text) {
        a.push(json!(text));
    }
}
fn organization(c: &Connection, v: &Value, r: &mut Value) -> ApiResult<Vec<Value>> {
    object(
        v,
        &["operation", "id", "revision", "values", "reason", "status"],
    )?;
    let wanted = org_values(&v["values"])?;
    let old = optional_id(v, "id")?
        .map(|id| record(c, ORG, id))
        .transpose()?;
    let after = json!({"status":status(v)?,"values":wanted});
    check(old.as_ref(), v, &after)?;
    let mut links = vec![];
    let kind = text(&wanted, "kind")?;
    let key = key_for(kind);
    if let Some(saved) = old {
        if saved["values"]["kind"] != kind || saved["status"] == "combined" {
            return Err(conflict(
                "Combined entries are closed and organization types cannot be changed.",
            ));
        }
        links = list(c, GROUP)?
            .into_iter()
            .filter(|g| g["values"][key] == saved["id"])
            .collect();
        if !links.is_empty() && after["status"] == "retired" {
            return Err(conflict(
                "Reassign all linked plans before retiring this organization.",
            ));
        }
        r["before"] = prior(&saved);
    }
    if after["status"] == "active" {
        let target = compact(text(&wanted, "name")?);
        for org in list(c, ORG)?.iter().filter(|o| {
            o["status"] == "active" && o["values"]["kind"] == kind && o["id"] != v["id"]
        }) {
            let entry = &org["values"];
            let named = compact(text(entry, "name")?) == target;
            let shared = kind == "payer"
                && wanted["payer_id"] != ""
                && optional(entry, "payer_id")?
                    .eq_ignore_ascii_case(optional(&wanted, "payer_id")?);
            if named && (kind == "employer" || wanted["payer_id"] == entry["payer_id"] || shared) {
                return Err(conflict(
                    "An organization with this name and ID already exists. Review the original entry.",
                ));
            }
            if named || shared {
                mark(
                    r,
                    format!(
                        "Check possible duplicate #{} · {} before continuing.",
                        org["id"],
                        text(entry, "name")?
                    ),
                );
            }
        }
    }
    r["after"] = after;
    Ok(links)
}
fn combine(c: &Connection, v: &Value, r: &mut Value) -> ApiResult<Vec<Value>> {
    object(
        v,
        &[
            "operation",
            "id",
            "revision",
            "keep_id",
            "keep_revision",
            "reason",
        ],
    )?;
    let id = integer(v, "id")?;
    let to = integer(v, "keep_id")?;
    if id == to {
        return Err(bad("Choose two different organizations."));
    }
    let source = record(c, ORG, id)?;
    check_revision(&source, v)?;
    let kind = text(&source["values"], "kind")?;
    let target = active_org(c, to, kind)?;
    if integer(&target, "revision")? != integer(v, "keep_revision")? || source["status"] != "active"
    {
        return Err(conflict("Review the current entries before combining."));
    }
    let key = key_for(kind);
    let links = list(c, GROUP)?
        .into_iter()
        .filter(|g| g["values"][key] == id)
        .collect::<Vec<_>>();
    if kind == "payer" && source["values"]["payer_id"] != target["values"]["payer_id"] {
        mark(r,"These entries have different electronic IDs. Independently reviewed test file profiles will stay unchanged.".into());
    }
    r["keep"] = prior(&target);
    r["before"] = prior(&source);
    r["after"] = json!({"values":source["values"],"status":"combined","combined_into":to});
    mark(r,"The original entry will close. Only the selected directory links will move. This combination cannot be undone automatically.".into());
    Ok(links)
}
fn group(c: &Connection, v: &Value, r: &mut Value) -> ApiResult<Vec<Value>> {
    object(
        v,
        &[
            "operation",
            "plan_id",
            "definition",
            "revision",
            "values",
            "status",
            "reason",
        ],
    )?;
    let values = group_values(&v["values"])?;
    let id = optional_id(v, "plan_id")?;
    let existing = id.map(|n| latest_group(c, n)).transpose()?.flatten();
    let next = json!({"status":status(v)?,"values":values});
    check(existing.as_ref(), v, &next)?;
    if let Some(old) = existing {
        r["before"] = prior(&old);
        if old["values"]["payer_ref"] != values["payer_ref"]
            || old["values"]["employer_ref"] != values["employer_ref"]
        {
            mark(r,"The directory association changes for all current and prior subscribers of this plan. Saved claim information stays as recorded.".into());
        }
    }
    let p = if let Some(id) = id {
        if !v["definition"].is_null() {
            return Err(bad("Existing plan terms are maintained separately."));
        }
        record(c, "insurance_plans", id)?
    } else {
        let p = plan_values(&v["definition"])?;
        finance::validate(c, "insurance_plans", &p, 0)?;
        if let Some(found) = list(c, "insurance_plans")?.into_iter().find(|old| {
            compact(text(&p, "carrier").unwrap_or(""))
                == compact(old["carrier"].as_str().unwrap_or(""))
                && compact(text(&p, "plan_name").unwrap_or(""))
                    == compact(old["plan_name"].as_str().unwrap_or(""))
        }) {
            mark(
                r,
                format!(
                    "Plan #{} already has this carrier and name. Confirm that a new plan is needed.",
                    found["id"]
                ),
            );
        }
        p
    };
    let payer = active_org(c, integer(&values, "payer_ref")?, "payer")?;
    if compact(text(&p, "carrier")?) != compact(text(&payer["values"], "name")?) {
        mark(r,"The directory name differs from the plan’s carrier label. Existing plan labels will be preserved.".into());
    }
    if let Some(id) = optional_id(&values, "employer_ref")? {
        r["employer"] = prior(&active_org(c, id, "employer")?);
    }
    if next["status"] == "retired" {
        mark(
            r,
            "Existing coverage stays active. New enrollments under this plan will stop.".into(),
        );
    }
    r["payer"] = prior(&payer);
    r["after"] = next;
    r["definition"] = p;
    let mut association = json!({"plan_id":id,"revision":v["revision"],"values":values});
    association["id"] = r["before"]["id"].clone();
    Ok(id.map(|_| association).into_iter().collect())
}
fn impact(c: &Connection, links: Vec<Value>, r: &mut Value) -> ApiResult<()> {
    let plans: BTreeSet<i64> = links
        .iter()
        .map(|g| integer(g, "plan_id"))
        .collect::<ApiResult<_>>()?;
    let mut sizes: BTreeMap<i64, (usize, usize)> = BTreeMap::new();
    let included = |row: &Value| row["plan_id"].as_i64().is_some_and(|n| plans.contains(&n));
    let enrollments: Vec<Value> = list(c, "enrollments")?
        .into_iter()
        .filter(included)
        .collect();
    let claims: Vec<Value> = list(c, "claims")?.into_iter().filter(included).collect();
    let mut roster = BTreeSet::new();
    for e in &enrollments {
        sizes.entry(integer(e, "plan_id")?).or_default().0 += 1;
        roster.insert(integer(e, "patient_id")?);
    }
    for claim in &claims {
        sizes.entry(integer(claim, "plan_id")?).or_default().1 += 1;
    }
    let mut profiles = BTreeMap::new();
    for profile in list(c, exchange::PROFILE)?.into_iter().filter(included) {
        profiles.insert(integer(&profile, "plan_id")?, profile);
    }
    let mut rows = vec![];
    for link in links {
        let id = integer(&link, "plan_id")?;
        let p = record(c, "insurance_plans", id)?;
        let (members, count) = sizes.get(&id).copied().unwrap_or_default();
        let payer = if r["operation"] == "group" {
            &r["payer"]
        } else if r["operation"] == "combine" {
            &r["keep"]
        } else {
            &r["after"]
        };
        let file_id = profiles
            .get(&id)
            .and_then(|x| x["values"]["payer_id"].as_str())
            .unwrap_or("");
        if payer["values"]["kind"] == "payer"
            && !file_id.is_empty()
            && payer["values"]["payer_id"] != ""
            && payer["values"]["payer_id"] != file_id
        {
            mark(
                r,
                format!(
                    "Plan #{id} uses payer ID {file_id} for test files. Review the different directory ID separately."
                ),
            );
        }
        rows.push(json!({"id":id,"name":p["plan_name"],"carrier":p["carrier"],"number":link["values"]["number"],"plan_version":digest(&p),"group_revision":link["revision"],"enrollments":members,"claims":count,"file_id":file_id}));
    }
    r["plans"] = json!(rows);
    r["enrollments"] = json!(enrollments.len());
    r["claims"] = json!(claims.len());
    r["patients"] = json!(roster.len());
    r["impact"] = json!(digest(&json!([enrollments, claims, profiles])));
    Ok(())
}
pub(super) fn prepare(c: &Connection, v: &Value) -> ApiResult<Value> {
    let operation = text(v, "operation")?;
    let reason = required(v, "reason", 500)?;
    let mut r = json!({"operation":operation,"reason":reason,"warnings":[]});
    let links = match operation {
        "organization" => organization(c, v, &mut r)?,
        "group" => group(c, v, &mut r)?,
        "combine" => combine(c, v, &mut r)?,
        _ => return Err(bad("Choose a directory action.")),
    };
    impact(c, links, &mut r)?;
    r["stamp"] = json!(digest(&r));
    Ok(r)
}
