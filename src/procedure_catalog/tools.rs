//! Import and bulk maintenance of practice-owned, versioned descriptions.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const KIND: &str = "procedure_catalog_versions";
const FIELDS: &[&str] = &[
    "code",
    "description",
    "category",
    "medical_code",
    "time_pattern",
    "is_hygiene",
    "active",
    "expected_version_id",
];
struct Plan {
    review: String,
    lines: Vec<Value>,
    changes: usize,
    deactivations: usize,
}
fn value<'a>(line: &'a Value, prior: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    line.get(key).or_else(|| prior.and_then(|old| old.get(key)))
}
fn row(line: &Value, prior: Option<&Value>, code: String, reason: &str) -> ApiResult<Publish> {
    let string = |key: &str| -> ApiResult<String> {
        value(line, prior, key).map_or_else(
            || Ok(String::new()),
            |v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| bad("Use text for catalog fields"))
            },
        )
    };
    let boolean = |key: &str, default: bool| -> ApiResult<bool> {
        value(line, prior, key).map_or_else(
            || Ok(default),
            |v| {
                v.as_bool()
                    .ok_or_else(|| bad("Use true or false for active and hygiene"))
            },
        )
    };
    Ok(Publish {
        code,
        expected_version_id: prior.and_then(|v| v["id"].as_i64()),
        description: string("description")?,
        category: string("category")?,
        medical_code: string("medical_code")?,
        time_pattern: string("time_pattern")?,
        is_hygiene: boolean("is_hygiene", false)?,
        active: boolean("active", true)?,
        reason: reason.to_owned(),
    })
}
fn plan(versions: &[Value], draft: &Value) -> ApiResult<Plan> {
    workflow::object(draft, &["mode", "reason", "rows"])?;
    let reason = text(draft, "reason")?;
    choice(draft, "mode", &["import", "new_only", "selection"])?;
    let mode = text(draft, "mode")?;
    let items = draft["rows"]
        .as_array()
        .filter(|r| !r.is_empty() && r.len() <= 2000)
        .ok_or_else(|| bad("Review 1–2,000 procedure codes per batch"))?;
    let mut latest = BTreeMap::new();
    for v in versions {
        let code = text(v, "code")?;
        let current = latest.entry(code).or_insert(v);
        if current["id"].as_i64() < v["id"].as_i64() {
            *current = v;
        }
    }
    let mut seen = BTreeSet::new();
    let mut changes = 0;
    let mut deactivations = 0;
    let mut lines = Vec::with_capacity(items.len());
    for (i, line) in items.iter().enumerate() {
        workflow::object(line, FIELDS)?;
        let code = canonical(text(line, "code")?, false)?;
        if !seen.insert(code.clone()) {
            return Err(bad(&format!("Duplicate code {code} in row {}", i + 1)));
        }
        let prior = latest.get(code.as_str()).copied();
        if mode == "selection" && prior.is_none() {
            return Err(conflict("A selected code is missing. Reopen the catalog."));
        }
        if (mode == "selection" || line.get("expected_version_id").is_some())
            && (prior.is_none() || prior.is_some_and(|v| v["id"] != line["expected_version_id"]))
        {
            return Err(conflict(&format!(
                "{code} changed. Reload the catalog and review again."
            )));
        }
        let q = row(line, prior, code.clone(), reason)?;
        let proposed =
            candidate(&q, prior).map_err(|e| ApiError(e.0, format!("{code} · {}", e.1)))?;
        let skipped = prior.is_some() && mode == "new_only";
        let disposition = if skipped {
            "skip"
        } else if proposed.is_none() {
            "same"
        } else if let Some(v) = prior {
            if v["active"] == true && !q.active {
                deactivations += 1;
                "deactivate"
            } else if v["active"] == false && q.active {
                "reactivate"
            } else {
                "update"
            }
        } else {
            "add"
        };
        if !skipped && proposed.is_some() {
            changes += 1;
        }
        let before = prior.map(|v| {
            Value::Object(
                FIELDS
                    .iter()
                    .filter_map(|k| v.get(*k).map(|item| ((*k).to_owned(), item.clone())))
                    .collect(),
            )
        });
        lines.push(json!({"code":code,"previous_id":q.expected_version_id,"before":before,"action":disposition,"proposed":proposed}));
    }
    let review = sha256_hex(&json!([draft, lines, auth::actor_snapshot()]).to_string());
    Ok(Plan {
        review,
        lines,
        changes,
        deactivations,
    })
}
pub(crate) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    workflow::object(&v, &["draft"])?;
    let c = lock(&db)?;
    let p = plan(&list(&c, KIND)?, &v["draft"])?;
    Ok(Json(
        json!({"review":p.review,"changes":p.changes,"deactivations":p.deactivations,"lines":p.lines}),
    ))
}
pub(crate) async fn commit(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    workflow::object(
        &v,
        &["draft", "confirm", "deactivate", "review", "request_id"],
    )?;
    let key = text(&v, "request_id")?;
    if v["confirm"] != true || !(16..=128).contains(&key.len()) {
        return Err(bad("Confirm a reviewed batch with a request ID"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let versions = list(&tx, KIND)?;
    let fingerprint = sha256_hex(&json!([v, auth::actor_snapshot()]).to_string());
    let previous = versions
        .iter()
        .filter(|item| item["batch"]["id"] == key)
        .collect::<Vec<_>>();
    if !previous.is_empty() {
        if previous
            .iter()
            .any(|item| item["batch"]["fingerprint"] != fingerprint)
        {
            return Err(conflict("Catalog request was used for a different batch"));
        }
        return Ok(Json(json!({"changes":previous.len(),"request_id":key})));
    }
    let p = plan(&versions, &v["draft"])?;
    if v["review"] != p.review {
        return Err(conflict("Catalog changed. Review the new versions again."));
    }
    if p.changes == 0 {
        return Err(conflict("There are no catalog changes to publish"));
    }
    if p.deactivations > 0 && v["deactivate"] != true {
        return Err(bad("Confirm removal from future code selection"));
    }
    for mut line in p.lines {
        if line["action"] == "same" || line["action"] == "skip" {
            continue;
        }
        let mut item = line["proposed"].take();
        item["batch"] = json!({"id":key,"fingerprint":fingerprint,"mode":v["draft"]["mode"],"action":line["action"]});
        store_entry(&tx, item)?;
    }
    tx.commit()?;
    Ok(Json(json!({"changes":p.changes,"request_id":key})))
}
