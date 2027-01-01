//! Versioned drafts, a fresh patient-list query at review and delivery, and
//! a fixed approved set. Later matches never join a prepared campaign.
use super::*;
use chrono::TimeZone;
pub(crate) const DRAFT: &str = "campaign_drafts";
pub(crate) const RUN: &str = "campaign_runs";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/campaign-editor.js",
            asset(
                "text/javascript",
                include_str!("../../static/campaign-editor.js"),
            ),
        )
        .route("/api/campaigns/draft", post(draft))
        .route("/api/campaigns/preview", post(preview))
        .route("/api/campaigns/prepare", post(prepare))
}
fn root(d: &Value) -> &Value {
    if d["campaign_id"].is_null() {
        &d["id"]
    } else {
        &d["campaign_id"]
    }
}
fn current(c: &Connection, id: i64) -> ApiResult<Value> {
    let d = record(c, DRAFT, id)?;
    if d["archived"] == true
        || list(c, DRAFT)?.iter().any(|r| r["prior_id"] == id)
        || list(c, RUN)?.iter().any(|r| r["draft_id"] == id)
    {
        return Err(conflict(
            "This campaign was revised, retired or prepared. Review the current list.",
        ));
    }
    Ok(d)
}
fn start(v: &Value) -> ApiResult<Option<i64>> {
    if optional(v, "starts_at")?.is_empty() {
        return Ok(None);
    }
    let dt = timestamp(v, "starts_at")?;
    let local = Local
        .from_local_datetime(&dt)
        .single()
        .ok_or_else(|| bad("Choose an unambiguous local start time."))?;
    if v["starts_at"] != dt.format("%Y-%m-%dT%H:%M").to_string()
        || dt.date() > Local::now().date_naive() + chrono::Duration::days(365)
    {
        return Err(bad("Use a local start time within one year."));
    }
    Ok(Some(local.timestamp()))
}
pub(super) fn selected(a: &Value) -> ApiResult<BTreeSet<i64>> {
    let list = a
        .as_array()
        .filter(|a| a.len() <= 500)
        .ok_or_else(|| bad("Select up to 500 charts."))?;
    let mut ids = BTreeSet::new();
    for item in list {
        let id = item
            .as_i64()
            .filter(|x| *x > 0)
            .ok_or_else(|| bad("Choose a patient chart."))?;
        if !ids.insert(id) {
            return Err(bad("Choose each chart only once."));
        }
    }
    Ok(ids)
}
fn audience(c: &Connection, m: &Value) -> ApiResult<BTreeSet<i64>> {
    let result = patient_lists::campaign(c, &m["scope"])?;
    let filter = selected(&m["selected"])?;
    let mut set = BTreeSet::new();
    for r in result["rows"].as_array().into_iter().flatten() {
        let pid = integer(r, "id")?;
        if filter.is_empty() || filter.contains(&pid) {
            set.insert(pid);
        }
    }
    if set.len() > 500 {
        return Err(bad("Narrow this list to no more than 500 matching charts."));
    }
    Ok(set)
}
fn validate(c: &Connection, m: &Value) -> ApiResult<()> {
    object(
        m,
        &[
            "title",
            "purpose",
            "channels",
            "prefer",
            "subject",
            "body",
            "sms",
            "starts_at",
            "open_days",
            "cooldown_days",
            "scope",
            "selected",
            "source_version_id",
        ],
    )?;
    choice(
        m,
        "purpose",
        &["announcement", "event", "education", "schedule"],
    )?;
    for (key, limit) in [("title", 100), ("subject", 160)] {
        let s = text(m, key)?;
        if s.len() > limit || s.chars().any(char::is_control) {
            return Err(bad("Use a short single-line title and subject."));
        }
    }
    let routes = m["channels"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Choose at least one campaign channel."))?;
    let mut set = BTreeSet::new();
    for s in routes {
        let k = s
            .as_str()
            .filter(|k| CHANNELS.contains(k))
            .ok_or_else(|| bad("Select portal, email or text."))?;
        if !set.insert(k) {
            return Err(bad("Choose each channel only once."));
        }
    }
    if !m["prefer"].is_boolean() {
        return Err(bad(
            "Specify whether to prioritize the patient's preferred channel.",
        ));
    }
    if !(1..=30).contains(&integer(m, "open_days")?)
        || !(1..=365).contains(&integer(m, "cooldown_days")?)
    {
        return Err(bad(
            "Use 1–30 days for delivery and 1–365 days between campaigns.",
        ));
    }
    start(m)?;
    for (field, max) in [("subject", 160), ("body", 2800), ("sms", 420)] {
        let s = if field == "sms" && !set.contains("text") {
            optional(m, field)?
        } else {
            text(m, field)?
        };
        if s.len() > max
            || s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(bad(&format!("Check the length and characters in {field}.")));
        }
        letters::campaign_text(s, &Value::Null)?;
    }
    if !m["source_version_id"].is_null() {
        let s = sources::active(c, integer(m, "source_version_id")?)?;
        if s["kind"] != "campaign" {
            return Err(bad("Choose a campaign source."));
        }
    }
    let set = audience(c, m)?;
    if !selected(&m["selected"])?.is_subset(&set) {
        return Err(conflict(
            "Some selected charts no longer match the patient list.",
        ));
    }
    Ok(())
}
async fn draft(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "prior_id",
            "archive",
            "message",
            "reason",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, DRAFT, &v)?;
    if let Some(d) = old {
        return Ok(Json(d));
    }
    let prev = if v["prior_id"].is_null() {
        Value::Null
    } else {
        current(&tx, integer(&v, "prior_id")?)?
    };
    let archive = v["archive"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to archive this draft."))?;
    let m = if archive {
        if prev.is_null() || !v["message"].is_null() {
            return Err(bad("Archive the current draft without changes."));
        }
        &prev["message"]
    } else {
        validate(&tx, &v["message"])?;
        &v["message"]
    };
    let out = create(
        &tx,
        DRAFT,
        json!({"campaign_id":root(&prev),"prior_id":v["prior_id"],"number":prev["number"].as_i64().unwrap_or(0)+1,"message":m,"archived":archive,"reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}

pub(super) struct Audience<'a> {
    pub(super) book: Book,
    filtered: BTreeSet<i64>,
    profile: Value,
    model: &'a Value,
    pub(super) prior: BTreeSet<i64>,
    source_active: bool,
}
impl<'a> Audience<'a> {
    pub fn load(c: &Connection, d: &'a Value) -> ApiResult<Self> {
        let model = &d["message"];
        let min = Utc::now().timestamp() - integer(model, "cooldown_days")? * 86400;
        let prior = list(c, delivery::EVENT)?
            .into_iter()
            .filter(|e| e["stage"] == "posted" || e["stage"] == "exported")
            .filter(|e| e["at"].as_i64().is_some_and(|s| s > min))
            .filter_map(|e| e["patient_id"].as_i64())
            .collect();
        let source_active = model["source_version_id"]
            .as_i64()
            .is_none_or(|id| sources::active(c, id).is_ok());
        Ok(Self {
            book: Book::load(c)?,
            profile: office::portal_contact(c)?,
            filtered: audience(c, model)?,
            model,
            prior,
            source_active,
        })
    }
    fn compose(&self, p: &Value, channel: &str) -> ApiResult<Value> {
        let pid = integer(p, "id")?;
        let dest = self.book.eligible(p, channel)?;
        let greeting = ["preferred_name", "first_name", "name"]
            .into_iter()
            .find_map(|k| p[k].as_str().filter(|x| !x.trim().is_empty()));
        let fields = json!({"name":p["name"],"greeting":greeting,"first_name":p["first_name"],"last_name":p["last_name"],"practice":self.profile["name"],"phone":self.profile["phone"],"office_email":self.profile["email"]});
        let subject = letters::campaign_text(text(self.model, "subject")?, &fields)?;
        let (field, footer, limit) = match channel {
            "text" => (
                "sms",
                "\nContact the office to stop practice announcements.",
                480,
            ),
            "email" => (
                "body",
                "\n\nTo stop practice announcements, open your patient portal or contact the office.",
                3000,
            ),
            _ => (
                "body",
                "\n\nTo stop these messages, use Practice announcements in this portal.",
                3000,
            ),
        };
        let body = letters::campaign_text(text(self.model, field)?, &fields)? + footer;
        if subject.len() > 160 || subject.chars().any(char::is_control) || body.len() > limit {
            return Err(conflict(
                "The personalized message is too long or has invalid characters.",
            ));
        }
        Ok(
            json!({"patient_id":pid,"name":p["name"],"subject":subject,"body":body,"channel":channel,"destination":dest,
    "preference_id":self.book.pref(pid)["id"],"reminders_id":self.book.reminders.get(&pid).map(|r|&r["id"])}),
        )
    }
    pub fn check(&self, pid: i64) -> ApiResult<Value> {
        if !self.source_active {
            return Err(conflict("The campaign source has changed."));
        }
        if !self.filtered.contains(&pid) {
            return Err(conflict("No longer matches the patient list."));
        }
        let p = self
            .book
            .patients
            .get(&pid)
            .ok_or_else(|| conflict("Patient unavailable."))?;
        if self.prior.contains(&pid) {
            return Err(conflict("Recent announcement inside the minimum interval."));
        }
        let mut choices = self.model["channels"]
            .as_array()
            .ok_or_else(|| bad("Choose a channel."))?
            .clone();
        if self.model["prefer"] == true {
            let preferred = p["contact_preference"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let key = match preferred.as_str() {
                "sms" | "text message" => "text",
                "e-mail" => "email",
                "patient portal" => "portal",
                other => other,
            };
            choices.sort_by_key(|k| *k != key);
        }
        let mut held = vec![];
        for k in choices {
            let channel = k.as_str().ok_or_else(|| bad("Choose a channel."))?;
            match self.compose(p, channel) {
                Ok(mut row) => {
                    row["digest"] = json!(sha256_hex(&row.to_string()));
                    return Ok(row);
                }
                Err(e) => held.push(format!("{channel} · {}", e.1)),
            }
        }
        Err(conflict(&held.join(" / ")))
    }
}
fn build(c: &Connection, id: i64) -> ApiResult<Value> {
    let d = current(c, id)?;
    let model = &d["message"];
    let dir = Audience::load(c, &d)?;
    let mut ids = selected(&model["selected"])?;
    if ids.is_empty() {
        ids = dir.filtered.clone()
    }
    let mut rows = vec![];
    for pid in ids {
        let row = match dir.check(pid) {
            Ok(x) => x,
            Err(e) => {
                json!({"patient_id":pid,"name":dir.book.patients.get(&pid).map(|p|&p["name"]),"hold":e.1})
            }
        };
        rows.push(row);
    }
    let digest = sha256_hex(&json!([id, dir.book.today, rows]).to_string());
    Ok(json!({"draft_id":id,"rows":rows,"digest":digest}))
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["draft_id"])?;
    let c = lock(&db)?;
    let id = integer(&v, "draft_id")?;
    let shown = build(&c, id)?;
    audit(&c, "campaign_preview", DRAFT, id)?;
    Ok(Json(shown))
}
async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["draft_id", "digest", "selected", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, previous) = signed_attempt(&tx, RUN, &v)?;
    if let Some(r) = previous {
        return Ok(Json(r));
    }
    let id = integer(&v, "draft_id")?;
    let d = current(&tx, id)?;
    let preview = build(&tx, id)?;
    if v["digest"] != preview["digest"] {
        return Err(conflict(
            "The patient list or permissions changed. Check the audience again.",
        ));
    }
    let mut ids = selected(&v["selected"])?;
    let mut approved = vec![];
    for row in preview["rows"].as_array().into_iter().flatten() {
        let pid = integer(row, "patient_id")?;
        if row["hold"].is_null() && ids.remove(&pid) {
            approved
                .push(json!({"patient_id":pid,"channel":row["channel"],"digest":row["digest"]}));
        }
    }
    if !ids.is_empty() || approved.is_empty() {
        return Err(conflict(
            "Choose one or more currently eligible recipients.",
        ));
    }
    let now = Utc::now().timestamp();
    let opens = start(&d["message"])?.unwrap_or(now);
    if opens < now - 60 {
        return Err(bad("The scheduled time has passed. Revise the draft."));
    }
    let end = opens + integer(&d["message"], "open_days")? * 86400;
    let done = create(
        &tx,
        RUN,
        json!({"draft_id":id,"opens":opens,"expires":end,"approved":approved,"digest":preview["digest"],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(done))
}
