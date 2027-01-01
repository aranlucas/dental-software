//! Hold only the requested opening. A hold has no chart or contact fields,
//! is never an appointment and cannot be restored by reopening an inquiry.
use super::*;

fn live(r: &Value) -> bool {
    r["status"] == "held"
        && r["expires"]
            .as_i64()
            .is_some_and(|n| n > Utc::now().timestamp())
        && timestamp(&r["slot"], "start").is_ok_and(|t| t > Local::now().naive_local())
}
pub(crate) fn reservations(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut out = Vec::new();
    for r in list(c, HOLD)?.iter().filter(|r| live(r)) {
        let mut slot = r["slot"].clone();
        slot["id"] = r["id"].clone();
        slot["expires"] = r["expires"].clone();
        out.push(slot);
    }
    Ok(out)
}
pub(crate) fn check(c: &Connection, visit: &Value) -> ApiResult<()> {
    let start = timestamp(visit, "start")?;
    let end = timestamp(visit, "end")?;
    for slot in reservations(c)? {
        if start < timestamp(&slot, "end")?
            && end > timestamp(&slot, "start")?
            && (slot["operatory"] == visit["operatory"]
                || scheduling::providers_overlap(visit, &slot)?)
        {
            return Err(conflict(
                "This provider or room is reserved for a first visit request.",
            ));
        }
    }
    Ok(())
}

pub(super) fn place(c: &Connection, item: &Value, slot: &Value, minutes: i64) -> ApiResult<Value> {
    let start = timestamp(slot, "start")?
        .and_local_timezone(Local)
        .single()
        .ok_or_else(|| conflict("Choose a different time."))?;
    let expires = (Utc::now().timestamp() + minutes * 60).min(start.timestamp());
    create(
        c,
        HOLD,
        json!({"inquiry_id":item["id"],"slot":slot,"status":"held","expires":expires,"events":[]}),
    )
}
fn current_hold(c: &Connection, item: &Value) -> ApiResult<Option<Value>> {
    if item["requested_time"].is_null() {
        return Ok(None);
    }
    let result = list(c, HOLD)?
        .into_iter()
        .find(|r| r["inquiry_id"] == item["id"])
        .ok_or_else(|| conflict("The first visit hold is missing."))?;
    Ok(Some(result))
}
pub(super) fn preview(c: &Connection, item: &Value) -> ApiResult<Value> {
    if let Some(r) = current_hold(c, item)? {
        return Ok(
            json!({"id":r["id"],"revision":r["revision"],"held":live(&r),"slot":r["slot"],"expires":r["expires"]}),
        );
    }
    Ok(Value::Null)
}

pub(super) fn release(c: &Connection, item: &Value, action: &str, note: &str) -> ApiResult<()> {
    if let Some(mut r) = current_hold(c, item)?
        && r["status"] == "held"
        && (action != "release" || live(&r))
    {
        let state = if !live(&r) {
            "expired"
        } else if action == "book" {
            "booked"
        } else {
            "released"
        };
        return transition(
            c,
            HOLD,
            &mut r,
            json!({"status":state,"action":action,"note":note}),
        );
    }
    if matches!(action, "release" | "book") {
        return Err(conflict(
            "There is no active hold. Review this inquiry again.",
        ));
    }
    Ok(())
}

pub(super) fn register(
    c: &Connection,
    item: &Value,
    report: &Value,
    v: &Value,
    note: &str,
) -> ApiResult<()> {
    let hold = &report["hold"];
    if hold["held"] == true {
        let action = text(v, "hold_action")?;
        if !matches!(action, "book" | "release") {
            return Err(bad("Use the requested time or release the hold."));
        }
        let slot = &hold["slot"];
        let appt = &v["appointment"];
        let exact = slot["start"] == appt["start"]
            && slot["provider"] == appt["provider"]
            && slot["operatory"] == appt["operatory"]
            && appt["minutes"]
                == (timestamp(slot, "end")? - timestamp(slot, "start")?).num_minutes();
        if exact != (action == "book") {
            return Err(bad(
                "Review the requested time, duration, room and provider.",
            ));
        }
        if action == "book" && !current_hold(c, item)?.as_ref().is_some_and(live) {
            return Err(conflict(
                "The requested time expired. Check availability again.",
            ));
        }
        release(c, item, action, note)?;
    } else {
        if !v["hold_action"].is_null() {
            return Err(conflict(
                "Review this inquiry again. The requested time is no longer held.",
            ));
        }
        release(c, item, "register", note)?;
    }
    Ok(())
}
