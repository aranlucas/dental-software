//! Attach, replace or end coverage for selected people on one policy. Preview
//! runs the same corrections and new enrollments as save, then rolls back.
use super::*;
use crate::benefits::balance::coverage_key;
pub(super) const RUN: &str = "subscriber_enrollments";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/subscribers.js",
            asset(
                "text/javascript",
                include_str!("../../static/subscribers.js"),
            ),
        )
        .route("/api/payers/subscribers/preview", post(preview))
        .route("/api/payers/subscribers/save", post(commit))
}

fn chart(c: &Connection, pid: i64, adding: bool) -> ApiResult<Value> {
    let mut p = record(c, "patients", pid)?;
    defaults("patients", &mut p);
    duplicates::consolidation::working(c, pid)?;
    if adding && p["status"] != "active" {
        return Err(conflict("Select active charts when adding coverage."));
    }
    Ok(
        json!({"id":pid,"name":p["name"],"dob":p["dob"],"status":p["status"],"household":p["guarantor_id"].as_i64().unwrap_or(pid)}),
    )
}
fn desired(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "plan_id")?;
    let plan = record(c, "insurance_plans", id)?;
    available(c, id)?;
    let start = canonical_day(text(v, "effective_date")?)?;
    let end = optional(v, "end_date")?;
    if !end.is_empty() && canonical_day(end)? < start {
        return Err(bad("Coverage cannot end before it starts."));
    }
    let sub = &v["subscriber"];
    let (name, number, existing) = if sub.get("enrollment_id").is_some() {
        object(sub, &["enrollment_id"])?;
        let e = record(c, "enrollments", integer(sub, "enrollment_id")?)?;
        if e["plan_id"] != id || !finance::coverage_contains(&e, start)? {
            return Err(conflict(
                "Choose a subscriber on this plan with coverage at the start date.",
            ));
        }
        if !e["end_date"].as_str().unwrap_or("").is_empty()
            && (end.is_empty() || canonical_day(end)? > date(&e, "end_date")?)
        {
            return Err(bad(
                "Check the dependent dates against the subscriber’s coverage period.",
            ));
        }
        let holder = chart(c, integer(&e, "patient_id")?, true)?;
        (
            required(&e, "subscriber_name", 500)?,
            required(&e, "subscriber_id", 500)?,
            json!({"enrollment":e,"holder":holder}),
        )
    } else {
        object(sub, &["subscriber_name", "subscriber_id"])?;
        (
            required(sub, "subscriber_name", 500)?,
            required(sub, "subscriber_id", 500)?,
            Value::Null,
        )
    };
    if name.len() > 500 || number.len() > 500 {
        return Err(bad("Use a subscriber name and ID of 500 bytes or fewer."));
    }
    let terms = json!({"plan_id":id,"subscriber_name":name,"subscriber_id":number,"effective_date":start,"end_date":end});
    let group = latest_group(c, id)?;
    Ok(
        json!({"plan":plan,"group":group.map(|g|json!({"id":g["id"],"values":g["values"],"revision":g["revision"]})),"terms":terms,"source":existing}),
    )
}
fn clean(s: &Value) -> String {
    s.as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}
