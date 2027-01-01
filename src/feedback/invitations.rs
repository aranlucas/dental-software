//! Delayed local invitations for opted-in patients. Checkout stores the
//! approved wording and time window. Opening a personal pass never delivers
//! an outside notification or discloses another guest's feedback.
use super::*;
mod availability;
pub(super) const POLICY: &str = "survey_invitation_rules";
pub(crate) const CHOICE: &str = "survey_preferences";
pub(super) const OFFER: &str = "survey_invitations";
pub(in crate::feedback) const DECISION: &str = "survey_decisions";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/survey-invitations.js",
            asset(
                "text/javascript",
                include_str!("../../static/survey-invitations.js"),
            ),
        )
        .route(
            "/portal-surveys.js",
            asset(
                "text/javascript",
                include_str!("../../static/portal-surveys.js"),
            ),
        )
        .route("/api/feedback/rule", post(rule))
        .route("/api/feedback/preference", post(preference))
        .route("/api/feedback/invitations", get(register))
}
fn range(v: &Value, key: &str, low: i64, high: i64) -> ApiResult<i64> {
    let n = integer(v, key)?;
    if !(low..=high).contains(&n) {
        return Err(bad(&format!("Choose {key} from {low} to {high}.")));
    }
    Ok(n)
}
fn rules(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, POLICY)?
        .into_iter()
        .map(|r| Ok((integer(&r, "survey_id")?, r)))
        .collect()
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
            "last_id",
            "edition_id",
            "enabled",
            "delay_minutes",
            "days_open",
            "interval_days",
            "visit_type_id",
            "site_id",
            "provider",
            "reason",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, retry) = signed_attempt(&tx, POLICY, &v)?;
    if let Some(r) = retry {
        return Ok(Json(r));
    }
    let active = v["enabled"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether this rule is enabled."))?;
    let form = record(&tx, EDITION, integer(&v, "edition_id")?)?;
    let key = root(&form);
    let current = rules(&tx)?;
    let prior = current.get(&key).unwrap_or(&Value::Null);
    if prior["id"] != v["last_id"] {
        return Err(conflict(
            "The survey rule changed. Reload the current version.",
        ));
    }
    let entry = if !active {
        if prior["enabled"] != true || prior["edition_id"] != form["id"] {
            return Err(conflict("Choose an enabled survey rule."));
        }
        if [
            "delay_minutes",
            "days_open",
            "interval_days",
            "visit_type_id",
            "site_id",
            "provider",
        ]
        .iter()
        .any(|k| v.get(k).is_some())
        {
            return Err(bad("Disable a rule without changing its settings."));
        }
        prior["settings"].clone()
    } else {
        let forms = latest(&tx)?;
        if form["mode"] != "visit"
            || form["status"] != "published"
            || forms.get(&key) != Some(&form)
        {
            return Err(conflict("Choose a current published visit survey."));
        }
        if current
            .iter()
            .filter(|(k, r)| {
                **k != key
                    && r["enabled"] == true
                    && forms
                        .get(k)
                        .is_some_and(|f| f["status"] == "published" && f["id"] == r["edition_id"])
            })
            .count()
            >= 3
        {
            return Err(conflict("Use up to three active invitation rules."));
        }
        for (field, kind) in [
            ("visit_type_id", "visit_types"),
            ("site_id", "office_sites"),
        ] {
            if !v[field].is_null() && record(&tx, kind, integer(&v, field)?)?["active"] != true {
                return Err(bad("Choose an active office and visit type."));
            }
        }
        let provider = line(optional(&v, "provider")?, 160)?;
        if !provider.is_empty()
            && !list(&tx, "providers")?
                .iter()
                .any(|p| p["name"] == provider && p["active"] != false)
            && !list(&tx, "appointments")?
                .iter()
                .any(|a| a["provider"] == provider)
        {
            return Err(bad("Choose a provider in the schedule."));
        }
        json!({"delay_minutes":range(&v,"delay_minutes",0,10080)?,"days_open":range(&v,"days_open",1,30)?,"interval_days":range(&v,"interval_days",1,365)?,
      "visit_type_id":v["visit_type_id"],"site_id":v["site_id"],"provider":provider})
    };

    let out = create(
        &tx,
        POLICY,
        json!({"last_id":v["last_id"],"survey_id":key,"edition_id":form["id"],"enabled":active,"settings":entry,
  "reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}

pub(super) fn current(c: &Connection, pid: i64) -> ApiResult<Value> {
    Ok(list(c, CHOICE)?
        .into_iter()
        .rev()
        .find(|x| x["patient_id"] == pid)
        .unwrap_or(Value::Null))
}
pub(super) fn available(c: &Connection, pid: i64) -> ApiResult<bool> {
    Ok(current(c, pid)?["status"] != "stopped")
}
fn save_choice(
    c: &Connection,
    pid: i64,
    prior: &Value,
    status: &str,
    note: &str,
) -> ApiResult<Value> {
    if current(c, pid)?["id"] != *prior {
        return Err(conflict(
            "The patient’s survey preference changed. Refresh first.",
        ));
    }
    if status == "stopped" {
        access::stop_patient(c, pid)?;
    }
    create(
        c,
        CHOICE,
        json!({"patient_id":pid,"prior_id":prior,"status":status,"note":note}),
    )
}
async fn preference(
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
            "name",
            "status",
            "note",
            "confirm",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let p = record(&tx, "patients", pid)?;
    choice(&v, "status", &["allowed", "manual", "stopped"])?;
    if v["confirm"] != true || text(&v, "name")? != p["name"] {
        return Err(conflict("Check the patient and their current choice."));
    }
    if v["status"] != "stopped" && !matches!(p["status"].as_str(), Some("active" | "prospective")) {
        return Err(conflict("This patient is inactive."));
    }
    let saved = save_choice(
        &tx,
        pid,
        &v["prior_id"],
        text(&v, "status")?,
        text(&v, "note")?,
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(crate) fn checkout(c: &Connection, event: &Value) -> ApiResult<()> {
    let actor = auth::current_actor().ok_or_else(|| conflict("Sign in before checkout."))?;
    if auth::permissions::welcome(c, actor.id, &actor.role, false).is_err() {
        return Ok(());
    }
    let pid = integer(event, "patient_id")?;
    let pref = current(c, pid)?;
    if pref["status"] != "allowed" {
        return Ok(());
    }
    let p = record(c, "patients", pid)?;
    if !availability::permitted(c, &p)? {
        return Ok(());
    }
    let checkout = integer(event, "id")?;
    let id = integer(event, "appointment_id")?;
    let form_map = latest(c)?;
    let prior = list(c, OFFER)?;
    let done = list(c, RESPONSE)?;
    let link = access::visit(c, id)?;
    let visit = record(c, "appointments", id)?;
    let tag = office::visit_site(c, &visit)?.unwrap_or(Value::Null);
    let now = Utc::now().timestamp();
    for (survey, r) in rules(c)? {
        let Some(f) = form_map.get(&survey).filter(|f| {
            r["enabled"] == true && r["edition_id"] == f["id"] && f["status"] == "published"
        }) else {
            continue;
        };
        let s = &r["settings"];
        if (!s["visit_type_id"].is_null() && visit["visit_type_id"] != s["visit_type_id"])
            || (!s["site_id"].is_null() && tag["id"] != s["site_id"])
            || (s["provider"] != "" && s["provider"] != visit["provider"])
        {
            continue;
        }
        let after = now - integer(s, "interval_days")? * 86400;
        if prior.iter().any(|o| {
            o["survey_id"] == survey
                && o["patient_id"] == pid
                && (o["appointment_id"] == id || o["queued"].as_i64().is_some_and(|t| t > after))
        }) || done.iter().any(|a| {
            a["survey_id"] == survey
                && a["patient_id"] == pid
                && (a["appointment_id"] == id
                    || a["created_at"]
                        .as_str()
                        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                        .is_some_and(|d| d.timestamp() > after))
        }) {
            continue;
        }
        let opens = now + integer(s, "delay_minutes")? * 60;
        create(
            c,
            OFFER,
            json!({"patient_id":pid,"appointment_id":id,"checkout_id":checkout,"edition_id":f["id"],"survey_id":survey,
   "preference_id":pref["id"],"rule_id":r["id"],"queued":now,"opens":opens,"expires":opens+integer(s,"days_open")?*86400,"visit":link,"site_id":tag["id"]}),
        )?;
    }
    Ok(())
}
fn reference(v: &Value) -> String {
    sha256_hex(&json!([v["id"], v["fingerprint"], v["created_at"], v["patient_id"]]).to_string())
}
pub(crate) fn release(c: &Connection, pid: i64) -> ApiResult<Value> {
    let opt = current(c, pid)?;
    if opt["status"] != "allowed" {
        return Ok(Value::Null);
    }
    let list = list(c, OFFER)?
        .into_iter()
        .filter(|o| {
            o["patient_id"] == pid
                && o["preference_id"] == opt["id"]
                && o["expires"]
                    .as_i64()
                    .is_some_and(|exp| exp > Utc::now().timestamp())
        })
        .map(|o| o["id"].clone())
        .collect::<Vec<_>>();
    Ok(json!({"preference":reference(&opt),"released":list}))
}
fn selected(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Vec<Value>> {
    let allowed = &scope["surveys"];
    if !allowed.is_object() {
        return Ok(vec![]);
    }
    let opt = current(c, pid)?;
    if opt["status"] != "allowed" || allowed["preference"] != reference(&opt) {
        return Ok(vec![]);
    }
    let board = availability::Board::load(c)?;
    let mut items = vec![];
    for key in allowed["released"].as_array().into_iter().flatten() {
        let Some(id) = key.as_i64() else { continue };
        let o = workflow::on_patient(c, pid, OFFER, id)?;
        if board.status(c, &o)? == "available" {
            items.push(o)
        }
    }
    Ok(items)
}
pub(crate) fn view(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    let opt = current(c, pid)?;
    if opt.is_null() {
        return Ok(Value::Null);
    }
    let mut entries = vec![];
    for o in selected(c, pid, scope)? {
        let f = record(c, EDITION, integer(&o, "edition_id")?)?;
        entries.push(json!({"key":reference(&o),"date":o["visit"]["date"],"expires":o["expires"],"name":f["name"],"intro":f["intro"],"questions":f["questions"]}));
    }
    Ok(json!({"key":reference(&opt),"status":opt["status"],"entries":entries}))
}
pub(crate) fn respond(c: &Connection, pid: i64, scope: &Value, v: &Value) -> ApiResult<()> {
    let key = text(v, "key")?;
    if v["confirm"] != true {
        return Err(bad("Confirm your survey choice."));
    }
    if v["action"] == "stop_surveys" {
        object(v, &["action", "key", "confirm"])?;
        let opt = current(c, pid)?;
        if opt.is_null() || opt["status"] == "stopped" || key != reference(&opt) {
            return Err(conflict("Check your latest survey preferences."));
        }
        save_choice(c, pid, &opt["id"], "stopped", "Stopped in patient portal")?;
        return Ok(());
    }
    let o = selected(c, pid, scope)?
        .into_iter()
        .find(|o| reference(o) == key)
        .ok_or_else(|| conflict("Refresh your account. This invitation is no longer available."))?;
    let decision = match text(v, "action")? {
        "decline_survey" => {
            object(v, &["action", "key", "confirm"])?;
            "decline"
        }
        "answer_survey" => {
            object(v, &["action", "key", "answers", "followup", "confirm"])?;
            let f = record(c, EDITION, integer(&o, "edition_id")?)?;
            let post = json!({"action":"submit","confirm":true,"answers":v["answers"],"followup":v["followup"]});
            answer::save_response(c, &f, &o["visit"], &post)?;
            "answered"
        }
        _ => return Err(bad("Choose a survey action.")),
    };
    create(
        c,
        DECISION,
        json!({"invitation_id":o["id"],"survey_id":o["survey_id"],"appointment_id":o["appointment_id"],"patient_id":pid,"choice":decision}),
    )?;
    access::end_visit(
        c,
        integer(&o, "edition_id")?,
        integer(&o, "appointment_id")?,
    )?;
    Ok(())
}
async fn register(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let board = availability::Board::load(&c)?;
    let mut entries = vec![];
    for o in list(&c, OFFER)?.into_iter().rev() {
        entries.push(json!({"id":o["id"],"stage":board.status(&c,&o)?}))
    }
    Ok(Json(json!({"entries":entries})))
}
