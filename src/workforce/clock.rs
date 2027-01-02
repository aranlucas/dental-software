use super::*;

pub(super) fn running(e: &Value) -> bool {
    matches!(e["status"].as_str(), Some("working" | "on_break"))
}
fn check_overlap(
    c: &Connection,
    staff: i64,
    ignore: Option<i64>,
    start: Stamp,
    end: Option<Stamp>,
) -> ApiResult<()> {
    for e in staff_rows(c, "time_entries", staff)? {
        if e["status"] == "void" || e["id"].as_i64() == ignore {
            continue;
        }
        if (running(&e) || moment(&e, "end")? > start)
            && (end.is_none() || moment(&e, "start")? < end.unwrap())
        {
            return Err(conflict("There is another time entry during this shift"));
        }
    }
    Ok(())
}
fn totals(entry: &mut Value) -> ApiResult<()> {
    let start = moment(entry, "start")?;
    let end = moment(entry, "end")?;
    if end < start || end - start > Duration::hours(48) {
        return Err(bad(
            "Check the clock times. A shift cannot span more than 48 hours.",
        ));
    }
    let mut prior = start;
    let mut paid = 0;
    let mut unpaid = 0;
    for b in entry["breaks"]
        .as_array()
        .ok_or_else(|| bad("Breaks must be a list"))?
    {
        let a = moment(b, "start")?;
        let z = moment(b, "end")?;
        if a < prior || z < a || z > end {
            return Err(bad("Put non-overlapping breaks in order within this shift"));
        }
        let duration = (z - a).num_seconds();
        if b["paid"] == true {
            paid += duration
        } else {
            unpaid += duration
        }
        prior = z;
    }
    let seconds = (end - start).num_seconds();
    entry["elapsed_seconds"] = json!(seconds);
    entry["break_seconds"] = json!(paid + unpaid);
    entry["paid_break_seconds"] = json!(paid);
    entry["unpaid_seconds"] = json!(unpaid);
    entry["paid_seconds"] = json!(seconds - unpaid);
    Ok(())
}

