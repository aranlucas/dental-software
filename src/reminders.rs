//! Staff-reviewed reminder rules and local correspondence. No external transport.
use super::*;
mod households;
mod wording;
use chrono::Duration;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, create, object, on_patient, optional, transition};

pub(super) const RECORDS: &[&str] = &[
    "reminder_rules",
    "reminder_settings",
    "reminder_runs",
    "reminder_items",
    households::RECEIPT,
];
pub(super) const GLOBAL: &[&str] = &["reminder_rules", "reminder_runs", households::RECEIPT];
const RULE: &str = "reminder_rules";
const SETTINGS: &str = "reminder_settings";
const RUNS: &str = "reminder_runs";
const ITEMS: &str = "reminder_items";
const CHANNELS: &[&str] = &["phone", "text", "email", "portal", "letter"];
const EVENTS: &[&str] = &[
    "confirmation",
    "appointment",
    "recall",
    "followup",
    "missed",
];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(households::routes())
        .route(
            "/reminder-languages.js",
            asset(
                "text/javascript",
                include_str!("../static/reminder-languages.js"),
            ),
        )
        .route(
            "/reminders.js",
            asset("text/javascript", include_str!("../static/reminders.js")),
        )
        .route(
            "/reminders.css",
            asset("text/css", include_str!("../static/reminders.css")),
        )
        .route("/api/reminders/rules", post(rule))
        .route("/api/reminders/rules/{id}/archive", post(archive))
        .route("/api/reminders/settings", post(settings))
        .route("/api/reminders/preview", post(preview))
        .route("/api/reminders/prepare", post(prepare))
        .route("/api/reminders/review", post(review))
        .route("/api/reminders/process", post(process))
}
const TAGS: &[&str] = &[
    "first", "name", "practice", "date", "time", "provider", "phone", "location", "address",
];
/// Parse the template once, so braces inside a patient's name never become tags.
fn render(template: &str, values: &Value, event: &str) -> ApiResult<String> {
    let mut input = template;
    let mut out = String::new();
    while let Some((prefix, rest)) = input.split_once('{') {
        if prefix.contains('}') {
            return Err(bad("Unexpected } in reminder"));
        }
        out.push_str(prefix);
        let (key, tail) = rest
            .split_once('}')
            .ok_or_else(|| bad("Close all reminder placeholders"))?;
        if !TAGS.contains(&key) || (event == "recall" && matches!(key, "provider" | "time")) {
            return Err(bad("Choose a supported placeholder for this reminder type"));
        }
        if !values.is_null() {
            let value = values[key]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| conflict(&format!("Missing information for {{{key}}}")))?;
            out.push_str(value);
        }
        input = tail;
    }
    if input.contains('}') {
        return Err(bad("Unexpected } in reminder"));
    }
    out.push_str(input);
    if out.chars().count() > 3200 {
        return Err(bad("Rendered reminder is too long"));
    }
    Ok(out)
}

