//! Treatment contacts use the same permission checks as reminders and the
//! appointment desk. The queue deliberately excludes service and payment details.
use super::*;
use chrono::Days;
use workflow::optional;
pub(crate) const ACTION: &str = "treatment_outreach";
pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/treatment-outreach.js",
            asset(
                "text/javascript",
                include_str!("../../static/treatment-outreach.js"),
            ),
        )
        .route(
            "/treatment-outreach.css",
            asset(
                "text/css",
                include_str!("../../static/treatment-outreach.css"),
            ),
        )
        .route("/api/unbooked/queue", get(show))
        .route("/api/unbooked/record", post(record_outcome))
}
#[derive(Default)]
pub(super) struct Contacts {
    pub settings: BTreeMap<i64, Value>,
    pub events: BTreeMap<i64, Vec<Value>>,
    pauses: BTreeSet<i64>,
    named: BTreeMap<i64, Vec<Value>>,
}
impl Contacts {
    pub(super) fn load(c: &Connection, today: NaiveDate) -> ApiResult<Self> {
        let mut result = Self::default();
        let paused_recalls = retention::holds(c, today)?;
        for r in list(c, "recalls")? {
            if paused_recalls.contains(&integer(&r, "id")?) {
                result.pauses.insert(integer(&r, "patient_id")?);
            }
        }
        for r in list(c, "reminder_settings")? {
            result.settings.insert(integer(&r, "patient_id")?, r);
        }
        for r in list(c, ACTION)? {
            result
                .events
                .entry(integer(&r, "patient_id")?)
                .or_default()
                .push(r);
        }
        for r in list(c, "patient_contacts")? {
            if r["status"] == "active"
                && r["permissions"]
                    .as_array()
                    .is_some_and(|p| p.contains(&json!("scheduling")))
            {
                result
                    .named
                    .entry(integer(&r, "patient_id")?)
                    .or_default()
                    .push(r);
            }
        }
        Ok(result)
    }
    fn last(&self, id: i64) -> &Value {
        self.events
            .get(&id)
            .and_then(|history| history.last())
            .unwrap_or(&Value::Null)
    }
    pub(super) fn revision(&self, id: i64) -> &Value {
        &self.last(id)["id"]
    }
    pub(super) fn closed(&self, id: i64, lines: &[Value]) -> bool {
        let last = self.last(id);
        last["status"] == "closed"
            && last["lines"] == json!(lines.iter().map(|s| &s["id"]).collect::<Vec<_>>())
    }
    fn hold(&self, id: i64, today: NaiveDate) -> ApiResult<Option<&'static str>> {
        let last = self.last(id);
        if last["status"] == "stopped" {
            return Ok(Some("stopped"));
        }
        if self.pauses.contains(&id) {
            return Ok(Some("hold"));
        }
        if last["next_day"].is_string() && date(last, "next_day")? > today {
            return Ok(Some("waiting"));
        }
        Ok(None)
    }
    pub(super) fn patient_routes(&self, p: &Value, today: NaiveDate) -> ApiResult<Value> {
        let id = integer(p, "id")?;
        if self.hold(id, today)?.is_some() {
            return Ok(json!({}));
        }
        let settings = self.settings.get(&id).unwrap_or(&Value::Null);
        let mut routes = json!({});
        for channel in ["phone", "text", "email", "letter"] {
            if let Ok(value) = reminders::recipient(
                p,
                settings,
                &json!({"event":"recall","channel":channel}),
                today,
            ) {
                routes[channel] = json!(value);
            }
        }
        Ok(routes)
    }
    fn delegates(&self, c: &Connection, p: &Value, today: NaiveDate) -> ApiResult<Vec<Value>> {
        let id = integer(p, "id")?;
        let mut options = vec![];
        if self.hold(id, today)?.is_some() {
            return Ok(options);
        }
        for candidate in self.named.get(&id).into_iter().flatten() {
            let mut destinations = json!({});
            let person = if let Some(relative) = candidate["relative_id"].as_i64() {
                let linked = record(c, "patients", relative)?;
                if self.hold(relative, today)?.is_some() || linked["status"] != "active" {
                    continue;
                }
                Some(linked)
            } else {
                None
            };
            for channel in ["phone", "email"] {
                if candidate[channel]
                    .as_str()
                    .is_none_or(|s| s.trim().is_empty())
                {
                    continue;
                }
                let query = json!({"patient_id":id,"contact_id":candidate["id"],"purpose":"scheduling","channel":channel});
                if relatives::recipient(c, &query).is_err() {
                    continue;
                }
                // Check channel and event preferences for both people. The named
                // destination comes from the dated permission, never the patient's phone.
                let allowed=std::iter::once(p).chain(person.as_ref()).all(|person|{
             let prefs=person["id"].as_i64().and_then(|id|self.settings.get(&id)).unwrap_or(&Value::Null);
             let contact=json!({"status":person["status"],"phone":candidate["phone"],"email":candidate["email"]});
             reminders::recipient(&contact,prefs,&json!({"channel":channel,"event":"recall"}),today).is_ok()
         });
                if allowed {
                    destinations[channel] = candidate[channel].clone();
                }
            }
            if destinations.as_object().is_some_and(|d| !d.is_empty()) {
                options.push(json!({"contact_id":candidate["id"],"name":candidate["name"],"relationship":candidate["relationship"],"routes":destinations}));
            }
        }
        Ok(options)
    }
}
#[derive(Default)]
struct File {
    open: BTreeMap<i64, Option<NaiveDate>>,
    booked: BTreeSet<i64>,
    next: Option<NaiveDate>,
    last_task: Option<i64>,
    changes: Vec<Value>,
    contact: Option<i64>,
}
pub(crate) fn queue(c: &Connection, day: NaiveDate, only: Option<i64>) -> ApiResult<Vec<Value>> {
    let d = Contacts::load(c, day)?;
    let mut files = BTreeMap::<i64, File>::new();
    for k in ["procedures", "appointments", LINK, ACTION, "communications"] {
        for row in list(c, k)? {
            let Some(pid) = row["patient_id"].as_i64() else {
                continue;
            };
            if only.is_some_and(|id| id != pid) {
                continue;
            }
            let file = files.entry(pid).or_default();
            let id = integer(&row, "id")?;
            match k {
                "procedures"
                    if matches!(row["status"].as_str(), Some("planned" | "accepted"))
                        && integer(&row, "fee_cents")? > 0 =>
                {
                    file.open.insert(
                        id,
                        row["created_at"]
                            .as_str()
                            .and_then(clinical_history::clinical_day),
                    );
                }
                "appointments" if active(&row) => {
                    file.changes.push(json!([
                        id,
                        row["start"],
                        row["status"],
                        row["procedure_ids"]
                    ]));
                    file.booked.extend(
                        row["procedure_ids"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_i64),
                    );
                    let visit = timestamp(&row, "start")?.date();
                    if row["status"] != "completed" && visit >= day {
                        file.next = Some(file.next.map_or(visit, |v| v.min(visit)));
                    }
                }
                LINK => file.last_task = Some(integer(&row, "task_id")?),
                "communications" => file.contact = Some(id),
                _ => {}
            }
        }
    }
    let mut results = vec![];
    for (pid, mut file) in files {
        file.open.retain(|id, _| !file.booked.contains(id));
        let history = d.events.get(&pid).map(Vec::as_slice).unwrap_or_default();
        if file.open.is_empty() && file.last_task.is_none() && history.is_empty() {
            continue;
        }
        let patient = record(c, "patients", pid)?;
        let valid = matches!(patient["status"].as_str(), None | Some("active"));
        let last = d.last(pid);
        let task = file
            .last_task
            .map(|id| record(c, "tasks", id))
            .transpose()?
            .unwrap_or_default();
        let open = task["status"] == "open";
        let task_view = if open {
            json!({"id":task["id"],"revision":task["revision"],"owner":task["assignee"],"due":task["due_date"]})
        } else {
            Value::Null
        };
        let current = file.open.keys().copied().collect::<Vec<_>>();
        let recent = history
            .iter()
            .rev()
            .take_while(|e| e["action"] != "reset")
            .collect::<Vec<_>>();
        let attempts = recent
            .iter()
            .filter(|e| e["communication_id"].is_number())
            .count();
        let hold = d.hold(pid, day)?;
        let oldest = file.open.values().flatten().min();
        let recent_close = last["status"] == "closed" && last["lines"] == json!(current) && !open;
        let mut routes = json!({});
        let mut named = Vec::new();
        if !current.is_empty() && valid && !recent_close {
            routes = d.patient_routes(&patient, day)?;
            named = d.delegates(c, &patient, day)?;
        }
        let usable = routes.as_object().is_some_and(|r| !r.is_empty()) || !named.is_empty();
        let status = if !valid {
            "inactive"
        } else if last["status"] == "stopped" {
            "stopped"
        } else if current.is_empty() {
            if open { "finish" } else { "resolved" }
        } else if let Some(reason) = hold {
            reason
        } else if recent_close {
            "closed"
        } else if !usable {
            "hold"
        } else if open
            && task["due_date"]
                .as_str()
                .is_some_and(|s| s > day.to_string().as_str())
        {
            "upcoming"
        } else if open {
            "due"
        } else {
            "ready"
        };
        let available = matches!(status, "ready" | "due");
        if !available {
            routes = json!({});
            named.clear();
        }
        let past=history.iter().rev().map(|e|json!({"id":e["id"],"day":e["day"],"action":e["action"],"next":e["next_day"],"channel":e["channel"],"user":e["recorded_by"]["name"],"note":e["note"],"recipient":e["recipient"]["name"]})).collect::<Vec<_>>();
        let mut result = json!({"patient_id":pid,"name":patient["name"],"status":status,"oldest":oldest,"next_visit":file.next,"visits":file.booked.len(),
     "open":current.len(),"available":available,"history":past,"attempts":attempts,"task":task_view,"next":last["next_day"],"contact":routes,"named":named,
     "preference":patient["contact_preference"],"ready_to_close":open&&current.is_empty()});
        result["digest"] = json!(sha256_hex(
            &json!([
                &result,
                day,
                &current,
                file.changes,
                file.contact,
                task["id"],
                task["revision"],
                d.settings.get(&pid)
            ])
            .to_string()
        ));
        if only.is_some() {
            result["lines"] = json!(current);
        }
        results.push(result);
    }
    Ok(results)
}
async fn show(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let day = Local::now().date_naive();
    let rows = queue(&c, day, None)?;
    audit(&c, "review_treatment_outreach", ACTION, 0)?;
    Ok(Json(json!({"rows":rows,"day":day})))
}
fn route(c: &Connection, v: &Value, r: &Value) -> ApiResult<Value> {
    let via = text(v, "channel")?;
    if !matches!(via, "phone" | "text" | "email" | "letter") {
        return Err(bad("Choose a contact method from this review."));
    }
    if !v["contact_id"].is_null() {
        let id = integer(v, "contact_id")?;
        if !r["named"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|n| n["contact_id"] == id && n["routes"][via].is_string())
        {
            return Err(conflict(
                "This scheduling contact is unavailable for that channel.",
            ));
        }
        return relatives::recipient(
            c,
            &json!({"contact_id":id,"channel":via,"patient_id":v["patient_id"],"purpose":"scheduling"}),
        );
    }
    if !r["contact"][via].is_string() {
        return Err(conflict(
            "Check the contact destination and preferences first.",
        ));
    }
    Ok(Value::Null)
}
fn reroute(c: &Connection, v: &Value, r: &Value, next: Option<NaiveDate>) -> ApiResult<Value> {
    let t = &r["task"];
    if let Some(due) = next {
        let owner = integer(v, "assignee_id")?;
        if !team::directory(c)?.iter().any(|row| {
            row["id"] == owner
                && matches!(
                    row["role"].as_str(),
                    Some("admin" | "billing" | "clinician" | "receptionist")
                )
        }) {
            return Err(bad("Choose an active team member to follow up."));
        }
        if let Some(id) = t["id"].as_i64() {
            team::edit_task(
                c,
                id,
                json!({"revision":t["revision"],"due_date":due,"assignee_id":owner,"comment":"Follow-up date reviewed in Treatment outreach."}),
            )?;
            return Ok(json!(id));
        }
        return create_review(c, r, &r["lines"], owner, due);
    }
    if !v["assignee_id"].is_null() {
        return Err(bad("Only assign staff for a future review."));
    }
    if let Some(id) = t["id"].as_i64() {
        team::edit_task(
            c,
            id,
            json!({"revision":t["revision"],"status":"done","comment":"Closed through Treatment outreach."}),
        )?;
        return Ok(json!(id));
    }
    Ok(Value::Null)
}
async fn record_outcome(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "digest",
            "action",
            "channel",
            "contact_id",
            "note",
            "next_day",
            "assignee_id",
            "request_id",
            "confirm",
        ],
    )?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, ACTION, &v)?;
    if let Some(p) = prior {
        return Ok(Json(confirmation(&p)));
    }
    let id = integer(&v, "patient_id")?;
    let day = Local::now().date_naive();
    let row=queue(&tx,day,Some(id))?.pop().filter(|r|r["digest"]==v["digest"]).ok_or_else(||conflict("The follow-up, assignment, contact preferences or schedule changed. Refresh the list."))?;
    let action = text(&v, "action")?;
    let status = text(&row, "status")?;
    let message = text(&v, "note")?;
    if message.chars().count() > 750 {
        return Err(bad("Use a short administrative note up to 750 characters."));
    }
    let contact = matches!(
        action,
        "left_message" | "no_answer" | "callback" | "considering" | "declined" | "connected"
    );
    match action {
        "reset" if !matches!(status, "stopped" | "waiting" | "closed") => {
            return Err(conflict(
                "Only a previous hold or closed review can be released.",
            ));
        }
        "stop" if matches!(status, "stopped" | "inactive") => {
            return Err(conflict("No active follow-up to stop."));
        }
        "finish"
            if !matches!(
                status,
                "finish" | "due" | "ready" | "upcoming" | "hold" | "waiting"
            ) =>
        {
            return Err(conflict("Check the status of this review first."));
        }
        "finish" if status == "hold" && row["task"].is_null() => {
            return Err(conflict("There is no task to close."));
        }
        "snooze" if !matches!(status, "ready" | "due" | "upcoming" | "waiting") => {
            return Err(conflict("Scheduling follow-up is currently on hold."));
        }
        "stop" | "finish" | "snooze" | "reset" => {}
        _ if !contact => return Err(bad("Choose a treatment follow-up outcome.")),
        _ if row["available"] != true => {
            return Err(conflict("This contact is not due or has been paused."));
        }
        _ => {}
    }
    let next = if matches!(
        action,
        "snooze" | "callback" | "considering" | "no_answer" | "left_message"
    ) {
        let d = canonical_day(text(&v, "next_day")?)?;
        if d <= day
            || day
                .checked_add_days(Days::new(730))
                .is_none_or(|end| d > end)
        {
            return Err(bad("Choose a follow-up date within the next two years."));
        }
        Some(d)
    } else {
        if !optional(&v, "next_day")?.is_empty() {
            return Err(bad("Choose a date only for a future review."));
        }
        None
    };
    let recipient = if contact {
        if matches!(action, "no_answer" | "left_message") && v["channel"] != "phone" {
            return Err(bad("Choose a phone call for this outcome."));
        }
        route(&tx, &v, &row)?
    } else {
        if !v["contact_id"].is_null() || !v["channel"].is_null() {
            return Err(bad("This action records no contact."));
        }
        Value::Null
    };
    let task_id = reroute(&tx, &v, &row, next)?;
    let communication = if contact {
        let event = create(
            &tx,
            "communications",
            json!({"patient_id":id,"direction":"outbound","subject":"Appointment follow-up","channel":v["channel"],
        "body":message,"recipient":recipient,"outcome":match action{"left_message"=>"message left","no_answer"=>"no answer","callback"|"considering"=>"follow up",v=>v},
        "delivery":"staff_recorded","task_id":task_id}),
        )?;
        event["id"].clone()
    } else {
        Value::Null
    };
    let status = match action {
        "stop" | "declined" => "stopped",
        "reset" => "ready",
        _ if next.is_some() => "waiting",
        _ => "closed",
    };
    let result = create(
        &tx,
        ACTION,
        json!({"patient_id":id,"digest":row["digest"],"day":day,"action":action,"channel":v["channel"],
   "communication_id":communication,"recipient":recipient,"note":message,"status":status,"next_day":next,"task_id":task_id,
   "lines":row["lines"],"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(confirmation(&result)))
}
fn confirmation(value: &Value) -> Value {
    json!({"id":value["id"],"patient_id":value["patient_id"],"status":value["status"],"task_id":value["task_id"],"communication_id":value["communication_id"]})
}
