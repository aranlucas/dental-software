use super::*;
use std::collections::BTreeMap;

pub(crate) fn visit_site(c: &Connection, visit: &Value) -> ApiResult<Option<Value>> {
    let room = text(visit, "operatory")?;
    let day = timestamp(visit, "start")?.date();
    let rows = list(c, "room_placements")?;
    let linked = placement(&rows, room, day)?;
    linked
        .and_then(|p| p["site_id"].as_i64())
        .map(|id| record(c, "office_sites", id))
        .transpose()
}
pub(crate) fn placement<'a>(
    rows: &'a [Value],
    room: &str,
    day: NaiveDate,
) -> ApiResult<Option<&'a Value>> {
    for r in rows.iter().rev().filter(|p| p["room"] == room) {
        if date(r, "effective")? <= day {
            return Ok(Some(r));
        }
    }
    Ok(None)
}
pub(crate) fn public_site(c: &Connection, v: &Value) -> ApiResult<Value> {
    Ok(match visit_site(c, v)? {
        Some(site) => contact(&site)?,
        None => Value::Null,
    })
}
pub(crate) fn tag(site: &Value, basis: &str) -> Value {
    json!({"id":site["id"],"code":site["code"],"name":site["name"],"basis":basis})
}

/// New ledger rows only. Refunds inherit the original payment's location.
/// Payer receipts spanning different sites remain unassigned.
pub(crate) fn tag_ledger(c: &Connection, v: &mut Value) -> ApiResult<()> {
    if v.get("service_location").is_some() {
        return Ok(());
    }
    if let Some(id) = v["refund_payment_id"].as_i64() {
        let line = record(c, "ledger", id)?;
        if let Some(location) = line.get("service_location") {
            v["service_location"] = location.clone();
        }
        return Ok(());
    }
    if let Some(id) = v["claim_id"].as_i64() {
        let claim = record(c, "claims", id)?;
        let mut found = None;
        for line in claim["lines"].as_array().into_iter().flatten() {
            let Some(pid) = line["procedure_id"].as_i64() else {
                return Ok(());
            };
            let service = record(c, "procedures", pid)?;
            let Some(site) = service.get("service_location") else {
                return Ok(());
            };
            if found
                .as_ref()
                .is_some_and(|existing: &Value| existing["id"] != site["id"])
            {
                return Ok(());
            }
            found = Some(site.clone());
        }
        if let Some(site) = found {
            v["service_location"] = tag(&site, "claim");
        }
        return Ok(());
    }
    if let Some(site) = home_tag(c, &v["patient_id"], date(v, "service_date")?)? {
        v["service_location"] = site;
    }
    Ok(())
}

pub(crate) fn home_tag(c: &Connection, pid: &Value, day: NaiveDate) -> ApiResult<Option<Value>> {
    for link in list(c, "patient_sites")?
        .into_iter()
        .rev()
        .filter(|l| &l["patient_id"] == pid)
    {
        if date(&link, "effective")? <= day {
            if let Some(id) = link["site_id"].as_i64() {
                return Ok(Some(tag(&record(c, "office_sites", id)?, "home")));
            }
            break;
        }
    }
    Ok(None)
}
pub(super) fn can_close(c: &Connection, id: i64) -> ApiResult<()> {
    supplies::sites::can_close(c, id)?;
    if list(c, "office_profiles")?
        .last()
        .is_some_and(|p| p["primary_site_id"] == id)
    {
        return Err(conflict("Change the practice's primary location first"));
    }
    let mut homes = BTreeMap::new();
    for row in list(c, "patient_sites")? {
        homes.insert(integer(&row, "patient_id")?, row["site_id"].clone());
    }
    if homes.values().any(|site| *site == id) {
        return Err(conflict(
            "Move patients whose home office is this location first",
        ));
    }
    let today = Local::now().date_naive();
    let mut current = BTreeMap::new();
    for row in list(c, "room_placements")? {
        if date(&row, "effective")? <= today {
            current.insert(text(&row, "room")?.to_owned(), row["site_id"].clone());
        } else if row["site_id"] == id {
            return Err(conflict("This location has a scheduled room assignment"));
        }
    }
    if current.values().any(|site| *site == id) {
        return Err(conflict(
            "Move active rooms before deactivating this location",
        ));
    }
    Ok(())
}

pub(super) async fn room(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let out = save_room(&tx, v)?;
    tx.commit()?;
    Ok(out)
}
pub(super) fn save_room(tx: &Connection, v: Value) -> Created {
    object(&v, &["room", "site_id", "last_id", "effective", "reason"])?;
    let room = text(&v, "room")?;
    let day = canonical_day(text(&v, "effective")?)?;
    let visits = list(tx, "appointments")?;
    if !list(tx, "operatories")?.iter().any(|r| r["name"] == room)
        && !visits.iter().any(|a| a["operatory"] == room)
    {
        return Err(bad("Choose a room from setup or the schedule"));
    }
    for slot in openings::reservations(tx)? {
        if slot["operatory"] == room && timestamp(&slot, "start")?.date() >= day {
            return Err(conflict(
                "Release the held time before changing this room’s location.",
            ));
        }
    }
    let history = list(tx, "room_placements")?;
    let prior = history.iter().rfind(|p| p["room"] == room);
    latest(prior, &v)?;
    if prior.map(|p| &p["site_id"]).unwrap_or(&Value::Null) == &v["site_id"] {
        return Err(bad("Choose a different room location"));
    }
    if let Some(last) = prior {
        if day < date(last, "effective")? || day < Local::now().date_naive() {
            return Err(conflict(
                "Choose a date on or after the latest room assignment and today",
            ));
        }
        // A move must not silently send a booked patient to a different office.
        for a in visits
            .iter()
            .filter(|a| a["operatory"] == room && active(a))
        {
            if timestamp(a, "start")?.date() >= day {
                return Err(conflict(&format!(
                    "Visit #{} already uses this room. Move the visit or choose a later effective date.",
                    integer(a, "id")?
                )));
            }
        }
    }
    let name = if !v["site_id"].is_null() {
        active_site(tx, integer(&v, "site_id")?)?["name"].clone()
    } else {
        Value::Null
    };
    let placed = workflow::create(
        tx,
        "room_placements",
        json!({"room":room,"site_id":v["site_id"],"site_name":name,"effective":day,
         "previous_id":v["last_id"],"reason":text(&v,"reason")?}),
    )?;
    scheduling::travel::check_placement(tx)?;
    scheduling::closures::check_room(tx, &placed)?;
    scheduling::locations::protect(tx, &history, &placed)?;
    Ok((StatusCode::CREATED, Json(placed)))
}
pub(super) async fn home(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["patient_id", "site_id", "last_id", "note"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let next = save_home(&tx, &v)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(next)))
}
pub(super) fn save_home(tx: &Connection, v: &Value) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    record(tx, "patients", pid)?;
    let history = patient_records(tx, "patient_sites", pid)?;
    let prior = history.iter().rfind(|h| h["patient_id"] == pid);
    latest(prior, v)?;
    if prior.map(|p| &p["site_id"]).unwrap_or(&Value::Null) == &v["site_id"] {
        return Err(bad("Choose a different home office"));
    }
    let site = if !v["site_id"].is_null() {
        active_site(tx, integer(v, "site_id")?)?["name"].clone()
    } else {
        Value::Null
    };
    let next = workflow::create(
        tx,
        "patient_sites",
        json!({"patient_id":pid,"site_id":v["site_id"],"site_name":site,
        "effective":Local::now().date_naive(),"previous_id":v["last_id"],"note":optional(v,"note")?}),
    )?;
    Ok(next)
}
