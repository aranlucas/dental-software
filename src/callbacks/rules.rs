//! Choose by the visit date. A rule already in effect can change for
//! tomorrow, preserving calls due today even when a type is retired.
use super::*;
pub(super) fn effective<'a>(rules: &'a [Value], a: &Value) -> ApiResult<Option<&'a Value>> {
    if a["visit_type_id"].is_null() {
        return Ok(None);
    }
    let day = timestamp(a, "start")?.date();
    for r in rules
        .iter()
        .rev()
        .filter(|r| r["visit_type_id"] == a["visit_type_id"])
    {
        if date(r, "effective")? <= day {
            return Ok((r["active"] == true).then_some(r));
        }
    }
    Ok(None)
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
            "visit_type_id",
            "type_revision",
            "active",
            "effective",
            "days",
            "priority",
            "instruction",
            "previous_id",
            "reason",
            "owner_id",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, RULE, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let id = integer(&v, "visit_type_id")?;
    let kind = record(&tx, "visit_types", id)?;
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose a callback status."))?;
    if (active && kind["active"] != true) || v["type_revision"] != kind["revision"] {
        return Err(conflict("Review the current visit type first."));
    }
    let all = list(&tx, RULE)?;
    let last = all.iter().rev().find(|r| r["visit_type_id"] == id);
    if last.map_or(&Value::Null, |r| &r["id"]) != &v["previous_id"] {
        return Err(conflict("Review the latest callback rule."));
    }
    if !active && last.is_none_or(|p| p["active"] != true) {
        return Err(bad("Select a current rule to turn off."));
    }
    let today = Local::now().date_naive();
    let from = canonical_day(text(&v, "effective")?)?;
    let earliest = if let Some(prev) = last {
        date(prev, "effective")?.max(today + chrono::Duration::days(1))
    } else {
        today
    };
    if from < earliest {
        return Err(bad(&format!(
            "Use an effective date on or after {earliest}."
        )));
    }
    let mut data = json!({"visit_type_id":id,"visit_type":kind["name"],"type_revision":kind["revision"],"previous_id":v["previous_id"],"active":active,"effective":from,
    "reason":words(&v,"reason",500,last.is_some())?,"request_id":v["request_id"],"fingerprint":fp});
    if active {
        let n = integer(&v, "days")?;
        if !(0..=60).contains(&n) {
            return Err(bad("Choose zero through 60 days after the visit."));
        }
        data["days"] = json!(n);
        data["priority"] = priority(&v)?;
        data["instruction"] = json!(words(&v, "instruction", 600, true)?);
        data["owner"] = owner(&tx, &v)?;
    } else if ["days", "priority", "instruction", "owner_id"]
        .iter()
        .any(|k| !v[*k].is_null())
    {
        return Err(bad("Omit callback details when turning a rule off."));
    }
    let saved = create(&tx, RULE, data)?;
    tx.commit()?;
    Ok(Json(saved))
}
