//! Compare only plan-level terms. Selected portions can be published to a
//! different plan, never to personal overrides, usages or test file profiles.
use super::*;
pub(super) const CHANGE: &str = "plan_term_changes";
const BENEFIT: &str = "insurance_benefit_versions";
const EXCLUSION: &str = "insurance_exclusion_versions";
const YEAR: &str = benefits::POLICY;
const CATEGORY: &str = benefits::categories::VERSION;
const LIMIT: &str = benefits::limits::EDITION;
const SUBSTITUTION: &str = benefits::substitutions::VERSION;
const SOURCES: [(&str, &str, &str); 6] = [
    ("rates", BENEFIT, "rules"),
    ("exclusions", EXCLUSION, "rules"),
    ("calendar", YEAR, "terms"),
    ("limits", LIMIT, "rules"),
    ("categories", CATEGORY, "groups"),
    ("substitutions", SUBSTITUTION, "rules"),
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/plan-terms.js",
            asset(
                "text/javascript",
                include_str!("../../static/plan-terms.js"),
            ),
        )
        .route("/api/payers/terms/compare", post(compare))
        .route("/api/payers/terms/preview", post(preview))
        .route("/api/payers/terms/save", post(save_change))
}
fn base(v: &Value) -> Value {
    json!({"coverage_percent":v["coverage_percent"],"deductible_cents":v["deductible_cents"],"annual_max_cents":v["annual_max_cents"]})
}
fn current(c: &Connection, id: i64) -> ApiResult<Value> {
    let mut p = record(c, "insurance_plans", id)?;
    defaults("insurance_plans", &mut p);
    let mut terms = json!({"base":base(&p),"fees":null});
    let mut versions = json!({});
    if let Some(version) = p["fee_schedule_version_id"].as_i64() {
        let f = record(c, "fee_schedule_versions", version)?;
        if f["purpose"].as_str().unwrap_or("allowed") != "allowed" {
            return Err(bad("Review this plan’s allowed fee schedule."));
        }
        terms["fees"] = json!({"id":version,"name":f["name"],"revision":f["revision"]});
    }
    for (key, kind, field) in SOURCES {
        let data = list(c, kind)?;
        let item = match kind {
            BENEFIT | EXCLUSION | LIMIT => data
                .iter()
                .rfind(|s| s["scope"] == "plan" && s["target_id"] == id),
            _ => benefits::latest(&data, &p),
        };
        if let Some(r) = item {
            terms[key] = r[field].clone();
            versions[key] = json!({"id":r["id"],"edition":if matches!(kind,BENEFIT|EXCLUSION){&r["revision"]}else{&r["edition"]}});
        } else {
            terms[key] = if kind == YEAR {
                json!({"renewal_month":1,"family_max_cents":null,"family_deductible_cents":null})
            } else {
                json!([])
            };
        }
    }
    let shared = benefits::substitutions::practice::active(&list(c, SUBSTITUTION)?, &p)
        .map(|x| json!({"id":x["id"],"rules":x["rules"]}));
    let group = latest_group(c, id)?
        .map(|g| json!({"status":g["status"],"revision":g["revision"],"values":g["values"]}));
    let gaps = benefits::substitutions::gaps(
        c,
        p["fee_schedule_version_id"].as_i64(),
        &terms["substitutions"],
    )?;
    Ok(
        json!({"plan":p,"terms":terms,"versions":versions,"group":group,"fee_gaps":gaps,"shared_substitutions":shared}),
    )
}
fn sample(c: &Connection, view: &Value, q: &Value) -> ApiResult<Value> {
    object(q, &["code", "service_date", "tooth", "billed_cents"])?;
    let date = canonical_day(text(q, "service_date")?)?;
    let code = required(q, "code", 60)?.to_ascii_uppercase();
    let tooth = field(q, "tooth", 8)?.to_ascii_uppercase();
    if !tooth.is_empty() && !teeth::universal(&tooth) {
        return Err(bad("Choose a valid Universal tooth number."));
    }
    let fee = integer(q, "billed_cents")?;
    if !(0..=100_000_000).contains(&fee) {
        return Err(bad("Use a sample fee up to 100,000,000 cents."));
    }
    let p = &view["plan"];
    let none = json!({"id":0});
    let rate = insurance_benefits::select(&list(c, BENEFIT)?, &none, p, &code, date)?;
    let exclusion = insurance_exclusions::select(
        &list(c, EXCLUSION)?,
        &none,
        p,
        &json!({"code":code,"tooth":tooth}),
        date,
    )?;
    let schedule = fee_schedules::select(c, p, &code, date, fee)?;
    let schedule = benefits::substitutions::Table::load(c, p)?.allowance(
        c,
        p,
        &json!({"code":code,"tooth":tooth,"fee_cents":fee}),
        date,
        schedule,
    )?;
    let allowed = integer(&schedule, "allowed_cents")?;
    // Show a rule lookup, not a patient estimate. No assumptions about
    // prior claims, remaining deductible, usage or maximums.
    let matches = |x: &Value| -> ApiResult<bool> {
        let matcher: code_rules::Matcher = serde_json::from_value(x["matcher"].clone())
            .map_err(|_| bad("Review stored code matching rules."))?;
        Ok(matcher.matches(&code))
    };
    let mut caps = Vec::new();
    for item in view["terms"]["categories"].as_array().into_iter().flatten() {
        if matches(item)? {
            caps.push(item);
        }
    }
    let mut restrictions = Vec::new();
    for item in view["terms"]["limits"].as_array().into_iter().flatten() {
        if matches(item)?
            && crate::date(item, "start")? <= date
            && (item["through"].is_null() || crate::date(item, "through")? >= date)
        {
            restrictions.push(item);
        }
    }
    Ok(
        json!({"code":code,"date":date,"tooth":tooth,"billed_cents":fee,"allowed_cents":allowed,"fee":schedule["source"],
        "substitution":schedule["substitution"],"rate":rate,"exclusion":exclusion,"limits":restrictions,"categories":caps}),
    )
}
async fn compare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["plan_ids", "sample"])?;
    let ids = v["plan_ids"]
        .as_array()
        .filter(|a| (1..=3).contains(&a.len()))
        .ok_or_else(|| bad("Choose one to three plans."))?;
    let c = lock(&db)?;
    let mut seen = BTreeSet::new();
    let mut views = vec![];
    for key in ids {
        let id = key
            .as_i64()
            .filter(|x| seen.insert(*x))
            .ok_or_else(|| bad("Choose distinct plans."))?;
        let mut plan = current(&c, id)?;
        if !v["sample"].is_null() {
            plan["sample"] = sample(&c, &plan, &v["sample"])?;
        }
        views.push(plan);
    }
    for id in seen {
        audit(&c, "compare_terms", "insurance_plans", id)?;
    }
    Ok(Json(json!({"plans":views})))
}
fn apply_base(plan: &mut Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &["annual_max_cents", "deductible_cents", "coverage_percent"],
    )?;
    for key in ["annual_max_cents", "deductible_cents", "coverage_percent"] {
        plan[key] = json!(integer(v, key)?);
    }
    Ok(())
}
fn prepare(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "target_id")?;
    let target = current(c, id)?;
    let reason = required(v, "reason", 500)?;
    let mut changed = BTreeMap::new();
    let mut deleting = Vec::new();
    let source = if !v["source_id"].is_null() {
        object(v, &["source_id", "target_id", "sections", "reason"])?;
        let from = integer(v, "source_id")?;
        if from == id {
            return Err(bad("Choose a different source plan."));
        }
        let source = current(c, from)?;
        if source["plan"]["is_medical"] != target["plan"]["is_medical"] {
            return Err(bad("Copy only between plans of the same classification."));
        }
        let parts = v["sections"]
            .as_array()
            .filter(|a| (1..=SOURCES.len() + 2).contains(&a.len()))
            .ok_or_else(|| bad("Choose at least one table to copy."))?;
        let mut seen = BTreeSet::new();
        for value in parts {
            let k = value
                .as_str()
                .filter(|s| seen.insert(*s) && source["terms"].get(*s).is_some())
                .ok_or_else(|| bad("Choose each plan table once."))?;
            let new = &source["terms"][k];
            if *new != target["terms"][k] {
                if new.is_null() || new == &json!([]) {
                    deleting.push(k);
                }
                changed.insert(k, new.clone());
            }
        }
        source
    } else {
        object(v, &["target_id", "base", "reason"])?;
        let mut p = target["plan"].clone();
        apply_base(&mut p, &v["base"])?;
        finance::validate(c, "insurance_plans", &p, id)?;
        if base(&p) != target["terms"]["base"] {
            changed.insert("base", base(&p));
        }
        Value::Null
    };
    if changed.is_empty() {
        return Err(bad("The selected plan terms are already the same."));
    }
    let gaps = if changed.contains_key("fees") || changed.contains_key("substitutions") {
        let schedule = changed.get("fees").unwrap_or(&target["terms"]["fees"]);
        let rules = changed
            .get("substitutions")
            .unwrap_or(&target["terms"]["substitutions"]);
        benefits::substitutions::gaps(c, schedule["id"].as_i64(), rules)?
    } else {
        Vec::new()
    };
    let shared_gaps = if changed.contains_key("fees") && target["shared_substitutions"].is_object()
    {
        let schedule = changed.get("fees").unwrap_or(&target["terms"]["fees"]);
        benefits::substitutions::gaps(
            c,
            schedule["id"].as_i64(),
            &target["shared_substitutions"]["rules"],
        )?
    } else {
        Vec::new()
    };
    let mut preview = Vec::new();
    for (key, values) in changed {
        preview.push(json!({"key":key,"old":target["terms"][key],"new":values,"previous":target["versions"][key],"source_version":source["versions"][key]}));
    }
    let affected = |kind: &str| -> ApiResult<Vec<Value>> {
        Ok(list(c, kind)?
            .into_iter()
            .filter(|x| x["plan_id"] == id)
            .collect())
    };
    let members = affected("enrollments")?;
    let claims = affected("claims")?;
    let people: BTreeSet<i64> = members
        .iter()
        .filter_map(|x| x["patient_id"].as_i64())
        .collect();
    let mut view = json!({"target":target["plan"],"source":source["plan"],"reason":reason,"changes":preview,"clears":deleting,
     "enrollments":members.len(),"patients":people.len(),"claims":claims.len(),"context":digest(&json!([target,source,members,claims]))});
    view["fee_gaps"] = json!(gaps);
    view["shared_gaps"] = json!(shared_gaps);
    view["stamp"] = json!(digest(&view));
    Ok(view)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    auth::permissions::guard(&c, CHANGE, None, &v)?;
    Ok(Json(prepare(&c, &v)?))
}
fn publish(
    c: &Connection,
    plan: &Value,
    part: &Value,
    reason: &str,
    from: &Value,
) -> ApiResult<Value> {
    let key = text(part, "key")?;
    let (_, kind, field) = SOURCES
        .into_iter()
        .find(|entry| entry.0 == key)
        .ok_or_else(|| bad("Unrecognized benefit table."))?;
    let previous = &part["previous"];
    let edition = previous["edition"]
        .as_i64()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| bad("Table revision limit."))?;
    let source = format!("Copied from plan #{}. {}", from["id"], reason);
    let mut event = json!({"previous_id":previous["id"],"copied_from":{"plan_id":from["id"],"version_id":part["source_version"]["id"]}});
    event[field] = part["new"].clone();
    if matches!(kind, BENEFIT | EXCLUSION) {
        event["scope"] = json!("plan");
        event["target_id"] = plan["id"].clone();
        event["target_snapshot"] = plan.clone();
        event["revision"] = json!(edition);
        event["reason"] = json!(source);
        event["actor"] = json!(auth::actor_snapshot());
        event["source"] = json!("staff_entered_unverified");
        return insert(c, kind, event);
    }
    event["plan_id"] = plan["id"].clone();
    event["edition"] = json!(edition);
    event["source"] = json!(source);
    if kind == LIMIT {
        event["scope"] = json!("plan");
        event["target_id"] = plan["id"].clone();
        event["plan_edition_id"] = previous["id"].clone();
        event["inherit"] = json!(false);
    }
    if kind == SUBSTITUTION {
        event["schedule_version_id"] = plan["fee_schedule_version_id"].clone();
    }
    if kind == YEAR {
        event["plan_snapshot"] = plan.clone();
    }
    create(c, kind, event)
}
fn save_all(c: &Connection, view: &Value) -> ApiResult<(Value, Vec<Value>)> {
    let mut plan = view["target"].clone();
    let id = integer(&plan, "id")?;
    let reason = text(view, "reason")?;
    let mut editions = Vec::new();
    let changes = view["changes"]
        .as_array()
        .ok_or_else(|| bad("Review the proposed changes."))?;
    if let Some(base) = changes.iter().find(|r| r["key"] == "base") {
        apply_base(&mut plan, &base["new"])?;
        finance::validate(c, "insurance_plans", &plan, id)?;
        plan["updated_at"] = json!(Utc::now().to_rfc3339());
        save(c, "insurance_plans", id, &plan)?;
    }
    if let Some(fees) = changes.iter().find(|r| r["key"] == "fees") {
        let result = fee_schedules::assign_checked(c, &plan, fees["new"]["id"].as_i64(), reason)?;
        editions.push(json!({"key":"fees","assignment_id":result["id"]}));
        plan = result["after"].clone();
    }
    for part in changes
        .iter()
        .filter(|r| r["key"] != "base" && r["key"] != "fees")
    {
        let event = publish(c, &plan, part, reason, &view["source"])?;
        editions.push(json!({"key":part["key"],"id":event["id"],"previous_id":part["previous"]["id"],"copied_from":part["source_version"]["id"]}));
    }
    audit(c, "publish_plan_terms", "insurance_plans", id)?;
    Ok((plan, editions))
}
async fn save_change(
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
            "acknowledge_clear",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, CHANGE, None, &v)?;
    let (fingerprint, existing) = signed_attempt(&tx, CHANGE, &v)?;
    if let Some(item) = existing {
        return Ok((StatusCode::OK, Json(item)));
    }
    let view = prepare(&tx, &v["draft"])?;
    if view["stamp"] != v["stamp"] {
        return Err(conflict(
            "Plan terms or affected records changed. Run the comparison again.",
        ));
    }
    if view["clears"] != json!([]) && v["acknowledge_clear"] != true {
        return Err(bad("Check the table removals before publishing."));
    }
    let receipt = publish_checked(&tx, &view, Some((&v["request_id"], &fingerprint)))?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(receipt)))
}