fn clean(v: &Value, k: &str, max: usize) -> ApiResult<String> {
    let s = text(v, k)?;
    if s.chars().count() > max {
        return Err(bad(&format!("Shorten {k} to {max} characters")));
    }
    Ok(s.to_owned())
}
async fn rule(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "name",
            "event",
            "channel",
            "offset_hours",
            "window_hours",
            "subject",
            "body",
            "previous_id",
            "revision",
            "skip_confirmed",
            "language_profile",
            "request_id",
        ],
    )?;
    let name = clean(&v, "name", 90)?;
    let event = text(&v, "event")?;
    let channel = text(&v, "channel")?;
    choice(&v, "event", EVENTS)?;
    choice(&v, "channel", CHANNELS)?;
    let offset = integer(&v, "offset_hours")?;
    let length = integer(&v, "window_hours")?;
    if !(-2160..=2160).contains(&offset)
        || !(1..=720).contains(&length)
        || !v["skip_confirmed"].is_boolean()
        || (matches!(event, "confirmation" | "appointment") && offset >= 0)
        || (matches!(event, "followup" | "missed") && offset < 0)
    {
        return Err(bad(
            "Use a lead time for appointments, a delay for follow-ups and an eligibility window of 1–720 hours",
        ));
    }
    let (subject, body) = wording::copy(&v, event, channel)?;
    wording::profile(&v["language_profile"], event, channel)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, RULE, &v)? {
        return Ok(Json(prior));
    }
    let mut root = Value::Null;
    if !v["previous_id"].is_null() {
        let mut prior = record(&tx, RULE, integer(&v, "previous_id")?)?;
        check_revision(&prior, &v)?;
        if prior["status"] != "active" {
            return Err(conflict("Choose the active rule before revising it"));
        }
        root = family(&prior).clone();
        transition(
            &tx,
            RULE,
            &mut prior,
            json!({"status":"replaced","note":"Superseded by an updated rule"}),
        )?;
    } else if !v["revision"].is_null() {
        return Err(bad("Choose a prior rule first"));
    }
    if list(&tx, RULE)?.iter().any(|r| {
        r["status"] == "active"
            && r["name"]
                .as_str()
                .is_some_and(|x| x.to_lowercase() == name.to_lowercase())
    }) {
        return Err(conflict("A reminder rule with this name is already active"));
    }
    let item = create(
        &tx,
        RULE,
        json!({"name":name,"channel":channel,"event":event,"offset_hours":offset,"window_hours":length,
   "skip_confirmed":event=="confirmation" || v["skip_confirmed"]==true,"subject":subject,"body":body,"language_profile":v["language_profile"],"request":v,
   "family_id":root,"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
fn family(rule: &Value) -> &Value {
    if rule["family_id"].is_null() {
        &rule["id"]
    } else {
        &rule["family_id"]
    }
}
async fn archive(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, RULE, id)?;
    check_revision(&item, &v)?;
    if item["status"] != "active" {
        return Err(conflict("Rule is no longer active"));
    }
    transition(
        &tx,
        RULE,
        &mut item,
        json!({"status":"archived","note":clean(&v,"reason",500)?}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
fn current(c: &Connection, pid: i64) -> ApiResult<Value> {
    Ok(list(c, SETTINGS)?
        .into_iter()
        .rev()
        .find(|a| a["patient_id"] == pid)
        .unwrap_or_default())
}
fn options(v: &Value, name: &str, permitted: &[&str]) -> ApiResult<Vec<String>> {
    let mut result = BTreeSet::new();
    for entry in v[name]
        .as_array()
        .ok_or_else(|| bad("Choose reminder options"))?
    {
        let s = entry
            .as_str()
            .filter(|s| permitted.contains(s))
            .ok_or_else(|| bad("Invalid reminder option"))?;
        if !result.insert(s.to_owned()) {
            return Err(bad("Duplicate reminder option"));
        }
    }
    Ok(result.into_iter().collect())
}
async fn settings(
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
            "blocked_channels",
            "blocked_events",
            "household",
            "pause_through",
            "note",
            "confirm",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let disabled = options(&v, "blocked_channels", CHANNELS)?;
    let excluded = options(&v, "blocked_events", EVENTS)?;
    let pause = optional(&v, "pause_through")?;
    if !pause.is_empty() {
        canonical_day(pause)?;
    }
    if v["confirm"] != true {
        return Err(bad("Check the patient's communication choices"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if current(&tx, pid)?["id"] != v["prior_id"] {
        return Err(conflict("Reminder choices changed. Refresh first."));
    }
    let household = households::permission(&tx, pid, &v["household"], &disabled)?;
    let item = create(
        &tx,
        SETTINGS,
        json!({"patient_id":pid,"prior_id":v["prior_id"],"blocked_channels":disabled,"blocked_events":excluded,"household":household,"pause_through":pause,"note":clean(&v,"note",500)?}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
pub(super) fn portal_view(c: &Connection, pid: i64) -> ApiResult<Value> {
    let settings = current(c, pid)?;
    Ok(
        json!({"id":settings["id"],"stopped":settings["blocked_channels"].as_array().is_some_and(|s|s.len()==CHANNELS.len())}),
    )
}
pub(super) fn portal_stop(c: &Connection, pid: i64, v: &Value) -> ApiResult<()> {
    object(v, &["action", "prior_id", "confirm"])?;
    let prior = current(c, pid)?;
    if v["confirm"] != true || prior["id"] != v["prior_id"] {
        return Err(conflict("Check the current reminder settings first"));
    }
    create(
        c,
        SETTINGS,
        json!({"patient_id":pid,"prior_id":prior["id"],"blocked_channels":CHANNELS,"blocked_events":EVENTS,"pause_through":"","note":"Patient stopped reminders through the portal"}),
    )?;
    Ok(())
}
pub(super) fn permitted(p: &Value, prefs: &Value, r: &Value, now: NaiveDate) -> ApiResult<()> {
    if !matches!(p["status"].as_str(), Some("active" | "prospective") | None) {
        return Err(conflict("Inactive patient"));
    }
    if prefs["pause_through"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s >= now.to_string().as_str())
    {
        return Err(conflict("Reminder pause is active"));
    }
    for (key, selected) in [("blocked_channels", "channel"), ("blocked_events", "event")] {
        if prefs[key]
            .as_array()
            .is_some_and(|a| a.contains(&r[selected]))
        {
            return Err(conflict("Blocked by the patient's reminder preferences"));
        }
    }
    Ok(())
}
pub(super) fn recipient(p: &Value, prefs: &Value, r: &Value, now: NaiveDate) -> ApiResult<String> {
    permitted(p, prefs, r, now)?;
    let field = |key: &str| p[key].as_str().unwrap_or("").trim();
    let contact = match text(r, "channel")? {
        "portal" => return Ok("Patient portal".into()),
        "phone" => ["mobile_phone", "phone", "home_phone"]
            .iter()
            .map(|k| field(k))
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .to_owned(),
        "text" => {
            if p["consent_text"] != "yes" {
                return Err(conflict("No current text consent"));
            }
            let mobile = field("mobile_phone");
            if mobile.is_empty() {
                field("phone")
            } else {
                mobile
            }
            .to_owned()
        }
        "email" => field("email").to_owned(),
        "letter" if !field("address").is_empty() => {
            ["address", "address2", "city", "region", "postal_code"]
                .iter()
                .map(|k| field(k))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        }
        _ => String::new(),
    };
    if contact.is_empty() {
        return Err(conflict("Missing contact information"));
    }
    Ok(contact)
}
fn kind(r: &Value) -> &'static str {
    if r["event"] == "recall" {
        "recalls"
    } else {
        "appointments"
    }
}
struct Review<'a> {
    db: &'a Connection,
    now: NaiveDateTime,
    office: Value,
    preferences: BTreeMap<i64, Value>,
    existing: BTreeSet<String>,
    return_holds: BTreeSet<i64>,
}
impl<'a> Review<'a> {
    fn new(c: &'a Connection) -> ApiResult<Self> {
        let mut preferences = BTreeMap::new();
        for v in list(c, SETTINGS)? {
            preferences.insert(integer(&v, "patient_id")?, v);
        }
        let mut existing = BTreeSet::new();
        for item in list(c, ITEMS)? {
            if item["status"] != "discarded" {
                existing.insert(text(&item["draft"], "key")?.to_owned());
            }
        }
        Ok(Self {
            db: c,
            now: Local::now().naive_local(),
            office: office::portal_contact(c)?,
            preferences,
            existing,
            return_holds: retention::holds(c, Local::now().date_naive())?,
        })
    }
    fn occurrence(
        &self,
        r: &Value,
        source: &Value,
    ) -> ApiResult<Option<(NaiveDateTime, NaiveDateTime)>> {
        let target = match text(r, "event")? {
            "recall" if source["status"] == "due" => {
                date(source, "due_date")?.and_hms_opt(9, 0, 0).unwrap()
            }
            "confirmation" | "appointment"
                if source["status"] == "scheduled"
                    && source["arrived_at"].is_null()
                    && source["confirmation"] != "declined"
                    && !(r["skip_confirmed"] == true && source["confirmation"] == "confirmed") =>
            {
                let at = timestamp(source, "start")?;
                if at <= self.now {
                    return Ok(None);
                }
                at
            }
            "followup" if source["status"] == "completed" => timestamp(source, "end")?,
            "missed" if source["status"] == "broken" => timestamp(source, "end")?,
            _ => return Ok(None),
        };
        let due = target
            .checked_add_signed(Duration::hours(integer(r, "offset_hours")?))
            .ok_or_else(|| bad("Reminder time outside range"))?;
        let until = due
            .checked_add_signed(Duration::hours(integer(r, "window_hours")?))
            .ok_or_else(|| bad("Reminder window outside range"))?;
        Ok((due <= self.now && self.now < until).then_some((target, due)))
    }
    fn build(&self, r: &Value, source: &Value, check_duplicate: bool) -> ApiResult<Option<Value>> {
        if r["status"] != "active" {
            return Err(conflict("Rule is no longer active"));
        }
        let Some((target, due)) = self.occurrence(r, source)? else {
            return Ok(None);
        };
        let pid = integer(source, "patient_id")?;
        if r["event"] == "recall" && self.return_holds.contains(&integer(source, "id")?) {
            return Err(conflict(
                "Recall outreach is on hold. Check the return list first.",
            ));
        }
        let p = record(self.db, "patients", pid)?;
        let prefs = self.preferences.get(&pid).unwrap_or(&Value::Null);
        let id = integer(source, "id")?;
        let key = format!("{}-{}-{id}-{target}", family(r), kind(r));
        if check_duplicate && self.existing.contains(&key) {
            return Err(conflict("Already prepared for this event"));
        }
        let destination = recipient(&p, prefs, r, self.now.date())?;
        let visit = kind(r) == "appointments";
        let slot = if visit {
            timestamp(source, "start")?
        } else {
            target
        };
        let site = if visit {
            office::public_site(self.db, source)?
        } else {
            Value::Null
        };
        let name = text(&p, "name")?;
        let first = ["preferred_name", "first_name"]
            .iter()
            .filter_map(|key| p[*key].as_str())
            .find(|s| !s.is_empty())
            .or_else(|| name.split_whitespace().next())
            .unwrap_or(name);
        let contact = |k: &str| {
            site[k]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| self.office[k].as_str())
                .unwrap_or("")
        };
        let practice = self.office["name"].as_str().unwrap_or("Northstar Dental");
        let selection = wording::select(r, &p)?;
        let (date, time) = selection.date_time(slot);
        let fields = json!({"first":first,"name":name,"practice":practice,"date":date,"time":time,
      "provider":source["provider"],"location":site["name"].as_str().unwrap_or(practice),"phone":contact("phone"),"address":contact("address")});
        let event = text(r, "event")?;
        let subject = render(text(selection.wording, "subject")?, &fields, event)?;
        let body = render(text(selection.wording, "body")?, &fields, event)?;
        if subject.chars().count() > 200
            || subject.contains(['\n', '\r'])
            || r["channel"] == "text" && body.chars().count() > 480
        {
            return Err(conflict(
                "Personalized text or subject is too long or has an invalid line break",
            ));
        }
        let (source_day, revision) = if visit {
            (&source["start"], &source["confirmation_revision"])
        } else {
            (&source["due_date"], &source["revision"])
        };
        let mut draft = json!({"key":key,"rule_id":r["id"],"patient_id":pid,"name":name,"preferences_id":prefs["id"],
      "source_kind":kind(r),"source_id":id,"source_date":source_day,"source_revision":revision,
      "channel":r["channel"],"due_at":due.format("%Y-%m-%dT%H:%M").to_string(),"subject":subject,"body":body,"destination":destination,
      "event":event,"preferred":if visit{&p["contact_preference"]}else{&p["recall_preference"]}});
        if let Some(language) = selection.language {
            draft["language"] = language;
        }
        Ok(Some(draft))
    }
    fn rebuild(&self, draft: &Value, check_duplicate: bool) -> ApiResult<()> {
        let rule = record(self.db, RULE, integer(draft, "rule_id")?)?;
        let mut source = on_patient(
            self.db,
            integer(draft, "patient_id")?,
            kind(&rule),
            integer(draft, "source_id")?,
        )?;
        defaults(kind(&rule), &mut source);
        let next = self.build(&rule, &source, check_duplicate)?;
        if next.as_ref() != Some(draft) {
            return Err(conflict(
                "The event, timing or recipient changed. Check the contact and language, then discard and refresh this reminder.",
            ));
        }
        Ok(())
    }
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["rule_id", "patient_id"])?;
    let c = lock(&db)?;
    let ctx = Review::new(&c)?;
    let mut matched = vec![];
    let mut excluded = vec![];
    let patient = if v["patient_id"].is_null() {
        None
    } else {
        Some(integer(&v, "patient_id")?)
    };
    let mut rules = list(&c, RULE)?
        .into_iter()
        .filter(|r| r["status"] == "active")
        .collect::<Vec<_>>();
    if !v["rule_id"].is_null() {
        let rid = integer(&v, "rule_id")?;
        rules.retain(|r| r["id"] == rid);
    }
    for r in rules {
        let k = kind(&r);
        for mut source in list(&c, k)? {
            if patient.is_some_and(|pid| source["patient_id"] != pid) {
                continue;
            }
            defaults(k, &mut source);
            match ctx.build(&r, &source, true) {
                Ok(Some(row)) => matched.push(row),
                Ok(None) => continue,
                Err(e) if e.0.is_client_error() => {
                    excluded.push(json!({
                        "patient_id": source["patient_id"],
                        "rule_id": r["id"],
                        "source_id": source["id"],
                        "reason": e.1,
                    }));
                }
                Err(e) => return Err(e),
            }
        }
    }
    matched.sort_by(|a, b| a["due_at"].as_str().cmp(&b["due_at"].as_str()));
    Ok(Json(
        json!({"as_of":ctx.now.format("%Y-%m-%dT%H:%M").to_string(),"matched":matched,"excluded":excluded}),
    ))
}
async fn prepare(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["drafts", "request_id", "confirm"])?;
    let drafts = v["drafts"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 100)
        .ok_or_else(|| bad("Choose between 1 and 100 reminders"))?;
    if v["confirm"] != true {
        return Err(bad("Confirm the reviewed drafts"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, RUNS, &v)? {
        return Ok(Json(prior));
    }
    let ctx = Review::new(&tx)?;
    let mut keys = BTreeSet::new();
    for draft in drafts {
        if !keys.insert(text(draft, "key")?) {
            return Err(bad("Choose each reminder once"));
        }
        ctx.rebuild(draft, true)?;
    }
    let batch = create(
        &tx,
        RUNS,
        json!({"request":v,"count":drafts.len(),"status":"prepared"}),
    )?;
    for draft in drafts {
        create(
            &tx,
            ITEMS,
            json!({"patient_id":draft["patient_id"],"draft":draft,"run_id":batch["id"],"status":"pending","events":[]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(batch))
}
async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["run_id"])?;
    let c = lock(&db)?;
    let ctx = Review::new(&c)?;
    let mut pending = vec![];
    for mut item in list(&c, ITEMS)?
        .into_iter()
        .filter(|v| v["status"] == "pending")
    {
        if !v["run_id"].is_null() && item["run_id"] != integer(&v, "run_id")? {
            continue;
        }
        if let Err(e) = ctx.rebuild(&item["draft"], false) {
            if !e.0.is_client_error() {
                return Err(e);
            }
            item["blocked"] = json!(e.1);
        }
        pending.push(item);
    }
    Ok(Json(json!({"items":pending})))
}
async fn process(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["items", "outcome", "note", "confirm"])?;
    let action = text(&v, "outcome")?;
    choice(
        &v,
        "outcome",
        &[
            "portal",
            "recorded",
            "no_answer",
            "left_message",
            "discarded",
        ],
    )?;
    let note = clean(&v, "note", 500)?;
    let selection = v["items"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 100)
        .ok_or_else(|| bad("Choose between 1 and 100 reminders"))?;
    if v["confirm"] != true {
        return Err(bad("Confirm these reminder outcomes"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let ctx = Review::new(&tx)?;
    let mut ids = BTreeSet::new();
    let mut items = vec![];
    for row in selection {
        object(row, &["id", "patient_id", "revision"])?;
        let id = integer(row, "id")?;
        if !ids.insert(id) {
            return Err(bad("Choose each reminder once"));
        }
        let item = on_patient(&tx, integer(row, "patient_id")?, ITEMS, id)?;
        if item["status"] != "pending" {
            return Err(conflict("This reminder was already handled"));
        }
        check_revision(&item, row)?;
        let draft = &item["draft"];
        if action != "discarded" {
            if (draft["channel"] == "portal") != (action == "portal")
                || (matches!(action, "no_answer" | "left_message") && draft["channel"] != "phone")
            {
                return Err(bad(
                    "Choose an outcome appropriate to each selected channel",
                ));
            }
            ctx.rebuild(draft, false)?;
        }
        items.push(item);
    }
    for item in &mut items {
        let draft = &item["draft"];
        let mut event = json!({"status":action,"note":note});
        if action != "discarded" {
            let delivery = if action == "portal" {
                "in_portal"
            } else {
                "staff_recorded"
            };
            let outcome = match action {
                "no_answer" => "no answer",
                "left_message" => "message left",
                "portal" => "posted",
                _ => "recorded",
            };
            let mut value = json!({"patient_id":item["patient_id"],"direction":"outbound","channel":draft["channel"],"subject":draft["subject"],"body":draft["body"],
         "outcome":outcome,"delivery":delivery,"reminder_item_id":item["id"]});
            let link = if draft["source_kind"] == "recalls" {
                "recall_id"
            } else {
                "appointment_id"
            };
            value[link] = draft["source_id"].clone();
            let message = create(&tx, "communications", value)?;
            event["communication_id"] = message["id"].clone();
        }
        transition(&tx, ITEMS, item, event)?;
    }
    tx.commit()?;
    Ok(Json(json!({"count":items.len(),"outcome":action})))
}
