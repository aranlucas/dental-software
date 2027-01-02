//! An administrator can release three independent financial views on a local
//! patient pass. A pass never follows a household change or a statement hold.
use super::*;
use workflow::on_patient;

pub(crate) fn identity(c: &Connection, p: &Value) -> ApiResult<String> {
    let pid = integer(p, "id")?;
    let gid = p["guarantor_id"].as_i64().unwrap_or(pid);
    let head = record(c, "patients", gid)?;
    if head["status"] != "active" || p["status"] != "active" {
        return Err(conflict(
            "Review patient and guarantor status before sharing billing information.",
        ));
    }
    let events = list(c, "collection_events")?;
    let mut holds = Vec::new();
    for id in [pid, gid] {
        let last = events.iter().rev().find(|r| r["patient_id"] == id);
        if last.is_some_and(|e| e["hold"] == true) {
            return Err(conflict(
                "Review the statement hold in Collections before sharing billing information.",
            ));
        }
        holds.push(
            events
                .iter()
                .rev()
                .find(|r| r["patient_id"] == id && r["hold"] == true)
                .map(|r| &r["id"]),
        );
    }
    Ok(sha256_hex(
        &json!([pid, p["name"], p["dob"], gid, head["name"], holds]).to_string(),
    ))
}
pub(super) fn release(c: &Connection, patient: &Value, v: &Value) -> ApiResult<Value> {
    let balance = v["show_balance"] == true;
    let history = match v.get("show_payments") {
        None => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| bad("Select whether to share payment history."))?,
    };
    if !balance && !history && v["payment_plan_id"].is_null() {
        return Ok(Value::Null);
    }
    let pid = integer(patient, "id")?;
    let identity = identity(c, patient)?;
    if (history || !v["payment_plan_id"].is_null())
        && patient["guarantor_id"].as_i64().is_some_and(|id| id != pid)
    {
        return Err(conflict(
            "Only the responsible patient can receive a payment plan or payment history on a personal pass.",
        ));
    }
    let plan = if !v["payment_plan_id"].is_null() {
        let id = integer(v, "payment_plan_id")?;
        let p = on_patient(c, pid, "payment_plans", id)?;
        if p["status"] != "active" || p["guarantor_at_start"] != pid {
            return Err(conflict(
                "Select an active personal payment plan with a verified responsible party.",
            ));
        }
        let _ = financing::statement::personal(c, id)?;
        audit(c, "release_payment_plan", "payment_plans", id)?;
        json!({"id":id,"revision":p["revision"]})
    } else {
        Value::Null
    };
    if history {
        audit(c, "release_payments", "patients", pid)?
    }
    if balance {
        audit(c, "release_account", "patients", pid)?
    }
    Ok(json!({"identity":identity,"balance":balance,"history":history,"plan":plan}))
}
fn entry(line: &Value) -> ApiResult<Value> {
    Ok(
        json!({"kind":line["kind"],"service_date":accounts::ledger_day(line)?,"amount_cents":line["amount_cents"]}),
    )
}
fn account(c: &Connection, pid: i64, day: NaiveDate) -> ApiResult<Value> {
    let summary = accounts::summary(c, pid, day)?;
    let lines = summary["ledger"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .rev()
        .take(25)
        .map(entry)
        .collect::<ApiResult<Vec<_>>>()?;
    let statements=patient_records(c,"statements",pid)?.into_iter().rev().filter(|s|s["patient_id"]==pid).take(3).map(|s|{
    let account=&s["account"];
    let entries=account["ledger"].as_array().ok_or_else(invalid)?.iter().map(entry).collect::<ApiResult<Vec<_>>>()?;
    Ok(json!({"id":s["id"],"as_of":s["as_of"],"balance_cents":account["balance_cents"],"entries":entries}))
 }).collect::<ApiResult<Vec<_>>>()?;
    Ok(json!({"balance_cents":summary["balance_cents"],"lines":lines,"statements":statements}))
}
fn history(c: &Connection, pid: i64, today: NaiveDate) -> ApiResult<Value> {
    let mut items = Vec::new();
    for row in patient_records(c, "ledger", pid)? {
        if row["patient_id"] != pid {
            continue;
        }
        let label = match row["kind"].as_str() {
            Some("payment") if row["claim_id"].is_i64() => "insurance",
            Some("payment") => "payment",
            Some("refund") if row["refund_recipient_type"] == "payer" => "payer_return",
            Some("refund") => "refund",
            _ => continue,
        };
        let day = accounts::ledger_day(&row)?;
        if day > today {
            continue;
        }
        items.push((day,integer(&row,"id")?,json!({"date":day,"kind":label,"amount_cents":integer(&row,"amount_cents")?.unsigned_abs()})));
    }
    items.sort_by_key(|(day, id, _)| std::cmp::Reverse((*day, *id)));
    Ok(
        json!({"more":items.len()>50,"lines":items.into_iter().take(50).map(|(_,_,v)|v).collect::<Vec<_>>() }),
    )
}
pub(super) fn view(
    c: &Connection,
    patient: &Value,
    scope: &Value,
    day: NaiveDate,
) -> ApiResult<Value> {
    if scope.is_null() {
        return Ok(Value::Null);
    }
    let pid = integer(patient, "id")?;
    let identity = match identity(c, patient) {
        Ok(x) => x,
        Err(ApiError(StatusCode::CONFLICT, _)) => return Ok(Value::Null),
        Err(e) => return Err(e),
    };
    if scope["identity"] != identity {
        return Ok(Value::Null);
    }
    let mut result = json!({});
    if scope["balance"] == true {
        result["billing"] = account(c, pid, day)?;
    }
    let personal = patient["guarantor_id"].as_i64().unwrap_or(pid) == pid;
    if scope["history"] == true && personal {
        result["payments"] = history(c, pid, day)?;
    }
    if let Some(id) = scope["plan"]["id"].as_i64().filter(|_| personal) {
        let p = on_patient(c, pid, "payment_plans", id)?;
        if p["status"] == "active"
            && p["guarantor_at_start"] == pid
            && p["revision"] == scope["plan"]["revision"]
        {
            match financing::statement::personal(c, id) {
                Ok(plan) => result["plan"] = plan,
                Err(ApiError(StatusCode::CONFLICT, _)) => (),
                Err(e) => return Err(e),
            }
        }
    }
    Ok(result)
}