fn coincide(a: &Value, b: &Value) -> ApiResult<bool> {
    let open = |v: &Value| -> ApiResult<NaiveDate> {
        if v["end_date"] == "" {
            Ok(NaiveDate::MAX)
        } else {
            date(v, "end_date")
        }
    };
    Ok(date(a, "effective_date")? <= open(b)? && date(b, "effective_date")? <= open(a)?)
}
fn guard(
    c: &Connection,
    item: &Value,
    matches: &[Value],
    warnings: &mut BTreeSet<String>,
) -> ApiResult<()> {
    let key = coverage_key(item);
    let p = record(c, "patients", integer(item, "patient_id")?)?;
    for other in matches {
        if !coincide(item, other)? {
            continue;
        }
        if item["patient_id"] == other["patient_id"] {
            return Err(conflict(
                "This member already has overlapping coverage with that plan and subscriber ID.",
            ));
        }
        if coverage_key(other) != key {
            return Err(conflict(
                "Another subscriber name is already using this plan and member ID during these dates. Reconcile the subscriber first.",
            ));
        }
        if item["relationship"] == "self" && other["relationship"] == "self" {
            return Err(conflict(
                "This policy already has a self subscriber during the selected dates.",
            ));
        }
        let existing = record(c, "patients", integer(other, "patient_id")?)?;
        let head = |p: &Value| p["guarantor_id"].as_i64().or(p["id"].as_i64());
        if head(&existing) != head(&p) {
            warnings.insert("This policy covers separate billing households. Verify the relationship. No billing or portal access will be granted.".to_string());
        }
    }
    Ok(())
}
struct Review {
    view: Value,
    created: Vec<i64>,
    closed: Vec<i64>,
}
fn assemble(c: &Connection, v: &Value) -> ApiResult<Review> {
    let mode = text(v, "mode")?;
    match mode {
        "attach" => object(
            v,
            &[
                "mode",
                "plan_id",
                "subscriber",
                "effective_date",
                "end_date",
                "members",
                "reason",
            ],
        )?,
        "end" => object(v, &["mode", "source_id", "through", "members", "reason"])?,
        "switch" => object(
            v,
            &[
                "mode",
                "source_id",
                "plan_id",
                "subscriber",
                "effective_date",
                "end_date",
                "members",
                "reason",
            ],
        )?,
        _ => return Err(bad("Choose add, change plan or end coverage.")),
    }
    let reason = required(v, "reason", 500)?;
    let source = if mode == "attach" {
        Value::Null
    } else {
        record(c, "enrollments", integer(v, "source_id")?)?
    };
    let next = if mode == "end" {
        Value::Null
    } else {
        desired(c, v)?
    };
    let through = match mode {
        "end" => Some(canonical_day(text(v, "through")?)?),
        "switch" => Some(
            date(&next["terms"], "effective_date")?
                .pred_opt()
                .ok_or_else(|| bad("Choose a later start date."))?,
        ),
        _ => None,
    };
    let members = v["members"]
        .as_array()
        .filter(|a| (1..=20).contains(&a.len()))
        .ok_or_else(|| bad("Select 1–20 covered people."))?;
    let coverage = list(c, "enrollments")?;
    let mut warnings = BTreeSet::new();
    let mut affected = BTreeSet::new();
    let mut created = Vec::new();
    let mut closed = Vec::new();
    let mut seen = BTreeSet::new();
    let mut homes = BTreeSet::new();
    let mut policy = Vec::new();
    let mut changes = Vec::new();
    if !source.is_null() {
        let key = coverage_key(&source);
        for other in &coverage {
            if coverage_key(other) == key {
                policy.push(other);
            }
        }
    }
    let target_key = coverage_key(&next["terms"]);
    if mode != "end" {
        policy.extend(coverage.iter().filter(|x| coverage_key(x) == target_key));
    }
    // All periods being replaced finish before the new start. Build the
    // target set once so a family switch is independent of row order.
    let retiring: BTreeSet<_> = members
        .iter()
        .filter_map(|m| m["enrollment_id"].as_i64())
        .collect();
    let number = clean(&next["terms"]["subscriber_id"]);
    let mut matches = coverage
        .iter()
        .filter(|e| {
            e["plan_id"] == next["terms"]["plan_id"]
                && clean(&e["subscriber_id"]) == number
                && !e["id"].as_i64().is_some_and(|id| retiring.contains(&id))
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut included_source = false;
    for m in members {
        match mode {
            "attach" => object(m, &["patient_id", "relationship", "priority"])?,
            "switch" => object(m, &["enrollment_id", "relationship", "priority"])?,
            _ => object(m, &["enrollment_id"])?,
        }
        let old = if mode == "attach" {
            Value::Null
        } else {
            let previous = record(c, "enrollments", integer(m, "enrollment_id")?)?;
            if previous["id"] == source["id"] {
                included_source = true;
            }
            if coverage_key(&previous) != coverage_key(&source) {
                return Err(conflict(
                    "Select members from the same policy and subscriber.",
                ));
            }
            previous
        };
        let pid = integer(if mode == "attach" { m } else { &old }, "patient_id")?;
        let p = chart(c, pid, mode != "end")?;
        homes.insert(integer(&p, "household")?);
        if !seen.insert(pid) {
            return Err(bad("Select each person once."));
        }
        let mut out = vec![];
        if let Some(end) = through {
            if mode != "switch" || old["end_date"] != json!(end) {
                out = enrollments::shorten(c, &old, end, &reason)?;
                closed.push(integer(&old, "id")?);
            }
            for claim in &out {
                affected.insert(integer(claim, "id")?);
            }
        }
        let mut future = next["terms"].clone();
        if mode != "end" {
            choice(m, "relationship", &["self", "child", "spouse", "other"])?;
            let priority = integer(m, "priority")?;
            if !(1..=999).contains(&priority) {
                return Err(bad("Choose a priority from 1 to 999."));
            }
            future["patient_id"] = json!(pid);
            future["relationship"] = json!(text(m, "relationship")?);
            future["priority"] = json!(priority);
            if future["relationship"] == "self"
                && clean(&future["subscriber_name"]) != clean(&p["name"])
            {
                warnings.insert(format!(
                    "Check the subscriber name for chart #{pid}. It differs from the patient name."
                ));
            }
            guard(c, &future, &matches, &mut warnings)?;
            let entry = insert(c, "enrollments", future.clone())?;
            created.push(integer(&entry, "id")?);
            matches.push(entry);
        }
        let related = coverage
            .iter()
            .filter(|e| e["patient_id"] == pid)
            .collect::<Vec<_>>();
        let claims=out.iter().map(|z|json!({"id":z["id"],"service_date":z["service_date"],"status":z["status"],"total_cents":z["total_cents"],"stamp":digest(z)})).collect::<Vec<_>>();
        changes.push(json!({"person":p,"before":old,"through":through,"after":future,"claims":claims,"coverage_digest":digest(&json!(related))}));
    }
    if mode != "attach" && !included_source {
        return Err(bad(
            "Include the selected enrollment or start from a different member.",
        ));
    }
    if homes.len() > 1 {
        warnings.insert("This policy covers separate billing households. Verify the relationship. No billing or portal access will be granted.".to_string());
    }
    if mode == "switch" {
        warnings.insert("The previous policy ends the day before the new one starts. Recheck benefits, eligibility and any open estimates. Personal overrides stay on the original enrollment.".to_owned());
    }
    let mut view = json!({"mode":mode,"reason":reason,"from":source,"destination":next,"members":changes,"claim_ids":affected,"warnings":warnings,"policy_digest":digest(&json!(policy))});
    view["stamp"] = json!(digest(&view));
    Ok(Review {
        view,
        created,
        closed,
    })
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, RUN, None, &v)?;
    let review = assemble(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(review.view))
}
async fn commit(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(
        &v,
        &[
            "draft",
            "stamp",
            "accept_warnings",
            "claim_ids",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, RUN, None, &v)?;
    let (fingerprint, previous) = signed_attempt(&tx, RUN, &v)?;
    if let Some(p) = previous {
        return Ok((StatusCode::OK, Json(p)));
    }
    let Review {
        view,
        created,
        closed,
    } = assemble(&tx, &v["draft"])?;
    if v["stamp"] != view["stamp"] {
        return Err(conflict(
            "Coverage, identity or plan details changed. Review all members again.",
        ));
    }
    if view["warnings"] != json!([]) && v["accept_warnings"] != true {
        return Err(bad("Confirm the coverage warnings."));
    }
    if v["claim_ids"] != view["claim_ids"] {
        return Err(conflict(
            "Review each affected claim before confirming the change.",
        ));
    }
    let links=view["members"].as_array().unwrap().iter().enumerate().map(|(index,m)|{
        let next=created.get(index);
        json!({"patient_id":m["person"]["id"],"from_id":m["before"]["id"],"to_id":next,"through":m["through"]})
    }).collect::<Vec<_>>();
    let run = create(
        &tx,
        RUN,
        json!({"mode":view["mode"],"members":links,"created_ids":created,"closed_ids":closed,"affected_claim_ids":view["claim_ids"],"warnings":view["warnings"],"source_id":view["destination"]["source"]["enrollment"]["id"],"reason":view["reason"],"stamp":view["stamp"],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(run)))
}
/// Run the same single-member attach as the directory. The caller rolls a
/// preview back or signs the matching intake review in this transaction.
pub(crate) fn attach_submission(c: &Connection, v: &Value) -> ApiResult<(Value, i64)> {
    if v["mode"] != "attach" || v["members"].as_array().map(Vec::len) != Some(1) {
        return Err(bad("Review coverage for one patient at a time."));
    }
    auth::permissions::guard(c, RUN, None, v)?;
    let result = assemble(c, v)?;
    let id = result
        .created
        .first()
        .copied()
        .ok_or_else(|| bad("The enrollment was not created."))?;
    Ok((result.view, id))
}