pub(super) async fn punch(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "action",
            "entry_id",
            "revision",
            "paid",
            "workplace",
            "note",
        ],
    )?;
    let person = actor()?;
    v["staff_id"] = json!(person.id);
    let kind = text(&v, "action")?;
    let note = optional(&v, "note")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "time_punches", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let now = Local::now().fixed_offset();
    let active = staff_rows(&tx, "time_entries", person.id)?
        .into_iter()
        .find(running);
    if kind != "in" && v.get("workplace").is_some() {
        return Err(bad(
            "Choose an office at clock-in. Request a correction to change it.",
        ));
    }
    let row = if kind == "in" {
        let workplace = sites::resolve(&tx, &v)?;
        if active.is_some() || !v["entry_id"].is_null() || !v["revision"].is_null() {
            return Err(conflict(
                "This staff member is already clocked in or the clock changed",
            ));
        }
        cards::editable(&tx, person.id, now.date_naive())?;
        check_overlap(&tx, person.id, None, now, None)?;
        workflow::create(
            &tx,
            "time_entries",
            json!({"staff_id":person.id,"name":person.name,
            "day":now.date_naive(),"workplace":workplace,"start":now,"end":null,"breaks":[],"note":note,"status":"working","events":[]}),
        )?
    } else {
        let mut row = active.ok_or_else(|| conflict("Clock in before changing shift status"))?;
        if row["id"] != v["entry_id"] {
            return Err(conflict(
                "The active shift changed. Refresh before continuing.",
            ));
        }
        check_revision(&row, &v)?;
        cards::editable(&tx, person.id, date(&row, "day")?)?;
        let last = row["breaks"].as_array().and_then(|list| list.last());
        let previous = if let Some(b) = last {
            moment(b, if b["end"].is_null() { "start" } else { "end" })?
        } else {
            moment(&row, "start")?
        };
        if now < previous {
            return Err(conflict("Server time precedes the last punch"));
        }
        let status = match (text(&row, "status")?, kind) {
            ("working", "break") => {
                let paid = v["paid"]
                    .as_bool()
                    .ok_or_else(|| bad("Choose a paid or unpaid break"))?;
                row["breaks"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"start":now,"end":null,"paid":paid}));
                "on_break"
            }
            ("on_break", "resume") => {
                row["breaks"]
                    .as_array_mut()
                    .and_then(|a| a.last_mut())
                    .ok_or_else(|| bad("Open break is missing"))?["end"] = json!(now);
                "working"
            }
            ("working", "out") => {
                row["end"] = json!(now);
                totals(&mut row)?;
                "closed"
            }
            _ => {
                return Err(conflict(
                    "Refresh this shift and complete the current break before clocking out",
                ));
            }
        };
        workflow::transition(
            &tx,
            "time_entries",
            &mut row,
            json!({"status":status,"action":kind,"note":note,"time":now}),
        )?;
        row
    };
    let out = workflow::create(
        &tx,
        "time_punches",
        json!({"request":v,"action":kind,"entry_id":row["id"],"staff_id":person.id,
        "time":now,"status":row["status"],"workplace":row["workplace"],"entry_revision":row["revision"],"note":note,"paid":v["paid"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}

fn proposal(v: &Value) -> ApiResult<Value> {
    let start = local_input(v, "start")?;
    let end = local_input(v, "end")?;
    if end <= start || end > Local::now().fixed_offset() {
        return Err(bad(
            "Corrections must have a positive duration ending no later than now",
        ));
    }
    let mut breaks = vec![];
    for b in v["breaks"]
        .as_array()
        .filter(|a| a.len() <= 50)
        .ok_or_else(|| bad("Include a list of up to 50 breaks"))?
    {
        object(b, &["start", "end", "paid"])?;
        let paid = b["paid"]
            .as_bool()
            .ok_or_else(|| bad("Specify paid or unpaid for each break"))?;
        let a = local_input(b, "start")?;
        let z = local_input(b, "end")?;
        if a >= z {
            return Err(bad("Check break start and finish"));
        }
        breaks.push(json!({"start":a,"end":z,"paid":paid}));
    }
    let mut proposal =
        json!({"day":start.date_naive(),"start":start,"end":end,"breaks":breaks,"status":"closed"});
    totals(&mut proposal)?;
    Ok(proposal)
}

fn check_change(c: &Connection, staff: i64, v: &Value, new: &Value) -> ApiResult<Option<Value>> {
    let old = if v["entry_id"].is_null() {
        if v["kind"] != "add" || !v["revision"].is_null() {
            return Err(bad("Choose an entry to correct or void"));
        }
        None
    } else {
        if v["kind"] == "add" {
            return Err(bad("Use a correction for an existing shift"));
        }
        let entry = record(c, "time_entries", integer(v, "entry_id")?)?;
        if entry["staff_id"] != staff {
            return Err(forbidden());
        }
        check_revision(&entry, v)?;
        if entry["status"] == "void" {
            return Err(conflict("A voided entry cannot be changed"));
        }
        cards::editable(c, staff, date(&entry, "day")?)?;
        Some(entry)
    };
    if v["kind"] != "void" {
        cards::editable(c, staff, date(new, "day")?)?;
        check_overlap(
            c,
            staff,
            v["entry_id"].as_i64(),
            moment(new, "start")?,
            Some(moment(new, "end")?),
        )?;
    }
    Ok(old)
}

pub(super) async fn propose(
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
            "entry_id",
            "revision",
            "kind",
            "start",
            "end",
            "breaks",
            "workplace",
            "reason",
        ],
    )?;
    let staff = integer(&v, "staff_id")?;
    owner(staff)?;
    if !matches!(v["kind"].as_str(), Some("correct" | "add" | "void")) {
        return Err(bad("Choose a clock correction type"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "time_changes", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let name = staff_name(&tx, staff, false)?;
    let mut new = if v["kind"] == "void" {
        if v.get("workplace").is_some() {
            return Err(bad("A void cannot change the office."));
        }
        Value::Null
    } else {
        proposal(&v)?
    };
    let existing = check_change(&tx, staff, &v, &new)?;
    if !new.is_null() {
        new["workplace"] = if v.get("workplace").is_some() {
            sites::resolve(&tx, &v)?
        } else {
            existing
                .as_ref()
                .map(|e| e["workplace"].clone())
                .unwrap_or_default()
        };
    }
    let day = if let Some(r) = &existing {
        date(r, "day")?
    } else {
        date(&new, "day")?
    };
    if existing.is_some()
        && staff_rows(&tx, "time_changes", staff)?
            .iter()
            .any(|r| r["entry_id"] == v["entry_id"] && r["status"] == "requested")
    {
        return Err(conflict("Review the outstanding correction first"));
    }
    let prior=existing.map(|r|json!({"start":r["start"],"end":r["end"],"breaks":r["breaks"],"paid_seconds":r["paid_seconds"],"workplace":r["workplace"],"day":r["day"],"status":r["status"]}));
    let item = workflow::create(
        &tx,
        "time_changes",
        json!({"request":v,"staff_id":staff,"name":name,"day":day,"kind":v["kind"],
        "entry_id":v["entry_id"],"reason":text(&v,"reason")?,"prior":prior,"proposed":new,"status":"requested","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(super) async fn review(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "status", "note"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut change = record(&tx, "time_changes", id)?;
    check_revision(&change, &v)?;
    if change["status"] != "requested" {
        return Err(conflict("This correction was already resolved"));
    }
    let status = text(&v, "status")?;
    let note = text(&v, "note")?;
    let staff = integer(&change, "staff_id")?;
    if status == "approved" {
        let q = &change["request"];
        let new = &change["proposed"];
        let old = check_change(&tx, staff, q, new)?;
        if !q["workplace"].is_null() && sites::resolve(&tx, q)? != new["workplace"] {
            return Err(conflict("The office changed. Review the correction again."));
        }
        let updated = if let Some(mut row) = old {
            let status = if q["kind"] == "void" {
                "void"
            } else {
                for (key, value) in new.as_object().unwrap() {
                    row[key] = value.clone()
                }
                "closed"
            };
            workflow::transition(
                &tx,
                "time_entries",
                &mut row,
                json!({"status":status,"change_id":id,"note":note}),
            )?;
            row
        } else {
            let mut row = new.clone();
            row["staff_id"] = json!(staff);
            row["name"] = change["name"].clone();
            row["change_id"] = json!(id);
            row["note"] = change["reason"].clone();
            row["events"] = json!([]);
            workflow::create(&tx, "time_entries", row)?
        };
        change["result_entry_id"] = updated["id"].clone();
    } else if status != "declined" {
        return Err(bad("Approve or decline this correction"));
    }
    append_event(&tx, "time_changes", &mut change, status, note)?;
    tx.commit()?;
    Ok(Json(change))
}
