//! Visiting providers can cover more than one chair in one office. Use
//! dated assignments so a working window in a different known location
//! does not accidentally grant coverage. A room without an assigned office
//! keeps its original practice-wide behavior during partial setup.
use super::*;

pub(super) fn same_office(
    links: &[Value],
    left: &str,
    right: &str,
    day: NaiveDate,
) -> ApiResult<bool> {
    if links.is_empty() || left == right {
        return Ok(true);
    }
    let a = office::placement(links, left, day)?.and_then(|r| r["site_id"].as_i64());
    let b = office::placement(links, right, day)?.and_then(|r| r["site_id"].as_i64());
    Ok(a.is_none() || b.is_none() || a == b)
}

// Use the occupied day for hours crossing midnight. Changes to a room
// assignment can take effect between the two halves of an overnight shift.
pub(super) fn add_working(
    working: &mut Vec<(NaiveDateTime, NaiveDateTime)>,
    v: &Value,
    s: &Value,
    a: NaiveDateTime,
    b: NaiveDateTime,
    links: &[Value],
) -> ApiResult<()> {
    if links.is_empty() || v["operatory"] == s["operatory"] {
        working.push((a, b));
        return Ok(());
    }
    let mut left = a.max(timestamp(v, "start")?);
    let stop = b.min(timestamp(v, "end")?);
    while left < stop {
        let end = left
            .date()
            .succ_opt()
            .map(|n| n.and_time(NaiveTime::MIN))
            .unwrap_or(stop)
            .min(stop);
        if same_office(
            links,
            text(v, "operatory")?,
            text(s, "operatory")?,
            left.date(),
        )? {
            working.push((left, end));
        }
        left = end;
    }
    Ok(())
}

pub(crate) fn protect(c: &Connection, before: &[Value], saved: &Value) -> ApiResult<()> {
    let mut after = before.to_vec();
    after.push(saved.clone());
    let first = date(saved, "effective")?;
    let dated = list(c, "schedules")?;
    let recurring = list(c, "recurring_schedules")?;
    let now = Local::now().naive_local();
    for a in list(c, "appointments")?
        .into_iter()
        .chain(openings::reservations(c)?)
    {
        if !active(&a) || a["status"] == "completed" || visiting_provider(&a).is_none() {
            continue;
        }
        let end = timestamp(&a, "end")?;
        if end <= now || end.date() < first {
            continue;
        }
        let start = timestamp(&a, "start")?;
        let windows = relevant_windows(&a, &dated, &recurring, start.date(), end.date())?;
        if secondary_coverage(&a, &windows, before)?.0
            && !secondary_coverage(&a, &windows, &after)?.0
        {
            return Err(conflict(
                "Moving this room would leave a visiting provider without working hours at the booked office. Check visits and active holds first.",
            ));
        }
    }
    Ok(())
}