fn publish_checked(
    c: &Connection,
    view: &Value,
    request: Option<(&Value, &str)>,
) -> ApiResult<Value> {
    let (plan, editions) = save_all(c, view)?;
    let keys = view["changes"]
        .as_array()
        .ok_or_else(|| bad("Review the changes to the target plan."))?
        .iter()
        .map(|r| &r["key"])
        .collect::<Vec<_>>();
    let mut item = json!({"plan_id":plan["id"],"from_id":view["source"]["id"],"source_plan":view["source"]["plan_name"],
        "before":base(&view["target"]),"after":base(&plan),"sections":keys,"versions":editions,"patients":view["patients"],"claims":view["claims"],"reason":view["reason"],"clears":view["clears"],
        "stamp":view["stamp"]});
    if let Some((id, fingerprint)) = request {
        item["request_id"] = id.clone();
        item["fingerprint"] = json!(fingerprint);
    }
    create(c, CHANGE, item)
}

pub(crate) fn apply_reviewed_limits(
    c: &Connection,
    plan_id: i64,
    maximum: Option<Value>,
    deductible: Option<Value>,
) -> ApiResult<Value> {
    let mut data = base(&record(c, "insurance_plans", plan_id)?);
    if let Some(n) = maximum {
        data["annual_max_cents"] = n
    }
    if let Some(n) = deductible {
        data["deductible_cents"] = n
    }
    // A shared plan history entry must never contain the member's identity or staff note.
    let view = prepare(
        c,
        &json!({"target_id":plan_id,"base":data,"reason":"Staff review of calendar-year dental benefits on a test 271"}),
    )?;
    Ok(publish_checked(c, &view, None)?["id"].clone())
}
