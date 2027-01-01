//! Explicit, short-lived patient access to a staff-reviewed set of times.
//! The portal can only consume one offered slot or a permitted cancellation.
//! All writes go through the same appointment conflict checks as staff edits.
use super::*;
use chrono::{Datelike, Duration, NaiveTime};
use std::collections::BTreeSet;
use workflow::{object, on_patient};

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/booking.js",
            asset("text/javascript", include_str!("../static/booking.js")),
        )
        .route(
            "/booking.css",
            asset("text/css", include_str!("../static/booking.css")),
        )
        .route("/api/booking/preview", post(preview))
}
fn current_visit(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let mut a = on_patient(c, pid, "appointments", id)?;
    defaults("appointments", &mut a);
    if a["status"] != "scheduled" || !a["arrived_at"].is_null() || !a["seated_at"].is_null() {
        return Err(conflict(
            "Choose a scheduled appointment that has not started",
        ));
    }
    Ok(a)
}
fn recall(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let mut r = on_patient(c, pid, "recalls", id)?;
    recalls::defaults(&mut r);
    if r["status"] != "due" {
        return Err(conflict("This recall is no longer available"));
    }
    recalls::validate(c, &r, id)?;
    Ok(r)
}
fn local_time(v: &Value, k: &str) -> ApiResult<NaiveTime> {
    NaiveTime::parse_from_str(text(v, k)?, "%H:%M")
        .map_err(|_| bad("Choose a time in hours and minutes"))
}
fn public(c: &Connection, a: &Value) -> ApiResult<Value> {
    Ok(
        json!({"start":a["start"],"end":a["end"],"provider":a["provider"],"location":office::public_site(c,a)?}),
    )
}
struct Proposal {
    summary: Value,
    source: Value,
    slots: Vec<Value>,
}
fn try_slot(c: &Connection, a: &Value) -> ApiResult<bool> {
    match validate(c, "appointments", a, a["id"].as_i64().unwrap_or(0)) {
        Ok(()) => Ok(true),
        Err(e) if e.0.is_client_error() => Ok(false),
        Err(e) => Err(e),
    }
}
fn propose(c: &Connection, pid: i64, plan: &Value) -> ApiResult<Proposal> {
    object(
        plan,
        &[
            "mode",
            "source_id",
            "from",
            "through",
            "daily_start",
            "daily_end",
            "provider",
            "operatory",
            "duration",
            "step",
            "lead_hours",
            "cancel",
            "label",
            "weekdays",
        ],
    )?;
    let p = record(c, "patients", pid)?;
    if !matches!(p["status"].as_str(), None | Some("active" | "prospective")) {
        return Err(conflict("Choose an active patient"));
    }
    choice(plan, "mode", &["new", "recall", "move", "cancel"])?;
    let mode = text(plan, "mode")?;
    let changes = matches!(mode, "move" | "cancel");
    let mut source = Value::Null;
    let now = Local::now().naive_local();
    let notice = integer(plan, "lead_hours")?;
    if !(0..=720).contains(&notice) {
        return Err(bad("Choose a notice period of 0–720 hours"));
    }
    let cutoff = now + Duration::hours(notice);
    let cancel = plan["cancel"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether cancellation is allowed"))?;
    if (!changes && cancel) || (mode == "cancel" && !cancel) {
        return Err(bad(
            "Cancellation requires an existing visit and explicit permission",
        ));
    }
    let label = text(plan, "label")?;
    if label.chars().count() > 120 {
        return Err(bad("Shorten the patient-facing visit label"));
    }
    let mut base =
        json!({"patient_id":pid,"reason":label,"time_locked":true,"confirmation":"confirmed"});
    let mut current = Value::Null;
    if changes {
        source = current_visit(c, pid, integer(plan, "source_id")?)?;
        if timestamp(&source, "start")? <= cutoff {
            return Err(conflict("This visit falls inside the notice period"));
        }
        base = source.clone();
        current = public(c, &source)?;
    } else if mode == "recall" {
        source = recall(c, pid, integer(plan, "source_id")?)?;
        base["recall_id"] = source["id"].clone();
        base["procedure_ids"] = source["procedure_ids"].clone();
    } else if !plan["source_id"].is_null() {
        return Err(bad("Choose a new visit or a matching recall"));
    }
    let mut summary = json!({"patient_id":pid,"name":p["name"],"mode":mode,"source_id":source["id"],"revision":source["revision"],
  "current":current,"label":label,"due_date":source["due_date"],"lead_hours":notice,"cancel":cancel,
  "visit":if changes{auth::visible_snapshot(&source)}else{Value::Null},"slots":[]});
    let mut slots = vec![];
    if mode != "cancel" {
        let first = canonical_day(text(plan, "from")?)?;
        let last = canonical_day(text(plan, "through")?)?;
        let open = local_time(plan, "daily_start")?;
        let close = local_time(plan, "daily_end")?;
        let step = integer(plan, "step")?;
        let length = integer(plan, "duration")?;
        if !(15..=180).contains(&length)
            || length % 5 != 0
            || ![15, 20, 30, 45, 60].contains(&step)
            || first < now.date()
            || last < first
            || (last - first).num_days() > 13
            || last > now.date() + Duration::days(365)
            || (close - open) < Duration::minutes(length)
        {
            return Err(bad(
                "Choose 1–14 future days within a year, valid daily hours and a 15–180 minute visit",
            ));
        }
        if changes {
            if timestamp(&source, "end")? - timestamp(&source, "start")?
                != Duration::minutes(length)
                || plan["provider"] != source["provider"]
                || plan["operatory"] != source["operatory"]
            {
                return Err(conflict(
                    "Retain the existing appointment's resources and duration when moving it",
                ));
            }
        } else {
            base["provider"] = json!(text(plan, "provider")?);
            base["operatory"] = json!(text(plan, "operatory")?);
        }
        if mode == "recall"
            && (first < date(&source, "due_date")?
                || source["recare"]["duration_minutes"]
                    .as_i64()
                    .is_some_and(|m| m != length))
        {
            return Err(conflict(
                "Use the saved recall length and begin on or after the due date",
            ));
        }
        let days = plan["weekdays"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 7)
            .ok_or_else(|| bad("Select at least one weekday"))?;
        let mut weekdays = BTreeSet::new();
        for d in days {
            let n = d
                .as_u64()
                .filter(|n| *n < 7)
                .ok_or_else(|| bad("Invalid weekday"))?;
            if !weekdays.insert(n) {
                return Err(bad("Choose each weekday only once"));
            }
        }
        scheduling::catalog(c, "providers", text(&base, "provider")?)?;
        scheduling::catalog(c, "operatories", text(&base, "operatory")?)?;
        defaults("appointments", &mut base);
        let mut offered = vec![];
        // Round-robin across dates so a busy first day cannot eclipse later days.
        let mut minute = 0;
        'slots: while (close - open).num_minutes() >= minute + length {
            for n in 0..=(last - first).num_days() {
                let day = first + Duration::days(n);
                if !weekdays.contains(&(day.weekday().num_days_from_sunday() as u64)) {
                    continue;
                }
                let start = day.and_time(open) + Duration::minutes(minute);
                if start <= cutoff {
                    continue;
                }
                let end = start + Duration::minutes(length);
                let mut a = base.clone();
                a["start"] = json!(start.format("%Y-%m-%dT%H:%M").to_string());
                a["end"] = json!(end.format("%Y-%m-%dT%H:%M").to_string());
                if a["start"] == source["start"] || !try_slot(c, &a)? {
                    continue;
                }
                offered.push((public(c, &a)?, a));
                if offered.len() == 84 {
                    break 'slots;
                }
            }
            minute += step;
        }
        offered.sort_by(|(a, _), (b, _)| a["start"].as_str().cmp(&b["start"].as_str()));
        let mut times = vec![];
        for (slot, visit) in offered {
            slots.push(visit);
            times.push(slot)
        }
        summary["slots"] = json!(times);
    }
    Ok(Proposal {
        summary,
        source,
        slots,
    })
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "plan"])?;
    let c = lock(&db)?;
    let proposal = propose(&c, integer(&v, "patient_id")?, &v["plan"])?;
    Ok(Json(proposal.summary))
}
pub(super) fn release(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    object(v, &["plan", "expected", "selected", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Review and confirm the patient choices"));
    }
    let proposed = propose(c, pid, &v["plan"])?;
    let summary = proposed.summary;
    if summary != v["expected"] {
        return Err(conflict(
            "The visit, recall or openings changed. Preview again.",
        ));
    }
    let cancellation = summary["mode"] == "cancel";
    let selected = v["selected"]
        .as_array()
        .filter(|a| a.is_empty() == cancellation && a.len() <= 36)
        .ok_or_else(|| bad("Select 1–36 openings, or none for cancellation only"))?;
    let mut indices = BTreeSet::new();
    let mut slots = vec![];
    for entry in selected {
        let index = entry
            .as_u64()
            .filter(|i| *i < proposed.slots.len() as u64)
            .ok_or_else(|| bad("Select from the available openings"))? as usize;
        if !indices.insert(index) {
            return Err(bad("Select each time only once"));
        }
        slots.push(json!({"appointment":proposed.slots[index],"public":summary["slots"][index]}));
    }
    Ok(
        json!({"mode":summary["mode"],"current":summary["current"],"source":proposed.source,"label":summary["label"],
 "lead_hours":summary["lead_hours"],"cancel":summary["cancel"],"due_date":summary["due_date"],"slots":slots}),
    )
}
fn check(c: &Connection, pid: i64, scope: &Value, cutoff: NaiveDateTime) -> ApiResult<()> {
    let source = &scope["source"];
    match text(scope, "mode")? {
        "recall" => {
            let actual = recall(c, pid, integer(source, "id")?)?;
            if &actual != source {
                return Err(conflict("Your recall changed. Please contact the office."));
            }
        }
        "move" | "cancel" => {
            let actual = current_visit(c, pid, integer(source, "id")?)?;
            if &actual != source
                || timestamp(source, "start")? <= cutoff
                || public(c, &actual)? != scope["current"]
            {
                return Err(conflict(
                    "Your visit details or notice period changed. Please contact the office.",
                ));
            }
        }
        "new" => {}
        _ => return Err(conflict("Request a new booking pass")),
    }
    Ok(())
}
fn available(c: &Connection, slot: &Value, cutoff: NaiveDateTime) -> ApiResult<bool> {
    let a = &slot["appointment"];
    Ok(timestamp(a, "start")? > cutoff && public(c, a)? == slot["public"] && try_slot(c, a)?)
}
fn boundary(scope: &Value) -> ApiResult<NaiveDateTime> {
    Ok(Local::now().naive_local() + Duration::hours(integer(scope, "lead_hours")?))
}
pub(super) fn patient_view(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    if scope.is_null() {
        return Ok(Value::Null);
    }
    let cutoff = boundary(scope)?;
    match check(c, pid, scope, cutoff) {
        Err(e) if e.0.is_client_error() => return Ok(json!({"unavailable":true})),
        Err(e) => return Err(e),
        Ok(()) => {}
    }
    let mut slots = vec![];
    for (index, item) in scope["slots"].as_array().into_iter().flatten().enumerate() {
        if available(c, item, cutoff)? {
            let mut slot = item["public"].clone();
            slot["index"] = json!(index);
            slots.push(slot);
        }
    }
    Ok(
        json!({"mode":scope["mode"],"current":scope["current"],"cancel":scope["cancel"],"lead_hours":scope["lead_hours"],"due_date":scope["due_date"],"label":scope["label"],"slots":slots}),
    )
}

pub(super) fn respond(c: &Connection, pid: i64, scope: &Value, v: &Value) -> ApiResult<()> {
    if scope.is_null() {
        return Err(conflict("No active booking invitation"));
    }
    object(v, &["action", "choice", "index", "start", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm your visit choice"));
    }
    let cutoff = boundary(scope)?;
    check(c, pid, scope, cutoff)?;
    let src = &scope["source"];
    let cancel = text(v, "choice")? == "cancel";
    let mode = text(scope, "mode")?;
    let (subject, message, visit) = if cancel {
        if scope["cancel"] != true
            || !matches!(mode, "move" | "cancel")
            || v["start"] != src["start"]
            || !v["index"].is_null()
        {
            return Err(conflict("Cancellation was not offered for this visit"));
        }
        let id = integer(src, "id")?;
        let visit = apply_change(
            c,
            "appointments",
            id,
            json!({"expected_appointment":auth::visible_snapshot(src),"status":"cancelled"}),
        )?;
        (
            "Appointment cancelled",
            format!(
                "Cancelled the appointment on {}.",
                text(src, "start")?.replace('T', " ")
            ),
            visit,
        )
    } else {
        if mode == "cancel" || v["choice"] != mode {
            return Err(conflict("Choose an offered appointment option"));
        }
        let index = usize::try_from(integer(v, "index")?).map_err(|_| bad("Choose an opening"))?;
        let slot = scope["slots"]
            .get(index)
            .filter(|s| s["public"]["start"] == v["start"])
            .ok_or_else(|| conflict("Choose an available opening"))?;
        if !available(c, slot, cutoff)? {
            return Err(conflict(
                "That time was taken or changed. Refresh and choose another time.",
            ));
        }
        let a = &slot["appointment"];
        if a["patient_id"] != pid {
            return Err(conflict("Request a new booking pass"));
        }
        let start = text(a, "start")?.replace('T', " ");
        if mode == "move" {
            let id = integer(src, "id")?;
            let mut visit = apply_change(
                c,
                "appointments",
                id,
                json!({"expected_appointment":auth::visible_snapshot(src),"start":a["start"],"end":a["end"]}),
            )?;
            let prior = visit["confirmation"].clone();
            visit["confirmation"] = json!("confirmed");
            confirmations::record_change(
                c,
                &mut visit,
                &prior,
                "portal",
                "Moved and confirmed in the portal",
            )?;
            save(c, "appointments", id, &visit)?;
            (
                "Appointment moved",
                format!(
                    "Moved the appointment from {} to {start}.",
                    text(src, "start")?.replace('T', " ")
                ),
                visit,
            )
        } else {
            let mut draft = a.clone();
            procedure_timing::validate_save(c, &mut draft, None)?;
            let visit = insert(c, "appointments", draft)?;
            if mode == "recall" {
                recalls::attach(c, src.clone(), &visit)?;
            }
            (
                "Appointment booked",
                format!("Booked and confirmed an appointment on {start}."),
                visit,
            )
        }
    };
    audit(
        c,
        if cancel {
            "portal_cancellation"
        } else if mode == "move" {
            "portal_move"
        } else {
            "portal_booking"
        },
        "appointments",
        integer(&visit, "id")?,
    )?;
    portal::receive_message(
        c,
        pid,
        &json!({"action":"message","subject":subject,"body":message}),
    )
}
