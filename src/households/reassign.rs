//! Reassign selected family members atomically. Payees, signed terms and
//! all money remain on the original records. Each destination is a direct
//! guarantor by the time any member points to it.
use super::*;
pub(crate) const EVENT: &str = "household_moves";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/reassign.js",
            asset("text/javascript", include_str!("../../static/reassign.js")),
        )
        .route("/api/households/move/preview", post(preview_move))
        .route("/api/households/move", post(commit_move))
        .route("/api/households/history", post(history))
}
fn head(p: &Value) -> ApiResult<i64> {
    Ok(p["guarantor_id"].as_i64().unwrap_or(integer(p, "id")?))
}
fn active_head(p: &Value) -> ApiResult<()> {
    if p["status"] != "active" {
        return Err(conflict(
            "Choose an active patient to be the new guarantor.",
        ));
    }
    Ok(())
}
fn select(v: &Value) -> ApiResult<BTreeSet<i64>> {
    let ids = v["member_ids"]
        .as_array()
        .filter(|ids| !ids.is_empty() && ids.len() <= 100)
        .ok_or_else(|| bad("Choose 1–100 members of one household."))?;
    let set = ids
        .iter()
        .filter_map(Value::as_i64)
        .collect::<BTreeSet<_>>();
    if set.len() != ids.len() {
        return Err(bad("Choose each chart just once."));
    }
    Ok(set)
}
fn roster(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, "patients")?
        .into_iter()
        .map(|p| Ok((integer(&p, "id")?, p)))
        .collect()
}
fn changes(c: &Connection, v: &Value) -> ApiResult<BTreeMap<i64, i64>> {
    object(
        v,
        &[
            "source_id",
            "destination_id",
            "member_ids",
            "replacement_id",
        ],
    )?;
    let source = integer(v, "source_id")?;
    let target = integer(v, "destination_id")?;
    if source == target {
        return Err(bad("Choose a different guarantor."));
    }
    let selected = select(v)?;
    let roster = roster(c)?;
    let patient = |id: i64| {
        roster
            .get(&id)
            .ok_or_else(|| bad("Choose an existing patient."))
    };
    if head(patient(source)?)? != source {
        return Err(conflict("Source family changed. Reload the household."));
    }
    let payer = patient(target)?;
    active_head(payer)?;
    duplicates::consolidation::working(c, target)?;
    if head(payer)? != target && !selected.contains(&target) {
        return Err(conflict(
            "Choose a selected member or the current head of another family.",
        ));
    }
    let mut changed = BTreeMap::new();
    for &id in &selected {
        if head(patient(id)?)? != source {
            return Err(conflict(
                "A selected member has moved to another household.",
            ));
        }
        duplicates::consolidation::working(c, id)?;
        changed.insert(id, target);
    }
    let remaining = roster
        .iter()
        .filter(|(id, p)| p["guarantor_id"] == source && !selected.contains(*id))
        .map(|(&id, _)| id)
        .collect::<BTreeSet<_>>();
    if selected.contains(&source) && !remaining.is_empty() {
        let replacement = integer(v, "replacement_id")?;
        if !remaining.contains(&replacement) {
            return Err(bad(
                "Choose a remaining member to take over the original family.",
            ));
        }
        active_head(patient(replacement)?)?;
        for id in remaining {
            duplicates::consolidation::working(c, id)?;
            changed.insert(id, replacement);
        }
    } else if !v["replacement_id"].is_null() {
        return Err(bad("No replacement guarantor is required."));
    }
    Ok(changed)
}
type Changes = BTreeMap<i64, i64>;
fn plan(c: &Connection, v: &Value) -> ApiResult<(Changes, Value)> {
    let changes = changes(c, v)?;
    let source = integer(v, "source_id")?;
    let target = integer(v, "destination_id")?;
    let mut members = BTreeMap::new();
    let mut stamps = vec![];
    let mut heads = BTreeSet::from([source, target]);
    for (&id, p) in &roster(c)? {
        let old = head(p)?;
        if old == source || old == target {
            let next = changes.get(&id).copied().unwrap_or(old);
            heads.insert(next);
            stamps.push(sha256_hex(
                &json!([
                    p["phone"],
                    p["email"],
                    p["address"],
                    p["address2"],
                    p["city"],
                    p["region"],
                    p["postal_code"]
                ])
                .to_string(),
            ));
            members.insert(id, (summary(p), old, next));
        }
    }
    let mut cents = BTreeMap::<i64, i64>::new();
    let mut concerns = BTreeMap::<i64, BTreeSet<&str>>::new();
    let mut holds = BTreeMap::new();
    let mut mandates = BTreeMap::new();
    for kind in [
        "ledger",
        "payment_plans",
        "claims",
        "collection_events",
        cycles::PREF,
        cycles::COPY,
        installments::ENROLL,
        memberships::TERM,
        memberships::OFFER,
        financing::OFFER,
    ] {
        for row in list(c, kind)? {
            let Some(id) = row["patient_id"]
                .as_i64()
                .filter(|id| members.contains_key(id))
            else {
                continue;
            };
            stamps.push(sha256_hex(&row.to_string()));
            if kind == "ledger" {
                let amount = cents.entry(id).or_default();
                *amount = amount
                    .checked_add(integer(&row, "amount_cents")?)
                    .ok_or_else(|| bad("Invalid account total."))?;
                continue;
            }
            let status = row["status"].as_str().unwrap_or_default();
            let label = match kind {
                "claims" if !matches!(status, "void" | "received") => "Pending claim",
                "payment_plans" if status == "active" => "Active payment plan",
                "collection_events" => {
                    holds.insert(id, row["hold"] == true);
                    continue;
                }
                installments::ENROLL => {
                    mandates.insert(integer(&row, "plan_id")?, (id, status != "revoked"));
                    continue;
                }
                memberships::OFFER if matches!(status, "signed" | "offered") => {
                    "Review membership offer"
                }
                memberships::TERM if status == "enrolled" => "Review membership",
                cycles::PREF | cycles::COPY => "Review billing cycle and statement history",
                financing::OFFER if matches!(status, "signed" | "offered") => {
                    "Review financing offer"
                }
                _ => continue,
            };
            concerns.entry(id).or_default().insert(label);
        }
    }
    for (id, hold) in holds {
        if hold {
            concerns.entry(id).or_default().insert("Billing hold");
        }
    }
    for (id, enabled) in mandates.into_values() {
        if enabled {
            concerns
                .entry(id)
                .or_default()
                .insert("Review payment authorizations");
        }
    }
    let financial =
        auth::current_actor().is_some_and(|a| matches!(a.role.as_str(), "admin" | "billing"));
    let rows=members.iter().map(|(&id,(person,from,to))|{
    let amount=cents.get(&id).copied().unwrap_or_default();
    json!({"person":person,"from":from,"to":to,"amount_cents":financial.then_some(amount),"attention":financial.then(||concerns.get(&id))})
 }).collect::<Vec<_>>();
    let mut accounts = vec![];
    for h in heads {
        let total = |after: bool| {
            members
                .iter()
                .filter(|(_, (_, a, b))| *(if after { b } else { a }) == h)
                .try_fold(0i64, |sum, (id, _)| {
                    sum.checked_add(cents.get(id).copied().unwrap_or_default())
                        .ok_or_else(|| bad("Household balance is out of range."))
                })
        };
        let current = total(false)?;
        let after = total(true)?;
        accounts.push(json!({"id":h,"before":financial.then_some(current),"after":financial.then_some(after)}));
    }
    let mut report =
        json!({"members":rows,"accounts":accounts,"financial":financial,"affected":changes.len()});
    report["digest"] = json!(sha256_hex(&json!([v, report, stamps]).to_string()));
    Ok((changes, report))
}
async fn preview_move(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let (_, report) = plan(&c, &v)?;
    for key in ["source_id", "destination_id"] {
        audit(&c, "preview_household_move", "patients", integer(&v, key)?)?;
    }
    Ok(Json(report))
}
async fn commit_move(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(&v, &["form", "reason", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fingerprint, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok((StatusCode::OK, Json(r)));
    }
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Use up to 500 characters for the reason."));
    }
    let data = &v["form"];
    let (out, view) = plan(&tx, data)?;
    if v["digest"] != view["digest"] {
        return Err(conflict(
            "The roster or account changed. Review the affected households again.",
        ));
    }
    let src = integer(data, "source_id")?;
    // Promote remaining and new heads, then move dependents, then the prior
    // head. This order keeps the direct-guarantor invariant at every step.
    let mut moves = out.into_iter().collect::<Vec<_>>();
    moves.sort_by_key(|&(id, to)| {
        if id == to {
            0
        } else if id == src {
            2
        } else {
            1
        }
    });
    let mut changes = Vec::new();
    for (id, to) in moves {
        let mut p = record(&tx, "patients", id)?;
        let from = head(&p)?;
        if from == to {
            continue;
        }
        p["guarantor_id"] = if id == to { Value::Null } else { json!(to) };
        defaults("patients", &mut p);
        validate(&tx, "patients", &p, id)?;
        save(&tx, "patients", id, &p)?;
        portal::expire_patient(&tx, id)?;
        changes.push(json!({"patient_id":id,"from":from,"to":to,"name":p["name"]}));
    }
    if changes.is_empty() {
        return Err(bad("Select a different guarantor."));
    }
    let ids = view["members"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| r["person"]["id"].clone())
        .collect::<Vec<_>>();
    for id in ids.iter().filter_map(Value::as_i64) {
        audit(&tx, "change_household", "patients", id)?;
    }
    let event = workflow::create(
        &tx,
        EVENT,
        json!({"source_id":src,"destination_id":data["destination_id"],"changes":changes,"affected":ids,
   "reason":reason,"digest":v["digest"],"fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(event)))
}
async fn history(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id"])?;
    let id = integer(&v, "patient_id")?;
    let c = lock(&db)?;
    record(&c, "patients", id)?;
    let rows=list(&c,EVENT)?.into_iter().rev().filter(|r|r["affected"].as_array().is_some_and(|ids|ids.contains(&v["patient_id"]))).map(|r|json!({"id":r["id"],"at":r["created_at"],"author":r["recorded_by"]["name"],"reason":r["reason"],"changes":r["changes"]})).collect::<Vec<_>>();
    audit(&c, "household_history", "patients", id)?;
    Ok(Json(json!({"moves":rows})))
}
