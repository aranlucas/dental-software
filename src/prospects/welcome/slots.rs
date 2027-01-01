//! The visitor only receives a service label, public office information and
//! staff-selected times. Repeat the same availability checks on submission.
use super::*;
use std::collections::BTreeSet;

fn site(c: &Connection, id: &Value) -> ApiResult<Value> {
    let all = contact(c, id)?;
    if all.is_null() {
        return Ok(Value::Null);
    }
    Ok(json!({"name":all["name"],"phone":all["phone"],"address":all["address"]}))
}
fn contact(c: &Connection, id: &Value) -> ApiResult<Value> {
    if id.is_null() {
        return office::portal_contact(c);
    }
    let row = record(
        c,
        "office_sites",
        id.as_i64().ok_or_else(|| bad("Choose an office."))?,
    )?;
    if row["active"] != true {
        return Err(conflict("Choose an active office."));
    }
    office::contact(&row)
}
pub(super) fn verify(c: &Connection, scope: &Value) -> ApiResult<()> {
    routing::check(c, scope)?;
    if site(c, &scope["site_id"])? != scope["office"] || owner(c, scope)? != scope["owner"] {
        return Err(invalid());
    }
    if let Some(id) = scope["source_version_id"].as_i64() {
        sources::active(c, id)?;
    }
    Ok(())
}

fn free(c: &Connection, slot: &Value, office_id: &Value) -> ApiResult<bool> {
    let Some(start) = timestamp(slot, "start")?.and_local_timezone(Local).single() else {
        return Ok(false);
    };
    let Some(end) = timestamp(slot, "end")?.and_local_timezone(Local).single() else {
        return Ok(false);
    };
    if start <= Local::now() + Duration::minutes(5)
        || end - start != end.naive_local() - start.naive_local()
    {
        return Ok(false);
    }
    let placement = office::visit_site(c, slot)?.unwrap_or_default();
    if &placement["id"] != office_id {
        return Ok(false);
    }
    match scheduling::validate_appointment(c, slot).and_then(|_| check_occupancy(c, slot, 0)) {
        Ok(()) => Ok(true),
        Err(e) if e.0.is_client_error() => Ok(false),
        Err(e) => Err(e),
    }
}

fn generate(c: &Connection, plan: &Value) -> ApiResult<Value> {
    let rows = plan["windows"]
        .as_array()
        .filter(|r| r.len() <= 7)
        .ok_or_else(|| bad("Use up to seven start times."))?;
    let mut blocked = 0;
    let mut times = BTreeSet::new();
    let mut slots = Vec::new();
    let today = Local::now().date_naive();
    for row in rows {
        object(row, &["start", "minutes", "provider", "operatory", "count"])?;
        let provider = compact(row, "provider", true, 200)?;
        let operatory = compact(row, "operatory", true, 200)?;
        scheduling::catalog(c, "providers", provider)?;
        scheduling::catalog(c, "operatories", operatory)?;
        let from = timestamp(row, "start")?;
        let minutes = integer(row, "minutes")?;
        let count = integer(row, "count")?;
        if !(1..=12).contains(&count)
            || !(15..=180).contains(&minutes)
            || minutes % 5 != 0
            || from.date() < today
            || from.date() > today + Duration::days(365)
            || from.format("%Y-%m-%dT%H:%M").to_string() != text(row, "start")?
        {
            return Err(bad(
                "Choose 1–12 times per row, 15–180 minutes each in five-minute steps, within the next year.",
            ));
        }
        for index in 0..count {
            let begin = from + Duration::minutes(minutes * index);
            let end = begin + Duration::minutes(minutes);
            if end.date() != from.date() || !times.insert(begin) || times.len() > 36 {
                return Err(bad(
                    "Offer up to 36 distinct times. Keep each row on one day.",
                ));
            }
            let fmt = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M").to_string();
            let mut slot = json!({"provider":provider,"operatory":operatory,"start":fmt(begin),"end":fmt(end),"status":"scheduled","reason":"First visit request"});
            scheduling::defaults("appointments", &mut slot);
            if free(c, &slot, &plan["site_id"])? {
                slots.push(slot);
            } else {
                blocked += 1;
            }
        }
    }
    if !rows.is_empty() && slots.is_empty() {
        return Err(conflict(
            "No times are available at this office. Check the room location, hours, holds and notice period.",
        ));
    }
    slots.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
    Ok(json!({"times":slots,"unavailable":blocked}))
}

