use super::*;
pub(super) fn latest(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut result = BTreeMap::new();
    for p in list(c, POLICY)? {
        result.insert(integer(&p, "plan_id")?, p);
    }
    Ok(result)
}
fn rules(v: &Value) -> ApiResult<Value> {
    object(v, KINDS)?;
    let mut by_type = json!({});
    for key in KINDS {
        let Some(input) = v.get(*key) else {
            continue;
        };
        let input = input
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 100)
            .ok_or_else(|| bad("Enter up to 100 procedure codes for each selected type."))?;
        let mut codes = BTreeSet::new();
        for i in input {
            let code = i.as_str().unwrap_or_default().trim().to_ascii_uppercase();
            if code == "*" && input.len() > 1
                || code != "*"
                    && (code.is_empty()
                        || code.len() > 32
                        || !code
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)))
            {
                return Err(bad("Use exact procedure codes or one * for all codes."));
            }
            if !codes.insert(code) {
                return Err(bad("List each code once per attachment type."));
            }
        }
        by_type[*key] = json!(codes);
    }
    Ok(by_type)
}
pub(super) async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "plan_id",
            "last_id",
            "enforce",
            "by_type",
            "basis",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, POLICY, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let id = integer(&v, "plan_id")?;
    let plan = record(&tx, "insurance_plans", id)?;
    let previous = latest(&tx)?;
    let last = previous.get(&id).unwrap_or(&Value::Null);
    if v["last_id"] != last["id"] {
        return Err(conflict(
            "This checklist changed. Review the latest version.",
        ));
    }
    let by_type = rules(&v["by_type"])?;
    let basis = text(&v, "basis")?;
    let enforce = v["enforce"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to require review."))?;
    if basis.chars().count() > 180 || basis.chars().any(char::is_control) {
        return Err(bad("Enter a short source or reason for this rule."));
    }
    if by_type == json!({})
        && (enforce || last["by_type"].is_null() || last["by_type"] == json!({}))
    {
        return Err(bad(
            "Add at least one rule, or clear a published checklist without requiring review.",
        ));
    }
    let saved = create(
        &tx,
        POLICY,
        json!({"plan_id":id,"carrier":plan["carrier"],"plan":plan["plan_name"],"previous_id":last["id"],"enforce":enforce,"by_type":by_type,"basis":basis,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
