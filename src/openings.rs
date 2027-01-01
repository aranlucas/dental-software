//! Match realistic chair openings to queued visits and earlier appointment requests.
//! A held slot blocks the same resources as the proposed visit until released,
//! accepted or expired. Only the acceptance transaction changes a patient visit.
use super::*;
use chrono::{Datelike, Duration, NaiveTime};
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, create, object, on_patient, transition};
pub(super) const RECORDS: &[&str] = &["opening_preferences", "opening_offers"];
const OFFERS: &str = "opening_offers";
const PREFS: &str = "opening_preferences";
const QUEUE: &str = "appointment_queue";
const VISITS: &str = "appointments";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/openings.css",
            asset("text/css", include_str!("../static/openings.css")),
        )
        .route(
            "/openings.js",
            asset("text/javascript", include_str!("../static/openings.js")),
        )
        .route("/api/openings/preferences", post(preferences))
        .route("/api/openings/matches", post(matches))
        .route("/api/openings/hold", post(hold))
        .route("/api/openings/{id}/reply", post(reply))
}
fn held(v: &Value) -> bool {
    v["status"] == "held"
        && v["expires"]
            .as_i64()
            .is_some_and(|t| t > Utc::now().timestamp())
        && timestamp(&v["slot"], "start").is_ok_and(|d| d > Local::now().naive_local())
}
pub(super) fn reservations(c: &Connection) -> ApiResult<Vec<Value>> {
    Ok(list(c, OFFERS)?
        .into_iter()
        .filter(held)
        .map(|mut o| o["slot"].take())
        .chain(prospects::holds::reservations(c)?)
        .collect())
}
pub(super) fn check_holds(c: &Connection, visit: &Value) -> ApiResult<()> {
    prospects::holds::check(c, visit)?;
    let start = timestamp(visit, "start")?;
    let end = timestamp(visit, "end")?;
    for o in list(c, OFFERS)? {
        if o["status"] == "accepted"
            && o["match"]["category"] == "missed"
            && o["match"]["source_id"] == visit["id"]
        {
            return Err(conflict(
                "This missed visit has been replaced. Use its new appointment.",
            ));
        }
        let slot = &o["slot"];
        if held(&o)
            && start < timestamp(slot, "end")?
            && end > timestamp(slot, "start")?
            && (slot["operatory"] == visit["operatory"]
                || slot["patient_id"] == visit["patient_id"]
                || scheduling::providers_overlap(visit, slot)?)
        {
            return Err(conflict(
                "The patient, provider or room is reserved by a short-notice offer",
            ));
        }
    }
    Ok(())
}
fn time(v: &Value, key: &str) -> ApiResult<NaiveTime> {
    let value = text(v, key)?;
    NaiveTime::parse_from_str(value, "%H:%M")
        .ok()
        .filter(|t| t.format("%H:%M").to_string() == value)
        .ok_or_else(|| bad("Use a local 24-hour time"))
}
fn valid_patient(c: &Connection, id: i64) -> ApiResult<Value> {
    let p = record(c, "patients", id)?;
    if !matches!(p["status"].as_str(), None | Some("active" | "prospective")) {
        return Err(conflict("Choose an active patient"));
    }
    Ok(p)
}
async fn preferences(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "prior_id",
            "days",
            "earliest",
            "latest",
            "from",
            "through",
            "notice_minutes",
            "flexible_provider",
            "status",
            "note",
        ],
    )?;
    choice(&v, "status", &["available", "pause"])?;
    let mut days = BTreeSet::new();
    for n in v["days"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Select preferred days"))?
    {
        if !n
            .as_u64()
            .is_some_and(|i| (1..=7).contains(&i) && days.insert(i))
        {
            return Err(bad("Choose distinct weekdays"));
        }
    }
    let (from, to) = (
        canonical_day(text(&v, "from")?)?,
        canonical_day(text(&v, "through")?)?,
    );
    if from > to
        || to < Local::now().date_naive()
        || (to - from).num_days() > 730
        || time(&v, "earliest")? >= time(&v, "latest")?
        || !(0..=10080).contains(&integer(&v, "notice_minutes")?)
        || !v["flexible_provider"].is_boolean()
        || text(&v, "note")?.len() > 500
    {
        return Err(bad(
            "Check the date range, daily hours, minimum notice and scheduling note",
        ));
    }
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    valid_patient(&tx, pid)?;
    let latest = list(&tx, PREFS)?
        .into_iter()
        .rev()
        .find(|p| p["patient_id"] == pid);
    if latest.map(|p| p["id"].clone()).unwrap_or_default() != v["prior_id"] {
        return Err(conflict(
            "Short-notice preferences changed. Refresh and review.",
        ));
    }
    if list(&tx, OFFERS)?
        .iter()
        .any(|o| o["patient_id"] == pid && held(o))
    {
        return Err(conflict("Release the patient's outstanding offer first"));
    }
    let item = create(&tx, PREFS, v)?;
    tx.commit()?;
    Ok(Json(item))
}
fn allowed(
    p: &Value,
    start: NaiveDateTime,
    end: NaiveDateTime,
    now: NaiveDateTime,
) -> ApiResult<bool> {
    if p.is_null() {
        return Ok(true);
    }
    let date = start.date();
    let inside =
        date >= canonical_day(text(p, "from")?)? && date <= canonical_day(text(p, "through")?)?;
    if p["status"] == "pause" {
        return Ok(!inside);
    }
    Ok(inside
        && start >= now + Duration::minutes(integer(p, "notice_minutes")?)
        && p["days"]
            .as_array()
            .is_some_and(|a| a.contains(&json!(date.weekday().number_from_monday())))
        && start.time() >= time(p, "earliest")?
        && end.time() <= time(p, "latest")?)
}
fn iso(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M").to_string()
}
struct Opening<'a> {
    start: NaiveDateTime,
    minutes: i64,
    room: &'a str,
    provider: &'a str,
}
impl<'a> Opening<'a> {
    fn parse(c: &Connection, v: &'a Value) -> ApiResult<Self> {
        object(v, &["start", "minutes", "provider", "operatory"])?;
        let start = timestamp(v, "start")?;
        let minutes = integer(v, "minutes")?;
        let now = Local::now().naive_local();
        if start <= now
            || start > now + Duration::days(730)
            || text(v, "start")? != iso(start)
            || !(5..=720).contains(&minutes)
            || start.date() != (start + Duration::minutes(minutes)).date()
        {
            return Err(bad(
                "Choose a future start and 5–720 minutes on the same day within two years",
            ));
        }
        let room = text(v, "operatory")?;
        let provider = text(v, "provider")?;
        if room.len() > 500 || provider.len() > 500 {
            return Err(bad("Shorten room or provider name"));
        }
        scheduling::catalog(c, "providers", provider)?;
        scheduling::catalog(c, "operatories", room)?;
        Ok(Self {
            start,
            minutes,
            room,
            provider,
        })
    }
}
struct Roster<'a> {
    db: &'a Connection,
    prefs: BTreeMap<i64, Value>,
    prior: Vec<Value>,
    queued: BTreeSet<i64>,
}
impl<'a> Roster<'a> {
    fn new(c: &'a Connection) -> ApiResult<Self> {
        let mut prefs = BTreeMap::new();
        for p in list(c, PREFS)? {
            prefs.insert(integer(&p, "patient_id")?, p);
        }
        let queued = list(c, QUEUE)?
            .iter()
            .filter_map(|a| a["source_appointment_id"].as_i64())
            .collect();
        Ok(Self {
            db: c,
            prefs,
            prior: list(c, OFFERS)?,
            queued,
        })
    }
    fn candidate(
        &self,
        opening: &Opening,
        kind: &str,
        mut source: Value,
        as_of: NaiveDateTime,
        ignore: Option<i64>,
    ) -> ApiResult<Value> {
        let c = self.db;
        defaults(kind, &mut source);
        let id = integer(&source, "id")?;
        let pid = integer(&source, "patient_id")?;
        let pref = self.prefs.get(&pid).unwrap_or(&Value::Null);
        let start = opening.start;
        let duration = if kind == QUEUE {
            integer(&source, "duration_minutes")?
        } else {
            let d = timestamp(&source, "end")? - timestamp(&source, "start")?;
            if d.num_seconds() % 60 != 0 {
                return Err(bad("Visit does not use whole minutes"));
            }
            d.num_minutes()
        };
        if !(5..=opening.minutes).contains(&duration) {
            return Err(bad("The visit does not fit"));
        }
        let end = start + Duration::minutes(duration);
        let category = match (kind, source["status"].as_str()) {
            (QUEUE, Some("planned" | "unscheduled")) => "queue",
            (VISITS, Some("scheduled"))
                if source["priority"] == "asap" && timestamp(&source, "start")? >= end =>
            {
                "earlier"
            }
            (VISITS, Some("broken" | "cancelled"))
                if source["queue_id"].is_null()
                    && source["recall_id"].is_null()
                    && !self.queued.contains(&id)
                    && timestamp(&source, "start")? < as_of
                    && timestamp(&source, "start")? >= as_of - Duration::days(90) =>
            {
                "missed"
            }
            _ => return Err(conflict("The source is no longer eligible")),
        };
        if !source["arrived_at"].is_null()
            || !source["seated_at"].is_null()
            || !allowed(pref, start, end, as_of)?
        {
            return Err(conflict(
                "Attendance or scheduling preferences prevent this offer",
            ));
        }
        if source["provider"] != opening.provider
            && (pref["flexible_provider"] != true
                || source["time_locked"] == false
                || source["secondary_provider"] == opening.provider)
        {
            return Err(conflict("Keep the original provider for this visit"));
        }
        for prior in &self.prior {
            if ignore.is_some_and(|i| prior["id"] == i) {
                continue;
            }
            if prior["patient_id"] == pid && held(prior) {
                return Err(conflict("An active offer already exists for this patient"));
            }
            if prior["match"]["source_id"] == id
                && prior["match"]["source"] == kind
                && ((prior["status"] == "accepted"
                    && (category == "missed"
                        || (source["start"] == prior["match"]["source_start"]
                            && source["revision"] == prior["match"]["source_revision"])))
                    || (prior["status"] == "declined" && prior["slot"]["start"] == iso(start)))
            {
                return Err(conflict("This request was already handled"));
            }
        }
        let p = valid_patient(c, pid)?;
        let progress = appointment_queue::progress(c, &source)?;
        if progress["unavailable"] != 0
            || (progress["total"] != 0 && progress["remaining"] == 0)
            || (category != "queue" && progress["completed"] != 0)
        {
            return Err(conflict(
                "Review the attached treatment before rescheduling",
            ));
        }
        let mut slot = json!({"start":iso(start),"end":iso(end),"provider":opening.provider,"operatory":opening.room,
        "patient_id":pid,"reason":source["reason"],"priority":"normal","procedure_ids":progress["remaining_procedure_ids"]});
        for key in [
            "secondary_provider",
            "is_hygiene",
            "is_mirrored",
            "pattern",
            "pattern_secondary",
            "time_locked",
        ] {
            slot[key] = source[key].clone();
        }
        if category == "earlier" {
            for key in ["queue_id", "recall_id"] {
                slot[key] = source[key].clone();
            }
        }
        defaults(VISITS, &mut slot);
        validate(c, VISITS, &slot, if category == "earlier" { id } else { 0 })?;
        let status = source["status"].clone();
        let last_change = if kind == VISITS {
            c.query_row(
                "SELECT COALESCE(MAX(id),0) FROM appointment_changes WHERE appointment_id=?",
                [id],
                |r| r.get::<_, i64>(0),
            )?
        } else {
            0
        };
        Ok(
            json!({"source":kind,"last_change":last_change,"source_id":id,"category":category,"source_status":status,"source_revision":source["revision"],"source_start":source["start"],"source_room":source["operatory"],"source_provider":source["provider"],"confirmation_revision":source["confirmation_revision"],"source_confirmation":source["confirmation"],"priority":source["priority"],"duration":duration,"patient_id":pid,"name":p["name"],"preference_id":pref["id"],"slot":slot,"location":office::public_site(c,&slot)?}),
        )
    }
    fn selected(
        &self,
        opening: &Opening,
        selection: &Value,
        as_of: NaiveDateTime,
        ignore: Option<i64>,
    ) -> ApiResult<Value> {
        let k = text(selection, "source")?;
        if ![VISITS, QUEUE].contains(&k) {
            return Err(bad("Choose a scheduled or queued visit"));
        }
        let source = on_patient(
            self.db,
            integer(selection, "patient_id")?,
            k,
            integer(selection, "source_id")?,
        )?;
        let current = self.candidate(opening, k, source, as_of, ignore)?;
        if &current != selection {
            return Err(conflict(
                "The patient or visit changed. Match this opening again.",
            ));
        }
        Ok(current)
    }
}
async fn matches(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let opening = Opening::parse(&c, &v)?;
    let roster = Roster::new(&c)?;
    let now = Local::now().naive_local();
    let mut found = Vec::new();
    for k in [QUEUE, VISITS] {
        for a in list(&c, k)? {
            match roster.candidate(&opening, k, a, now, None) {
                Ok(row) => found.push(row),
                Err(e) if e.0.is_client_error() => continue,
                Err(e) => return Err(e),
            }
        }
    }
    found.sort_by_key(|a| {
        (
            a["priority"] != "asap",
            a["category"] == "missed",
            a["source_id"].as_i64(),
        )
    });
    Ok(Json(json!({"matches":found,"opening":v})))
}
fn contact(v: &Value, channel: &str) -> ApiResult<()> {
    let phone = ["mobile_phone", "phone", "home_phone"]
        .iter()
        .any(|key| v[*key].as_str().is_some_and(|s| !s.trim().is_empty()));
    let email = v["email"].as_str().is_some_and(|s| !s.trim().is_empty());
    match channel {
        "portal" | "in_person" => Ok(()),
        "phone" if phone => Ok(()),
        "text" if v["consent_text"] == "yes" && phone => Ok(()),
        "email" if email => Ok(()),
        "text" | "phone" | "email" => Err(conflict(
            "Check the patient's contact details and text consent before logging this offer",
        )),
        _ => Err(bad("Choose a contact method")),
    }
}
async fn hold(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "match",
            "opening",
            "minutes",
            "channel",
            "note",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(existing) = cashier::previous(&tx, OFFERS, &v)? {
        return Ok(Json(existing));
    }
    let minutes = integer(&v, "minutes")?;
    if !(5..=1440).contains(&minutes) || v["confirm"] != true || text(&v, "note")?.len() > 1000 {
        return Err(bad(
            "Confirm a hold of 5–1440 minutes and include a brief note",
        ));
    }
    let opening = Opening::parse(&tx, &v["opening"])?;
    let now = Local::now();
    let selection = Roster::new(&tx)?.selected(&opening, &v["match"], now.naive_local(), None)?;
    let pid = integer(&selection, "patient_id")?;
    let patient = valid_patient(&tx, pid)?;
    let channel = text(&v, "channel")?;
    contact(&patient, channel)?;
    let expires = (now + Duration::minutes(minutes)).timestamp().min(
        opening
            .start
            .and_local_timezone(Local)
            .single()
            .ok_or_else(|| bad("Choose an unambiguous local appointment time"))?
            .timestamp(),
    );
    let offer = create(
        &tx,
        OFFERS,
        json!({"patient_id":pid,"request":v,"slot":selection["slot"],"match":selection,"channel":channel,"events":[],"status":"held","expires":expires,"checked_at":now.naive_local().format("%Y-%m-%dT%H:%M:%S").to_string()}),
    )?;
    if channel != "portal" {
        create(
            &tx,
            "communications",
            json!({"patient_id":pid,"channel":channel,"direction":"outbound","subject":"Short-notice appointment offer","body":text(&v,"note")?,"outcome":"follow up","delivery":"staff_recorded","opening_offer_id":offer["id"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(offer))
}
fn decision(
    c: &Connection,
    mut offer: Value,
    answer: &str,
    reason: &str,
    patient: bool,
) -> ApiResult<Value> {
    let pid = integer(&offer, "patient_id")?;
    let id = integer(&offer, "id")?;
    if offer["status"] != "held" || (!held(&offer) && answer != "released") {
        return Err(conflict("The hold expired or has already been resolved"));
    }
    if reason.len() > 1000 || !matches!(answer, "accepted" | "declined" | "released") {
        return Err(bad("Choose a valid outcome with a short note"));
    }
    let status = if !held(&offer) { "expired" } else { answer };
    let mut event = json!({"status":status,"note":reason,"via":if patient{"portal"}else{"staff"}});
    if status == "accepted" {
        // Temporarily remove only this hold before rechecking all resources. A failed
        // conversion rolls back to the original offer with its expiry unchanged.
        offer["status"] = json!("converting");
        save(c, OFFERS, id, &offer)?;
        let opening = Opening::parse(c, &offer["request"]["opening"])?;
        let selected = Roster::new(c)?.selected(
            &opening,
            &offer["match"],
            timestamp(&offer, "checked_at")?,
            Some(id),
        )?;
        let slot = &selected["slot"];
        let source_id = integer(&selected, "source_id")?;
        let source = on_patient(c, pid, text(&selected, "source")?, source_id)?;
        let mut visit = match text(&selected, "category")? {
            "queue" => appointment_queue::book_opening(c, &source, slot)?,
            "earlier" => {
                let mut a = source;
                defaults(VISITS, &mut a);
                apply_change(
                    c,
                    VISITS,
                    source_id,
                    json!({"expected_appointment":auth::visible_snapshot(&a),"start":slot["start"],"end":slot["end"],"provider":slot["provider"],"operatory":slot["operatory"],"priority":"normal"}),
                )?
            }
            // Preserve the old missed appointment for historical reporting.
            "missed" => insert(c, VISITS, slot.clone())?,
            _ => return Err(bad("Unexpected source for opening")),
        };
        let prior = visit["confirmation"].clone();
        visit["confirmation"] = json!("confirmed");
        visit["priority"] = json!("normal");
        confirmations::record_change(
            c,
            &mut visit,
            &prior,
            if patient { "portal" } else { "status_only" },
            "Accepted short-notice opening",
        )?;
        save(c, VISITS, integer(&visit, "id")?, &visit)?;
        event["appointment_id"] = visit["id"].clone();
        offer["appointment_id"] = visit["id"].clone();
    }
    transition(c, OFFERS, &mut offer, event)?;
    Ok(offer)
}
async fn reply(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["patient_id", "revision", "decision", "note", "confirm"],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm this offer decision"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let item = on_patient(&tx, integer(&v, "patient_id")?, OFFERS, id)?;
    check_revision(&item, &v)?;
    let out = decision(&tx, item, text(&v, "decision")?, text(&v, "note")?, false)?;
    tx.commit()?;
    Ok(Json(out))
}
pub(super) fn patient_view(c: &Connection, pid: i64) -> ApiResult<Vec<Value>> {
    let mut out = vec![];
    for item in list(c, OFFERS)?
        .into_iter()
        .filter(|o| o["patient_id"] == pid && o["channel"] == "portal" && held(o))
    {
        let slot = &item["slot"];
        let location = office::public_site(c, slot)?;
        if location == item["match"]["location"] {
            let previous = if item["match"]["category"] == "earlier" {
                item["match"]["source_start"].clone()
            } else {
                Value::Null
            };
            out.push(json!({"id":item["id"],"revision":item["revision"],"expires":item["expires"],"previous":previous,"start":slot["start"],"end":slot["end"],"provider":slot["provider"],"location":location}));
        }
    }
    Ok(out)
}
pub(super) fn patient_reply(c: &Connection, pid: i64, v: &Value) -> ApiResult<()> {
    object(v, &["action", "id", "revision", "start", "decision"])?;
    let invalid = || conflict("This offer is no longer available. Please check with the practice.");
    let offer = on_patient(c, pid, OFFERS, integer(v, "id")?).map_err(|_| invalid())?;
    let answer = text(v, "decision")?;
    if offer["channel"] != "portal"
        || !matches!(answer, "accepted" | "declined")
        || offer["revision"] != v["revision"]
        || offer["slot"]["start"] != v["start"]
    {
        return Err(invalid());
    }
    decision(c, offer, answer, "Patient response in the portal", true).map_err(|_| invalid())?;
    Ok(())
}