pub(super) fn proposal(c: &Connection, plan: &Value) -> ApiResult<Value> {
    object(
        plan,
        &[
            "label",
            "professional",
            "allow_files",
            "site_id",
            "source_version_id",
            "assignee_id",
            "route",
            "policy_id",
            "hold_minutes",
            "windows",
        ],
    )?;
    let label = compact(plan, "label", true, 100)?;
    let office = site(c, &plan["site_id"])?;
    routing::check(c, plan)?;
    let assignee = owner(c, plan)?;
    let source = if !plan["source_version_id"].is_null() {
        let row = sources::active(c, integer(plan, "source_version_id")?)?;
        json!({"name":row["name"],"kind":row["kind"]})
    } else {
        Value::Null
    };
    if !matches!(integer(plan, "hold_minutes")?, 15 | 30 | 60 | 120) {
        return Err(bad("Choose a hold of 15, 30, 60 or 120 minutes."));
    }
    if plan.get("professional").is_some_and(|b| !b.is_boolean())
        || plan["professional"] == true && source["kind"] != "doctor"
    {
        return Err(bad(
            "Choose a current professional referral source for a referring office.",
        ));
    }
    if plan.get("allow_files").is_some_and(|b| !b.is_boolean())
        || plan["allow_files"] == true && plan["professional"] != true
    {
        return Err(bad("Only a referring office can attach referral files."));
    }
    let slots = generate(c, plan)?;
    let mut scope = json!({"allow_files":plan["allow_files"]==true,"professional":plan["professional"]==true,"label":label,"office":office,"site_id":plan["site_id"],"source_version_id":plan["source_version_id"],
        "source":source,"assignee_id":assignee["id"],"owner":assignee,"route":plan["route"]==true,"policy_id":plan["policy_id"],"hold_minutes":plan["hold_minutes"],"times":slots["times"],"unavailable":slots["unavailable"]});
    scope["digest"] = json!(sha256_hex(&json!([plan, scope]).to_string()));
    Ok(scope)
}

pub(super) fn selected(c: &Connection, v: &Value) -> ApiResult<Value> {
    let mut scope = proposal(c, &v["plan"])?;
    if v["digest"] != scope["digest"] {
        return Err(conflict(
            "The available times or settings changed. Review the release again.",
        ));
    }
    let input = v["starts"]
        .as_array()
        .ok_or_else(|| bad("Review the selected times."))?;
    let mut requested = BTreeSet::new();
    for item in input {
        let when = item
            .as_str()
            .ok_or_else(|| bad("Check the released times."))?;
        if !requested.insert(when) {
            return Err(bad("Select each time once."));
        }
    }
    let list = scope["times"].as_array_mut().unwrap();
    if !list.is_empty() && requested.is_empty() {
        return Err(bad("Select a time or switch to contact only."));
    }
    list.retain(|s| requested.contains(s["start"].as_str().unwrap()));
    if requested.len() != list.len() {
        return Err(bad("Select only the times in this preview."));
    }
    Ok(scope)
}

pub(super) fn view(c: &Connection, scope: &Value, expires: i64) -> ApiResult<Value> {
    let mut times = Vec::new();
    for slot in scope["times"].as_array().unwrap() {
        if free(c, slot, &scope["site_id"])? {
            times.push(json!({"start":slot["start"],"end":slot["end"]}));
        }
    }
    let mut result = json!({"label":scope["label"],"office":scope["office"],"hold_minutes":scope["hold_minutes"],"times":times,"expires":expires});
    if scope["professional"] == true {
        result["professional"] = json!(true);
        result["allow_files"] = json!(scope["allow_files"] == true);
    }
    Ok(result)
}

pub(super) fn request(c: &Connection, scope: &Value, start: &Value) -> ApiResult<Value> {
    if start.is_null() {
        return Ok(Value::Null);
    }
    let slot = scope["times"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| &s["start"] == start)
        .ok_or_else(|| bad("Choose one of the times shown, or leave the time open."))?;
    if !free(c, slot, &scope["site_id"])? {
        return Err(conflict(
            "That time is unavailable. Refresh the list or ask the front desk to choose a time.",
        ));
    }
    Ok(slot.clone())
}
