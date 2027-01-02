//! Recurring, version-aware requests for patient-facing forms.
//! The due list is a read. Preparing one row rechecks eligibility and creates
//! the entire set of missing drafts in a transaction, without issuing a pass.
use super::*;
mod batch;
mod criteria;
pub(super) const BATCH: &str = "form_preparations";
fn invalid_preview() -> ApiError {
    conflict("The patient, visit or packet changed. Refresh forms due.")
}
use axum::extract::Query;
use chrono::{DateTime, Days, Months};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, create, object, transition};
pub(super) const RECORDS: &[&str] = &["form_packets", "form_dispatches", BATCH];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/packets.js",
            asset("text/javascript", include_str!("../static/packets.js")),
        )
        .route("/api/packets/create", post(configure))
        .route("/api/packets/{id}/archive", post(archive))
        .route("/api/packets/due", get(due))
        .route("/api/packets/prepare", post(prepare))
        .route(
            "/packet-batch.js",
            asset("text/javascript", include_str!("../static/packet-batch.js")),
        )
        .route("/api/packets/batch-preview", post(batch::preview))
        .route("/api/packets/batch", post(batch::prepare))
}
fn retire(c: &Connection, id: i64, v: &Value, reason: &str) -> ApiResult<Value> {
    let mut packet = record(c, "form_packets", id)?;
    check_revision(&packet, v)?;
    if packet["status"] != "active" {
        return Err(conflict("The packet has already been retired"));
    }
    transition(
        c,
        "form_packets",
        &mut packet,
        json!({"status":"retired","note":reason}),
    )?;
    Ok(packet)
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
    let out = retire(&tx, id, &v, text(&v, "reason")?)?;
    tx.commit()?;
    Ok(Json(out))
}

fn current_template(c: &Connection, id: i64) -> ApiResult<Value> {
    let template = record(c, "form_templates", id)?;
    let snapshot = record(
        c,
        "form_template_versions",
        integer(&template, "current_version_id")?,
    )?;
    if template["active"] != true
        || snapshot["template_id"] != id
        || !matches!(snapshot["kind"].as_str(), Some("intake" | "consent"))
    {
        return Err(conflict("Choose active intake and consent templates only"));
    }
    Ok(snapshot)
}

