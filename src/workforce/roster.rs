use super::*;

fn realtime(t: NaiveDateTime) -> ApiResult<Stamp> {
    Local
        .from_local_datetime(&t)
        .single()
        .map(|d| d.fixed_offset())
        .ok_or_else(|| bad("A shift falls in an ambiguous local clock change"))
}
fn last_day(t: Stamp) -> ApiResult<NaiveDate> {
    t.checked_sub_signed(Duration::seconds(1))
        .map(|s| s.date_naive())
        .ok_or_else(|| bad("Shift end is outside the supported range"))
}
pub(super) async fn schedule(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "staff_id",
            "start",
            "end",
            "job",
            "location",
            "workplace",
            "repeats",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "shift_series", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let staff = integer(&v, "staff_id")?;
    let name = staff_name(&tx, staff, true)?;
    let first = timestamp(&v, "start")?;
    let last = timestamp(&v, "end")?;
    let job = text(&v, "job")?;
    let location = text(&v, "location")?;
    let workplace = sites::resolve(&tx, &v)?;
    let repeats = integer(&v, "repeats")?;
    if !(1..=26).contains(&repeats)
        || job.len() > 120
        || location.len() > 120
        || last <= first
        || last - first > Duration::hours(24)
    {
        return Err(bad(
            "Choose a shift of up to 24 hours repeated 1–26 weeks, with a short role and location",
        ));
    }
    let shifts = staff_rows(&tx, "staff_shifts", staff)?;
    let leave = staff_rows(&tx, "staff_leave", staff)?;
    let mut ids = vec![];
    for i in 0..repeats {
        let offset = Duration::weeks(i);
        let add = |t: NaiveDateTime| {
            t.checked_add_signed(offset)
                .ok_or_else(|| bad("Unsupported shift date"))
                .and_then(realtime)
        };
        let a = add(first)?;
        let b = add(last)?;
        let day = a.date_naive();
        for prior in shifts.iter().filter(|s| s["status"] == "scheduled") {
            if moment(prior, "start")? < b && moment(prior, "end")? > a {
                return Err(conflict(&format!("Another shift overlaps on {day}")));
            }
        }
        for prior in leave.iter().filter(|l| l["status"] == "approved") {
            if hits(prior, day, last_day(b)?)? {
                return Err(conflict(&format!("Approved leave overlaps on {day}")));
            }
        }
        let scheduled = workflow::create(
            &tx,
            "staff_shifts",
            json!({"staff_id":staff,"name":name,
            "job":job,"location":location,"workplace":workplace,"start":a,"end":b,"day":day,"duration_seconds":(b-a).num_seconds(),
            "status":"scheduled","events":[],"series_key":v["request_id"]}),
        )?;
        ids.push(scheduled["id"].clone());
    }
    let out = workflow::create(
        &tx,
        "shift_series",
        json!({"staff_id":staff,"request":v,"shift_ids":ids}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
pub(super) async fn cancel(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "reason", "remaining"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let current = record(&tx, "staff_shifts", id)?;
    check_revision(&current, &v)?;
    if current["status"] != "scheduled" {
        return Err(conflict("This shift is no longer scheduled"));
    }
    let remaining = v["remaining"]
        .as_bool()
        .ok_or_else(|| bad("Choose single shift or remaining series"))?;
    let start = moment(&current, "start")?;
    let mut affected = vec![];
    for mut row in staff_rows(&tx, "staff_shifts", integer(&current, "staff_id")?)? {
        if row["id"] == id
            || (remaining
                && row["series_key"] == current["series_key"]
                && row["status"] == "scheduled"
                && moment(&row, "start")? >= start)
        {
            append_event(
                &tx,
                "staff_shifts",
                &mut row,
                "cancelled",
                text(&v, "reason")?,
            )?;
            affected.push(row["id"].clone());
        }
    }
    tx.commit()?;
    Ok(Json(json!({"cancelled":affected})))
}
pub(super) async fn leave(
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
            "reason",
            "category",
            "paid_minutes_per_day",
            "workplace",
        ],
    )?;
    let staff = integer(&v, "staff_id")?;
    owner(staff)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "staff_leave", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let name = staff_name(&tx, staff, true)?;
    let (from, to) = period(text(&v, "from")?, text(&v, "to")?)?;
    let workplace = sites::resolve(&tx, &v)?;
    let minutes = integer(&v, "paid_minutes_per_day")?;
    if !(0..=1440).contains(&minutes) {
        return Err(bad("Use 0–1440 minutes per selected day"));
    }
    choice(
        &v,
        "category",
        &[
            "vacation", "personal", "sick", "holiday", "training", "other",
        ],
    )?;
    cards::unlocked(&tx, staff, from, to)?;
    for existing in staff_rows(&tx, "staff_leave", staff)?
        .iter()
        .filter(|l| matches!(l["status"].as_str(), Some("approved" | "requested")))
    {
        if hits(existing, from, to)? {
            return Err(conflict(
                "Time off is already requested or approved on one or more of these days",
            ));
        }
    }
    let item = workflow::create(
        &tx,
        "staff_leave",
        json!({"staff_id":staff,"name":name,"request":v,"from":from,"to":to,"workplace":workplace,
       "category":text(&v,"category")?,"reason":text(&v,"reason")?,"paid_minutes_per_day":minutes,"status":"requested","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
pub(super) async fn decide(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "status", "note"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, "staff_leave", id)?;
    check_revision(&item, &v)?;
    let staff = integer(&item, "staff_id")?;
    let from = date(&item, "from")?;
    let to = date(&item, "to")?;
    let target = text(&v, "status")?;
    match (text(&item, "status")?, target) {
        ("requested", "approved") => {
            sites::resolve(&tx, &item["request"])?;
            cards::unlocked(&tx, staff, from, to)?;
            for s in staff_rows(&tx, "staff_shifts", staff)?
                .iter()
                .filter(|s| s["status"] == "scheduled")
            {
                if date(s, "day")? <= to && last_day(moment(s, "end")?)? >= from {
                    return Err(conflict(
                        "Reschedule the conflicting staff shifts before approving leave",
                    ));
                }
            }
        }
        ("approved", "cancelled") => cards::unlocked(&tx, staff, from, to)?,
        ("requested", "declined") => {}
        _ => {
            return Err(conflict(
                "This time off request can no longer move to that status",
            ));
        }
    }
    append_event(&tx, "staff_leave", &mut item, target, text(&v, "note")?)?;
    tx.commit()?;
    Ok(Json(item))
}
pub(super) async fn withdraw(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["kind", "id", "revision", "note"])?;
    let kind = match text(&v, "kind")? {
        "leave" => "staff_leave",
        "change" => "time_changes",
        _ => return Err(bad("Select a leave or correction request")),
    };
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut row = record(&tx, kind, integer(&v, "id")?)?;
    if row["staff_id"] != actor()?.id {
        return Err(forbidden());
    }
    check_revision(&row, &v)?;
    if row["status"] != "requested" {
        return Err(conflict("Only pending requests may be withdrawn"));
    }
    append_event(&tx, kind, &mut row, "withdrawn", text(&v, "note")?)?;
    tx.commit()?;
    Ok(Json(row))
}
