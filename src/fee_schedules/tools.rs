//! Prepare imported and copied fees in the same transaction as a normal publication.
//! The review describes dated prices only. Assignments always need a separate choice.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    name: String,
    purpose: String,
    is_global: bool,
    expected_version_id: Option<i64>,
    policy: String,
    source: Source,
    adjustment: Adjustment,
    reason: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Source {
    Import {
        rows: Vec<Fee>,
    },
    Version {
        version_id: i64,
        // Empty dates retain the entire timeline. Otherwise project active
        // entries on one service day into a new price period.
        as_of: String,
        effective_from: String,
        effective_through: String,
        #[serde(default)]
        defaults_only: bool,
        #[serde(default)]
        codes: Vec<String>,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Adjustment {
    basis_points: i64,
    cents: i64,
    round_to: i64,
    change_zero: bool,
}

impl Adjustment {
    fn validate(&self) -> ApiResult<()> {
        if !(-10_000..=100_000).contains(&self.basis_points)
            || !(-100_000_000..=100_000_000).contains(&self.cents)
            || (self.cents != 0 && self.basis_points != 0)
            || ![1, 5, 10, 25, 50, 100, 500, 1000].contains(&self.round_to)
        {
            return Err(bad(
                "Use either a percent from −100 to 1,000 or a whole-cent change and a supported rounding increment",
            ));
        }
        Ok(())
    }
    fn change(&self, f: &mut Fee) -> ApiResult<()> {
        if f.cents == 0 && !self.change_zero {
            return Ok(());
        }
        // Inputs are bounded. Round once, half up, at the requested increment.
        let amount = f.cents * (10_000 + self.basis_points) + self.cents * 10_000;
        let unit = 10_000 * self.round_to;
        if amount < 0 {
            return Err(bad(&format!("The change would make {} negative", f.code)));
        }
        f.cents = ((amount + unit / 2) / unit) * self.round_to;
        Ok(())
    }
}
fn fees(version: &Value) -> ApiResult<Vec<Fee>> {
    serde_json::from_value(version["fees"].clone())
        .map_err(|_| bad("Could not read the source fees"))
}
fn selected(c: &Connection, source: Source) -> ApiResult<(Vec<Fee>, Value)> {
    match source {
        Source::Import { rows } => Ok((rows, json!({"kind":"import"}))),
        Source::Version {
            version_id,
            as_of,
            effective_from,
            effective_through,
            defaults_only,
            codes,
        } => {
            let v = record(c, "fee_schedule_versions", version_id)?;
            let mut items = fees(&v)?;
            if defaults_only {
                items.retain(|f| f.provider_id.is_none() && f.clinic_id.is_none());
            }
            if !as_of.is_empty() {
                canonical_day(&as_of)?;
                canonical_day(&effective_from)?;
                items.retain(|f| {
                    f.effective_from <= as_of
                        && (f.effective_through.is_empty() || f.effective_through >= as_of)
                });
                for f in &mut items {
                    f.effective_from.clone_from(&effective_from);
                    f.effective_through.clone_from(&effective_through);
                }
            } else if !effective_from.is_empty() || !effective_through.is_empty() {
                return Err(bad("Choose a source date for a new price period"));
            }
            if !codes.is_empty() {
                if codes.len() > 2000 {
                    return Err(bad("Select up to 2,000 codes"));
                }
                let filter = codes
                    .iter()
                    .map(|s| s.trim().to_ascii_uppercase())
                    .collect::<std::collections::BTreeSet<_>>();
                items.retain(|f| filter.contains(&f.code));
                let found = items
                    .iter()
                    .map(|f| &f.code)
                    .collect::<std::collections::BTreeSet<_>>();
                if found.len() != filter.len() {
                    return Err(bad(
                        "At least one selected code has no matching source price",
                    ));
                }
            }
            Ok((
                items,
                json!({"kind":"version","version_id":version_id,"as_of":as_of,"effective_from":effective_from,"effective_through":effective_through,"defaults_only":defaults_only,"codes":codes}),
            ))
        }
    }
}
fn overlaps(a: &Fee, b: &Fee) -> bool {
    a.code == b.code
        && a.provider_id == b.provider_id
        && a.clinic_id == b.clinic_id
        && (a.effective_through.is_empty() || b.effective_from <= a.effective_through)
        && (b.effective_through.is_empty() || a.effective_from <= b.effective_through)
}
/// Prices are inclusive through the end day. Subtract only the intersecting
/// part of a matching code/provider/clinic, preserving both outside tails.
fn combine(
    mut existing: Vec<Fee>,
    incoming: Vec<Fee>,
    policy: &str,
) -> ApiResult<(Vec<Fee>, Vec<Fee>)> {
    if policy == "replace" {
        return Ok((incoming, vec![]));
    }
    if !["merge", "skip"].contains(&policy) {
        return Err(bad("Choose merge, skip or replace"));
    }
    let mut skipped = vec![];
    let mut additions = Vec::with_capacity(incoming.len());
    for item in incoming {
        if policy == "skip" && existing.iter().any(|old| overlaps(old, &item)) {
            skipped.push(item);
            continue;
        }
        let mut pending = vec![];
        let mut exact = false;
        existing.retain(|old| {
            if old.code == item.code
                && old.provider_id == item.provider_id
                && old.clinic_id == item.clinic_id
                && old.cents == item.cents
                && old.effective_from <= item.effective_from
                && (old.effective_through.is_empty()
                    || (!item.effective_through.is_empty()
                        && old.effective_through >= item.effective_through))
            {
                exact = true;
                return true;
            }
            if !overlaps(old, &item) {
                return true;
            }
            pending.push(old.clone());
            false
        });
        if exact {
            continue;
        }
        for mut old in pending {
            if old.effective_from < item.effective_from {
                let end = canonical_day(&item.effective_from)?
                    .pred_opt()
                    .ok_or_else(|| bad("No preceding day"))?;
                existing.push(Fee {
                    effective_through: end.to_string(),
                    ..old.clone()
                });
            }
            if !item.effective_through.is_empty()
                && (old.effective_through.is_empty()
                    || old.effective_through > item.effective_through)
            {
                let start = canonical_day(&item.effective_through)?
                    .succ_opt()
                    .ok_or_else(|| bad("No following day"))?;
                old.effective_from = start.to_string();
                existing.push(old);
            }
        }
        additions.push(item);
    }
    existing.extend(additions);
    Ok((existing, skipped))
}

struct Review {
    schedule: SaveSchedule,
    info: Value,
    skipped: Vec<Fee>,
    digest: String,
}

fn prepare(tx: &Connection, input: &Value) -> ApiResult<Review> {
    let d: Draft = serde_json::from_value(input.clone())
        .map_err(|_| bad("Check source, dates, scope and whole-cent price fields"))?;
    let target = d
        .expected_version_id
        .map(|id| record(tx, "fee_schedule_versions", id))
        .transpose()?;
    let existing = target.as_ref().map(fees).transpose()?.unwrap_or_default();
    let (items, source) = selected(tx, d.source)?;
    let mut schedule = SaveSchedule {
        name: d.name,
        purpose: d.purpose,
        is_global: d.is_global,
        reason: d.reason,
        expected_version_id: d.expected_version_id,
        schedule_id: target.as_ref().and_then(|v| v["schedule_id"].as_i64()),
        fees: items,
    };
    // Reject duplicate or invalid input even when the operation would skip it.
    validate_rows(&mut schedule)?;
    d.adjustment.validate()?;
    for f in &mut schedule.fees {
        d.adjustment.change(f)?;
    }
    let count = schedule.fees.len();
    validate_rows(&mut schedule)?;
    let (result, skipped) = combine(existing, schedule.fees, &d.policy)?;
    schedule.fees = result;
    validate_rows(&mut schedule)?;
    let digest =
        sha256_hex(&json!([input, schedule.fees, skipped, auth::actor_snapshot()]).to_string());
    let info = json!({"source":source,"adjustment":d.adjustment,"policy":d.policy,"rows":count,"skipped":skipped.len(),"review":digest});
    Ok(Review {
        schedule,
        info,
        skipped,
        digest,
    })
}

pub(crate) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(input): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    workflow::object(&input, &["draft"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let Review {
        schedule,
        info,
        skipped,
        digest,
    } = prepare(&tx, &input["draft"])?;
    let v = publish(&tx, schedule, Some(info))?;
    tx.rollback()?;
    Ok(Json(
        json!({"review":digest,"name":v["name"],"revision":v["revision"],"fees":v["fees"],"details":v["bulk"],"skipped":skipped}),
    ))
}

pub(crate) async fn commit(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(input): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    workflow::object(
        &input,
        &[
            "draft",
            "review",
            "confirm",
            "request_id",
            "confirm_replace",
        ],
    )?;
    let key = text(&input, "request_id")?;
    if !(16..=128).contains(&key.len()) || input["confirm"] != true {
        return Err(bad("Review and confirm the publication first"));
    }
    if input["draft"]["policy"] == "replace"
        && !input["draft"]["expected_version_id"].is_null()
        && input["confirm_replace"] != true
    {
        return Err(bad(
            "Confirm that omitted prices will be removed from the new revision",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let fingerprint = sha256_hex(&json!([input, auth::actor_snapshot()]).to_string());
    if let Some(v) = list(&tx, "fee_schedule_versions")?
        .into_iter()
        .find(|v| v["bulk"]["request_id"] == key)
    {
        if v["bulk"]["fingerprint"] == fingerprint {
            return Ok(Json(v));
        }
        return Err(conflict(
            "Fee request already used. Review the new changes.",
        ));
    }
    let Review {
        schedule,
        mut info,
        digest,
        ..
    } = prepare(&tx, &input["draft"])?;
    if input["review"] != digest {
        return Err(conflict(
            "Prices changed. Review the proposed version again.",
        ));
    }
    info["request_id"] = json!(key);
    info["fingerprint"] = json!(fingerprint);
    let v = publish(&tx, schedule, Some(info))?;
    tx.commit()?;
    Ok(Json(v))
}