async fn configure(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    object(
        &v,
        &[
            "name",
            "audience",
            "frequency",
            "interval",
            "template_ids",
            "on_update",
            "criteria",
            "previous_id",
            "revision",
        ],
    )?;
    let name = text(&v, "name")?;
    if name.len() > 140 || name.chars().any(char::is_control) {
        return Err(bad("Choose a shorter packet name"));
    }
    choice(&v, "audience", &["all", "new", "returning"])?;
    choice(&v, "frequency", &["once", "months", "days", "visit"])?;
    let interval = integer(&v, "interval")?;
    if !match text(&v, "frequency")? {
        "months" => (1..=120).contains(&interval),
        "days" => (1..=3650).contains(&interval),
        _ => interval == 0,
    } || !v["on_update"].is_boolean()
    {
        return Err(bad("Choose a valid form interval and version policy"));
    }
    let ids = v["template_ids"]
        .as_array()
        .filter(|a| (1..=20).contains(&a.len()))
        .ok_or_else(|| bad("Select between one and twenty forms"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut seen = BTreeSet::new();
    for t in ids {
        let id = t.as_i64().ok_or_else(|| bad("Invalid form reference"))?;
        if !seen.insert(id) {
            return Err(bad("Select each form once"));
        }
        current_template(&tx, id)?;
    }
    let criteria = criteria::Rule::validate(&tx, &v)?;
    let version = if !v["previous_id"].is_null() {
        let prior = retire(
            &tx,
            integer(&v, "previous_id")?,
            &v,
            "Replaced by a new packet version",
        )?;
        integer(&prior, "version")? + 1
    } else {
        1
    };
    if list(&tx, "form_packets")?.iter().any(|p| {
        p["status"] == "active"
            && p["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
    }) {
        return Err(conflict("An active packet already has this name"));
    }
    let packet = create(
        &tx,
        "form_packets",
        json!({"name":name,"audience":v["audience"],"frequency":v["frequency"],"interval":interval,
        "template_ids":ids,"criteria":criteria,"on_update":v["on_update"],"version":version,"previous_id":v["previous_id"],"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(packet)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    day: String,
    patient_id: Option<i64>,
}

#[derive(Default)]
struct History {
    forms: Vec<Value>,
    linked: BTreeMap<i64, Option<i64>>,
    first_visit: Option<NaiveDateTime>,
}

pub(super) struct Index {
    histories: BTreeMap<i64, History>,
    schedule: Vec<Value>,
    templates: BTreeMap<i64, Value>,
    packets: Vec<Value>,
    available: BTreeMap<i64, criteria::Subject>,
    criteria: criteria::Context,
    translations: Vec<Value>,
}
impl Index {
    // Loading all signed forms (and drawings) for all patients slows down a
    // single day. Locate the relevant charts before asking for form history.
    pub(super) fn load(c: &Connection, day: NaiveDate, selected: Option<i64>) -> ApiResult<Self> {
        let mut histories = BTreeMap::<i64, History>::new();
        let mut available = BTreeMap::new();
        let mut schedule = Vec::new();
        let mut people = selected.into_iter().collect::<BTreeSet<_>>();
        let appointments = if let Some(id) = selected {
            patient_records(c, "appointments", id)?
        } else {
            list(c, "appointments")?
        };
        let prefix = day.to_string();
        for a in appointments {
            let pid = integer(&a, "patient_id")?;
            if a["status"] == "completed" {
                let h = histories.entry(pid).or_default();
                let start = timestamp(&a, "start")?;
                h.first_visit = Some(h.first_visit.map_or(start, |d| d.min(start)));
            } else if matches!(
                a["status"].as_str(),
                Some("scheduled" | "confirmed" | "arrived" | "seated")
            ) && a["start"].as_str().is_some_and(|s| s.starts_with(&prefix))
            {
                people.insert(pid);
                schedule.push(a);
            }
        }
        histories.retain(|pid, _| people.contains(pid));
        for pid in people {
            let p = record(c, "patients", pid)?;
            if matches!(
                p["status"].as_str(),
                Some("archived" | "deceased" | "inactive")
            ) {
                continue;
            }
            available.insert(pid, criteria::Subject::new(&p));
            let h = histories.entry(pid).or_default();
            h.forms = patient_records(c, "patient_forms", pid)?
                .into_iter()
                .filter(|f| f["correction"].is_null() && f.get("consent").is_none())
                .collect();
            for dispatch in patient_records(c, "form_dispatches", pid)? {
                for id in dispatch["form_ids"]
                    .as_array()
                    .ok_or_else(|| bad("Invalid form assignment"))?
                {
                    h.linked.insert(
                        id.as_i64().ok_or_else(|| bad("Invalid assigned form"))?,
                        dispatch["appointment_id"].as_i64(),
                    );
                }
            }
        }
        schedule.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
        let packets = list(c, "form_packets")?
            .into_iter()
            .filter(|p| p["status"] == "active")
            .collect::<Vec<_>>();
        let mut templates = BTreeMap::new();
        for template in list(c, "form_templates")? {
            if template["active"] == true {
                let id = integer(&template, "id")?;
                let snapshot = record(
                    c,
                    "form_template_versions",
                    integer(&template, "current_version_id")?,
                )?;
                if snapshot["template_id"] == id
                    && matches!(snapshot["kind"].as_str(), Some("intake" | "consent"))
                {
                    templates.insert(id, snapshot);
                }
            }
        }
        let criteria = criteria::Context::load(c, &packets, &schedule)?;
        Ok(Self {
            translations: list(c, translations::KIND)?,
            criteria,
            histories,
            schedule,
            templates,
            packets,
            available,
        })
    }

    fn language(&self, pid: i64, version: &Value) -> Value {
        translations::matching(
            &self.translations,
            &version["id"],
            &self.available[&pid].language,
        )
        .map(translations::summary)
        .unwrap_or(Value::Null)
    }
    fn review(&self, q: &Value, day: NaiveDate) -> ApiResult<&Value> {
        let pid = integer(q, "patient_id")?;
        let stale = invalid_preview;
        let packet = self
            .packets
            .iter()
            .find(|p| p["id"] == q["packet_id"])
            .ok_or_else(stale)?;
        let visit = if q["appointment_id"].is_null() {
            None
        } else {
            let visit = self
                .schedule
                .iter()
                .find(|a| a["id"] == q["appointment_id"] && a["patient_id"] == pid)
                .ok_or_else(stale)?;
            if timestamp(visit, "start")?.date() != day {
                return Err(stale());
            }
            Some(visit)
        };
        let snapshot = self.preview(pid, visit, day, packet)?.ok_or_else(stale)?;
        if snapshot != *q {
            return Err(stale());
        }

        Ok(packet)
    }
    pub(super) fn for_visit(&self, visit: &Value) -> ApiResult<Vec<Value>> {
        let mut rows = vec![];
        let pid = integer(visit, "patient_id")?;
        let day = timestamp(visit, "start")?.date();
        for p in &self.packets {
            if let Some(row) = self.preview(pid, Some(visit), day, p)? {
                rows.push(row);
            }
        }
        Ok(rows)
    }
    fn preview(
        &self,
        pid: i64,
        visit: Option<&Value>,
        at: NaiveDate,
        packet: &Value,
    ) -> ApiResult<Option<Value>> {
        if visit.is_none() && packet["frequency"] == "visit" {
            return Ok(None);
        }
        let Some(person) = self.available.get(&pid) else {
            return Ok(None);
        };
        let empty = History::default();
        let history = self.histories.get(&pid).unwrap_or(&empty);
        let returning = history.first_visit.is_some_and(|d| d.date() <= at);
        if packet["audience"] == "new" && returning
            || packet["audience"] == "returning" && !returning
        {
            return Ok(None);
        }
        let Some(qualification) = self.criteria.matching(packet, pid, person, visit, at)? else {
            return Ok(None);
        };
        let appointment_id = visit.and_then(|v| v["id"].as_i64());
        let mut lines = vec![];
        for id in packet["template_ids"]
            .as_array()
            .ok_or_else(|| bad("Invalid packet templates"))?
        {
            let id = id.as_i64().ok_or_else(|| bad("Invalid template id"))?;
            lines.push(if let Some(t) = self.templates.get(&id) {
                let (mut line, form) = history.evaluate(t, id, packet, at, appointment_id)?;
                if let Some(f) = form {
                    if let Some(t) = f.get("translation") {
                        line["translation"] = translations::summary(t);
                        if line["status"] != "current" && !translations::live(&self.translations, t)
                        {
                            line["status"] = json!("language_review");
                        }
                    }
                } else {
                    let choice = self.language(pid, t);
                    if !choice.is_null() {
                        line["translation"] = choice;
                    }
                }
                line
            } else {
                json!({"template_id":id,"status":"unavailable"})
            });
        }
        Ok(Some(
            json!({"packet_id":packet["id"],"revision":packet["revision"],"patient_id":pid,
            "qualification":qualification,"appointment_id":appointment_id,"start":visit.map(|a|&a["start"]),"day":at,"lines":lines}),
        ))
    }
}
impl History {
    // A correction is an amendment to a prior attestation. It never advances
    // the due date. For a per-visit form the visit link is part of eligibility.
    fn evaluate<'a>(
        &'a self,
        t: &Value,
        id: i64,
        p: &Value,
        day: NaiveDate,
        appointment: Option<i64>,
    ) -> ApiResult<(Value, Option<&'a Value>)> {
        let mut signed = None;
        let mut pending = None;
        for item in &self.forms {
            if item["template_id"] != id {
                continue;
            }
            let linked = self.linked.get(&integer(item, "id")?);
            if p["frequency"] == "visit" && linked != Some(&appointment) {
                continue;
            }
            let current = t["id"] == item["template_snapshot"]["id"];
            if item["status"] == "final" && (current || p["on_update"] == false) {
                let date = DateTime::parse_from_rfc3339(text(item, "finalized_at")?)
                    .map_err(|_| bad("Invalid completion date"))?
                    .with_timezone(&Local)
                    .date_naive();
                if signed.is_none_or(|(d, _)| date >= d) {
                    signed = Some((date, item));
                }
            } else if item["status"] == "draft" && current {
                pending = Some(item);
            }
        }
        let mut next = None;
        if let Some((d, item)) = signed {
            forms::verify(item)?;
            let n = integer(p, "interval")? as u32;
            next = match text(p, "frequency")? {
                "months" => Some(
                    d.checked_add_months(Months::new(n))
                        .ok_or_else(|| bad("Invalid due month"))?,
                ),
                "days" => Some(
                    d.checked_add_days(Days::new(u64::from(n)))
                        .ok_or_else(|| bad("Invalid due day"))?,
                ),
                _ => None,
            };
        }
        let (status, form) = if signed.is_some() && next.is_none_or(|d| d > day) {
            ("current", signed.map(|x| x.1))
        } else if let Some(f) = pending {
            (
                if f["answers"] == json!({}) {
                    "ready"
                } else {
                    "started"
                },
                Some(f),
            )
        } else {
            ("due", None)
        };
        Ok((
            json!({"template_id":id,"version_id":t["id"],"title":t["title"],"version":t["version"],
            "status":status,"last":signed.map(|x|x.0),"next":next,
            "form_id":form.map(|f|&f["id"]),"revision":form.map(|f|&f["revision"])}),
            form,
        ))
    }
}

async fn due(State(db): State<Db>, Query(q): Query<Filter>) -> ApiResult<Json<Value>> {
    let day = canonical_day(&q.day)?;
    let c = lock(&db)?;
    let idx = Index::load(&c, day, q.patient_id)?;
    let mut rows = vec![];
    for a in &idx.schedule {
        rows.extend(idx.for_visit(a)?);
    }
    if let Some(pid) = q.patient_id.filter(|_| rows.is_empty()) {
        for p in &idx.packets {
            if let Some(row) = idx.preview(pid, None, day, p)? {
                rows.push(row);
            }
        }
    }
    let people = rows
        .iter()
        .filter_map(|row| {
            let id = row["patient_id"].as_i64()?;
            Some((id, &idx.available.get(&id)?.preview))
        })
        .collect::<BTreeMap<_, _>>();
    Ok(Json(json!({"day":day,"rows":rows,"people":people})))
}

fn create_reviewed(c: &Connection, patient: &Value, line: &Value) -> ApiResult<Value> {
    let form = forms::start(c, patient, integer(line, "template_id")?)?;
    if form["template_snapshot"]["id"] != line["version_id"]
        || form.get("translation").map(translations::summary).as_ref() != line.get("translation")
    {
        return Err(invalid_preview());
    }
    Ok(form)
}
async fn prepare(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["request_id", "preview"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(result) = cashier::previous(&tx, "form_dispatches", &v)? {
        return Ok(Json(result));
    }
    let q = &v["preview"];
    let day = canonical_day(text(q, "day")?)?;
    let pid = integer(q, "patient_id")?;
    let patient = record(&tx, "patients", pid)?;
    let idx = Index::load(&tx, day, Some(pid))?;
    let packet = idx.review(q, day)?;
    let stale = invalid_preview;
    let mut form_ids = vec![];
    for line in q["lines"].as_array().ok_or_else(stale)? {
        match line["status"].as_str() {
            Some("unavailable") => {
                return Err(conflict(
                    "A required template has been retired. Update the packet.",
                ));
            }
            Some("due") => {
                let draft = create_reviewed(&tx, &patient, line)?;
                form_ids.push(draft["id"].clone());
            }
            _ => {}
        }
    }
    if form_ids.is_empty() {
        return Err(conflict("All forms have already been prepared or signed"));
    }
    let result = create(
        &tx,
        "form_dispatches",
        json!({"packet_id":packet["id"],"patient_id":pid,"name":packet["name"],"version":packet["version"],
        "appointment_id":q["appointment_id"],"day":day,"form_ids":form_ids,"request":v}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
