use super::*;

pub(super) fn unlocked(
    c: &Connection,
    staff: i64,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<()> {
    for p in staff_rows(c, "time_periods", staff)? {
        if matches!(p["status"].as_str(), Some("submitted" | "approved")) && hits(&p, from, to)? {
            return Err(conflict(
                "This period overlaps a submitted or approved time card. Ask an administrator to return or reopen the card first.",
            ));
        }
    }
    Ok(())
}
pub(super) fn editable(c: &Connection, staff: i64, day: NaiveDate) -> ApiResult<()> {
    unlocked(c, staff, day, day)?;
    for p in staff_rows(c, "time_periods", staff)? {
        if p["status"] == "approved"
            && !p["estimate"]["workweek_from"].is_null()
            && (date(&p["estimate"], "workweek_from")?..date(&p, "from")?).contains(&day)
        {
            return Err(conflict(&format!(
                "This day contributes to approved weekly hours. Reopen the card starting {} before changing a shift.",
                text(&p, "from")?
            )));
        }
    }
    Ok(())
}

pub(super) fn snapshot(
    c: &Connection,
    staff: i64,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Value> {
    let mut hours = 0;
    let mut breaks = 0;
    let mut unpaid = 0;
    let mut open = vec![];
    let mut entries = vec![];
    for e in staff_rows(c, "time_entries", staff)? {
        if !in_range(&e, from, to)? || e["status"] == "void" {
            continue;
        }
        if clock::running(&e) {
            open.push(e["id"].clone());
            continue;
        }
        hours += integer(&e, "paid_seconds")?;
        breaks += integer(&e, "break_seconds")?;
        unpaid += integer(&e, "unpaid_seconds")?;
        let mut line = json!({"id":e["id"],"revision":e["revision"],"day":e["day"],"start":e["start"],"end":e["end"],"breaks":e["breaks"],"paid_seconds":e["paid_seconds"]});
        if !e["workplace"].is_null() {
            line["workplace"] = e["workplace"].clone();
        }
        entries.push(line);
    }
    let mut pending = vec![];
    let mut leave = vec![];
    let mut leave_total = 0;
    for l in staff_rows(c, "staff_leave", staff)? {
        if !hits(&l, from, to)? {
            continue;
        }
        if l["status"] == "requested" {
            pending.push(l["id"].clone())
        }
        if l["status"] != "approved" {
            continue;
        }
        let start = from.max(date(&l, "from")?);
        let end = to.min(date(&l, "to")?);
        let seconds = ((end - start).num_days() + 1) * integer(&l, "paid_minutes_per_day")? * 60;
        leave_total += seconds;
        let mut line = json!({"id":l["id"],"revision":l["revision"],"from":start,"to":end,"category":l["category"],"paid_seconds":seconds});
        if !l["workplace"].is_null() {
            line["workplace"] = l["workplace"].clone();
        }
        leave.push(line);
    }
    for r in staff_rows(c, "time_changes", staff)? {
        if r["status"] == "requested"
            && (in_range(&r, from, to)?
                || (!r["proposed"].is_null() && in_range(&r["proposed"], from, to)?))
        {
            pending.push(r["id"].clone());
        }
    }
    Ok(
        json!({"staff_id":staff,"from":from,"to":to,"work_seconds":hours,"paid_leave_seconds":leave_total,
        "paid_seconds":hours+leave_total,"unpaid_seconds":unpaid,"break_seconds":breaks,"open":open,"pending":pending,"entries":entries,"leave":leave}),
    )
}
pub(super) async fn submit(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "staff_id",
            "request_id",
            "from",
            "to",
            "snapshot",
            "pay_period",
            "note",
            "confirm",
        ],
    )?;
    let staff = integer(&v, "staff_id")?;
    owner(staff)?;
    let (from, to) = period(text(&v, "from")?, text(&v, "to")?)?;
    if to > Local::now().date_naive() || v["confirm"] != true {
        return Err(bad("Confirm a period ending today or earlier"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "time_periods", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let name = staff_name(&tx, staff, false)?;
    let pay_period = periods::chosen(&tx, &v)?;
    unlocked(&tx, staff, from, to)?;
    let data = snapshot(&tx, staff, from, to)?;
    if data["open"] != json!([]) || data["pending"] != json!([]) {
        return Err(conflict(
            "Finish open shifts and resolve correction or leave requests first",
        ));
    }
    if data["entries"] == json!([]) && data["leave"] == json!([]) {
        return Err(bad("Choose a period with shifts or approved time off"));
    }
    if data != v["snapshot"] {
        return Err(conflict("The time card changed. Review the latest totals."));
    }
    let out = workflow::create(
        &tx,
        "time_periods",
        json!({"staff_id":staff,"name":name,"from":from,"to":to,"request":v,"snapshot":data,"pay_period":pay_period,
        "status":"submitted","note":optional(&v,"note")?,"events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
fn estimate(v: &Value, summary: &Value) -> ApiResult<Value> {
    let rate = integer(v, "rate_cents")?;
    let hours = integer(summary, "paid_seconds")?;
    let premium = integer(v, "premium_minutes")?;
    let higher = integer(v, "premium_rate_cents")?;
    if !(0..=100_000_000).contains(&rate)
        || !(0..=100_000_000).contains(&higher)
        || !(0..=integer(summary, "work_seconds")? / 60).contains(&premium)
        || (premium > 0 && higher < rate)
    {
        return Err(bad(
            "Check rates and designated premium minutes against the recorded working time",
        ));
    }
    let ordinary = hours - premium * 60;
    let amount = (ordinary * rate + premium * 60 * higher + 1800) / 3600;
    Ok(
        json!({"rate_cents":rate,"premium_rate_cents":higher,"premium_minutes":premium,"ordinary_seconds":ordinary,"estimated_cents":amount}),
    )
}
pub(super) async fn review(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "revision",
            "status",
            "note",
            "rate_cents",
            "premium_minutes",
            "premium_rate_cents",
            "rule_stamp",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, "time_periods", id)?;
    check_revision(&item, &v)?;
    let status = text(&v, "status")?;
    let reason = text(&v, "note")?;
    match (text(&item, "status")?, status) {
        ("submitted", "approved") => {
            if v["confirm"] != true {
                return Err(bad("Check the submitted hours and confirm approval"));
            }
            let live = snapshot(
                &tx,
                integer(&item, "staff_id")?,
                date(&item, "from")?,
                date(&item, "to")?,
            )?;
            if live != item["snapshot"] {
                return Err(conflict("Return this changed time card for review"));
            }
            item["estimate"] = if v.get("rule_stamp").is_some() {
                rules::reviewed(&tx, &item, &v)?
            } else {
                estimate(&v, &live)?
            };
        }
        ("submitted", "returned") | ("approved", "reopened") => {}
        _ => return Err(conflict("Choose a valid time card action")),
    }
    append_event(&tx, "time_periods", &mut item, status, reason)?;
    tx.commit()?;
    Ok(Json(item))
}
