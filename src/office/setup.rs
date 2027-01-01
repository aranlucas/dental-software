//! First-practice setup with a read-only rehearsal. Established practices use
//! the same checklist and retain their individual, versioned settings.
use super::*;
use chrono::{Datelike, Days};
use std::collections::BTreeSet;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/setup.js",
            asset("text/javascript", include_str!("../../static/setup.js")),
        )
        .route(
            "/setup.css",
            asset("text/css", include_str!("../../static/setup.css")),
        )
        .route("/api/office/setup", get(guide))
        .route("/api/office/setup-preview", post(preview))
        .route("/api/office/setup-apply", post(apply))
}
fn admin() -> ApiResult<()> {
    if auth::current_actor().is_some_and(|a| a.role == "admin") {
        Ok(())
    } else {
        Err(ApiError(
            StatusCode::FORBIDDEN,
            "Practice setup requires an administrator".into(),
        ))
    }
}
fn fresh(c: &Connection) -> ApiResult<bool> {
    Ok(!c.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE kind IN ('practice_setups','office_profiles','office_sites','providers','operatories','room_placements','recurring_schedules','schedules','visit_types'))",[],|r|r.get::<_,bool>(0))?)
}
fn requirements(c: &Connection) -> ApiResult<Value> {
    let mut providers = BTreeSet::new();
    let mut rooms = BTreeSet::new();
    let mut booked = vec![];
    for k in ["appointments", "appointment_queue", "procedures", "ledger"] {
        for row in list(c, k)? {
            for key in ["provider", "secondary_provider"] {
                if let Some(n) = row[key].as_str().filter(|s| !s.is_empty()) {
                    providers.insert(n.to_owned());
                }
            }
            if let Some(n) = row["operatory"].as_str().filter(|s| !s.is_empty()) {
                rooms.insert(n.to_owned());
            }
            if k == "appointments" && active(&row) && row["status"] != "completed" {
                booked.push(json!([
                    row["id"],
                    row["provider"],
                    row["secondary_provider"],
                    row["operatory"],
                    row["start"],
                    row["end"]
                ]));
            }
        }
    }
    let today = Local::now().date_naive();
    Ok(
        json!({"providers":providers,"rooms":rooms,"visits":booked.len(),"book_sha256":sha256_bytes(json!(booked).to_string().as_bytes()),"today":today,"through":today.checked_add_days(Days::new(364))}),
    )
}
async fn guide(State(db): State<Db>) -> ApiResult<Json<Value>> {
    admin()?;
    let c = lock(&db)?;
    let empty = fresh(&c)?;
    let today = Local::now().date_naive().to_string();
    let mut counts = json!({});
    for key in [
        "office_profiles",
        "office_sites",
        "providers",
        "operatories",
        "visit_types",
        "form_templates",
        "recare_types",
        "fee_schedules",
        "patients",
        "appointments",
        "progress_templates",
        "reminder_rules",
        "insurance_plans",
    ] {
        let live:i64=c.query_row("SELECT count(*) FROM records WHERE kind=? AND coalesce(json_extract(data,'$.active'),1)=1 AND coalesce(json_extract(data,'$.status'),'active') NOT IN ('cancelled','broken','inactive','archived','deceased')",[key],|r|r.get(0))?;
        counts[key] = json!(live);
    }
    let mut hours = 0;
    for k in ["recurring_schedules", "schedules"] {
        let key = if k == "schedules" { "end" } else { "date_to" };
        hours += list(&c, k)?
            .iter()
            .filter(|row| {
                row["kind"] == "working"
                    && row["status"] == "active"
                    && row[key].as_str().is_some_and(|s| s >= today.as_str())
            })
            .count();
    }
    counts["hours"] = json!(hours);
    for (key, sql) in [
        (
            "procedure_catalog_versions",
            "SELECT count(*) FROM records WHERE id IN (SELECT max(id) FROM records WHERE kind='procedure_catalog_versions' GROUP BY json_extract(data,'$.code')) AND json_extract(data,'$.active')=1",
        ),
        ("staff", "SELECT count(*) FROM staff WHERE active=1"),
        (
            "authenticators",
            "SELECT count(*) FROM staff_factors f JOIN staff s ON s.id=f.staff_id WHERE s.active=1",
        ),
        (
            "trials",
            "SELECT count(*) FROM audit WHERE entity='backup' AND action='trial_passed'",
        ),
    ] {
        counts[key] = json!(c.query_row(sql, [], |r| r.get::<_, i64>(0))?)
    }
    let existing = if empty {
        requirements(&c)?
    } else {
        Value::Null
    };
    let history=list(&c,SETUP)?.pop().map(|v|json!({"created_at":v["created_at"],"by":v["recorded_by"]["name"],"review":v["review"]}));
    Ok(Json(
        json!({"counts":counts,"available":empty,"existing":existing,"last":history}),
    ))
}
fn rows<'a>(v: &'a Value, key: &str, min: usize, max: usize) -> ApiResult<&'a [Value]> {
    v[key]
        .as_array()
        .filter(|a| (min..=max).contains(&a.len()))
        .map(Vec::as_slice)
        .ok_or_else(|| bad(&format!("Enter {min}–{max} {key}")))
}
fn hours(
    r: &Value,
    providers: &BTreeSet<String>,
    rooms: &BTreeSet<String>,
) -> ApiResult<Vec<Value>> {
    if r.is_null() {
        return Ok(vec![]);
    }
    object(
        r,
        &[
            "date_from",
            "date_to",
            "start_time",
            "end_time",
            "weekdays",
            "pause_start",
            "pause_end",
        ],
    )?;
    let from = canonical_day(text(r, "date_from")?)?;
    let through = canonical_day(text(r, "date_to")?)?;
    let days = rows(r, "weekdays", 1, 7)?;
    let mut d = from;
    while d <= through && !days.iter().any(|n| n == d.weekday().number_from_monday()) {
        if (d - from).num_days() >= 7 {
            return Err(bad("Choose a working day inside the date range"));
        }
        d = d.succ_opt().ok_or_else(|| bad("Choose earlier dates"))?;
    }
    if d > through {
        return Err(bad("Choose a date range that contains a selected weekday"));
    }
    let start = text(r, "start_time")?;
    let end = text(r, "end_time")?;
    let a = optional(r, "pause_start")?;
    let b = optional(r, "pause_end")?;
    let windows = if a.is_empty() && b.is_empty() {
        vec![(start, end)]
    } else {
        if !(start < a && a < b && b < end) {
            return Err(bad(
                "Use a complete break between opening and closing, or leave both break fields empty",
            ));
        }
        vec![(start, a), (b, end)]
    };
    let mut rules = vec![];
    for p in providers {
        for room in rooms {
            for (s, e) in &windows {
                rules.push(json!({"provider":p,"operatory":room,"start_time":s,"end_time":e,"date_from":from,"date_to":through,"weekdays":days,"reason":"Initial practice hours"}));
            }
        }
    }
    Ok(rules)
}
fn build(c: &Connection, draft: &Value) -> ApiResult<Value> {
    if !fresh(c)? {
        return Err(conflict(
            "Practice settings already exist. Refresh and use the setup checklist.",
        ));
    }
    object(
        draft,
        &[
            "office",
            "site",
            "code",
            "providers",
            "rooms",
            "hours",
            "visits",
        ],
    )?;
    let current = requirements(c)?;
    let identity = &draft["office"];
    object(
        identity,
        &[
            "name",
            "address",
            "phone",
            "email",
            "hours",
            "directions",
            "footer",
            "show_letterhead",
        ],
    )?;
    let mut site = contact(identity)?;
    site["name"] = json!(short(draft, "site")?);
    site["code"] = json!(short(draft, "code")?);
    site["active"] = json!(true);
    let (_, Json(location)) = save_site(c, site)?;
    let mut practice = identity.clone();
    practice["primary_site_id"] = location["id"].clone();
    let (_, Json(profile)) = save_profile(c, practice)?;
    let mut providers = BTreeSet::new();
    let mut initials = BTreeSet::new();
    for p in rows(draft, "providers", 1, 12)? {
        object(p, &["name", "abbreviation"])?;
        let abbreviation = short(p, "abbreviation")?;
        if abbreviation.chars().count() > 10 || !initials.insert(abbreviation.to_uppercase()) {
            return Err(bad(
                "Use distinct provider abbreviations up to 10 characters",
            ));
        }
        let name = short(p, "name")?;
        insert(
            c,
            "providers",
            json!({"name":name,"abbreviation":abbreviation}),
        )?;
        providers.insert(name.to_owned());
    }
    let mut rooms = BTreeSet::new();
    for r in rows(draft, "rooms", 1, 16)? {
        object(r, &["name", "provider", "is_hygiene"])?;
        let name = short(r, "name")?;
        let provider = optional(r, "provider")?;
        if !provider.is_empty() && !providers.contains(provider) {
            return Err(bad("Choose a current default provider for each room"));
        }
        insert(
            c,
            "operatories",
            json!({"name":name,"provider":provider,"is_hygiene":r["is_hygiene"]}),
        )?;
        let _ = links::save_room(
            c,
            json!({"room":name,"site_id":location["id"],"effective":current["today"],"reason":"Initial practice setup"}),
        )?;
        rooms.insert(name.to_owned());
    }
    for (key, values) in [("providers", &providers), ("rooms", &rooms)] {
        if rows(&current, key, 0, 10000)?
            .iter()
            .any(|n| n.as_str().is_none_or(|s| !values.contains(s)))
        {
            return Err(conflict(
                "Keep every provider and room already in use. Refresh to include newly recorded visits.",
            ));
        }
    }
    if !draft["hours"].is_null() && providers.len() * rooms.len() > 40 {
        return Err(bad(
            "For more than 40 provider and room pairs, set individual hours after setup",
        ));
    }
    let rules = hours(&draft["hours"], &providers, &rooms)?;
    let count = rules.len();
    if count > 0 {
        recurring::initial_hours(c, rules)?;
    }
    let visits = rows(draft, "visits", 0, 16)?;
    for item in visits {
        object(item, &["name", "reason", "minutes", "color", "priority"])?;
        let mut data = item.clone();
        data["active"] = json!(true);
        let _ = save_visit_type(c, data)?;
    }
    Ok(
        json!({"name":profile["name"],"site":location["name"],"code":location["code"],"providers":providers.len(),"rooms":rooms.len(),"hours":count,"visits":visits.len(),"existing_visits":current["visits"],"effective":current["today"],"stamp":sha256_bytes(json!([current,draft]).to_string().as_bytes())}),
    )
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    admin()?;
    object(&v, &["draft"])?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let review = build(&tx, &v["draft"])?;
    tx.rollback()?;
    Ok(Json(review))
}
async fn apply(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    admin()?;
    object(&v, &["draft", "expected", "confirm", "request_id"])?;
    if v["confirm"] != true {
        return Err(bad("Review and confirm the initial practice settings"));
    }
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, SETUP, &v)? {
        return Ok(Json(prior["review"].clone()));
    }
    let review = build(&tx, &v["draft"])?;
    if review != v["expected"] {
        return Err(conflict(
            "The proposed settings, practice date or current bookings changed. Review them again.",
        ));
    }
    workflow::create(&tx, SETUP, json!({"request":v,"review":review}))?;
    tx.commit()?;
    Ok(Json(review))
}
