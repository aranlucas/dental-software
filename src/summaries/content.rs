//! Construct the patient-facing projection field by field. Only exact,
//! server-recorded visit links contribute to visit-specific care. Do not
//! guess a link from dates or add staff notes, prices or contact history.
use super::*;
use std::collections::BTreeSet;
const LISTS: &[&str] = &["allergy", "condition", "medication"];
const SECTIONS: &[&str] = &[
    "visits",
    "completed",
    "vitals",
    "accepted",
    "upcoming",
    "allergy",
    "condition",
    "medication",
    "instructions",
];
struct Scope {
    pid: i64,
    appointment: Option<i64>,
    from: Option<NaiveDate>,
    through: NaiveDate,
    as_of: NaiveDate,
    fields: BTreeSet<String>,
    performers: bool,
}
impl Scope {
    fn new(c: &Connection, v: &Value, as_of: NaiveDate) -> ApiResult<Self> {
        let pid = integer(v, "patient_id")?;
        let mut through = as_of;
        let mut from = None;
        let mut appointment = None;
        if !v["appointment_id"].is_null() {
            if !optional(v, "from")?.is_empty() || !optional(v, "through")?.is_empty() {
                return Err(bad("Choose one completed appointment or a date range."));
            }
            let id = integer(v, "appointment_id")?;
            let visit = on_patient(c, pid, "appointments", id)?;
            through = timestamp(&visit, "start")?.date();
            if visit["status"] != "completed" || through > as_of {
                return Err(conflict("Choose a completed appointment through today."));
            }
            from = Some(through);
            appointment = Some(id);
        } else {
            let start = optional(v, "from")?;
            if !start.is_empty() {
                from = Some(canonical_day(start)?)
            }
            let end = optional(v, "through")?;
            if !end.is_empty() {
                through = canonical_day(end)?
            }
            if through > as_of || from.is_some_and(|d| d > through) {
                return Err(bad("Check the history dates. End on or before today."));
            }
        }
        let mut fields = BTreeSet::new();
        for raw in v["sections"]
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(|| bad("Choose at least one summary section."))?
        {
            let k = raw.as_str().unwrap_or("");
            if !SECTIONS.contains(&k) || !fields.insert(k.to_owned()) {
                return Err(bad("Select only available sections, once each."));
            }
        }
        let performers = v["performers"] == true;
        if v.get("performers").is_some_and(|x| !x.is_boolean())
            || performers && !fields.contains("vitals")
        {
            return Err(bad(
                "Choose vital signs before including verified performer names.",
            ));
        }
        Ok(Self {
            performers,
            pid,
            appointment,
            from,
            through,
            as_of,
            fields,
        })
    }
    fn accepts(&self, day: NaiveDate, link: &Value) -> bool {
        if let Some(id) = self.appointment {
            return *link == id;
        }
        self.from.is_none_or(|f| day >= f) && day <= self.through
    }
    fn has(&self, key: &str) -> bool {
        self.fields.contains(key)
    }
    fn medical(&self, c: &Connection, d: &mut Value, src: &mut Value) -> ApiResult<()> {
        if !LISTS.iter().any(|k| self.has(k)) {
            return Ok(());
        }
        let context = medical::context(c, self.pid)?;
        let stale = || conflict("Review and sign the current medical lists before including them.");
        let id = context["review_id"].as_i64().ok_or_else(stale)?;
        let r = on_patient(c, self.pid, "list_reviews", id)?;
        if context["entry_ids"] != r["entry_ids"] {
            return Err(stale());
        }
        care::current_review(c, &r)?;
        let entries = medical::latest(c, self.pid)?;
        src["medical"] = context;
        for &k in LISTS.iter().filter(|k| self.has(k)) {
            let items = entries
                .iter()
                .filter(|e| e["status"] == "active" && e["category"] == k)
                .map(|e| {
                    let mut pick = json!({"title":e["title"],"started_on":e["started_on"]});
                    if k == "allergy" {
                        pick["reaction"] = e["reaction"].clone();
                        pick["severity"] = e["severity"].clone();
                    }
                    pick
                })
                .collect::<Vec<_>>();
            d[k] = json!({"reviewed_on":r["service_date"],"result":r["findings"][k],"items":items});
        }
        Ok(())
    }
    fn visits(&self, c: &Connection, d: &mut Value, src: &mut Value) -> ApiResult<()> {
        if !self.has("visits") && !self.has("upcoming") && self.appointment.is_none() {
            return Ok(());
        }
        let mut visits = vec![];
        let mut upcoming = vec![];
        let mut ids = vec![];
        let mut choices = vec![];
        for a in list(c, "appointments")?
            .iter()
            .filter(|a| a["patient_id"] == self.pid && active(a))
        {
            let day = timestamp(a, "start")?.date();
            let selected = a["status"] == "completed"
                && (self.has("visits") || self.appointment.is_some())
                && self.accepts(day, &a["id"]);
            let future = self.has("upcoming") && a["status"] != "completed" && day > self.as_of;
            if !selected && !future {
                continue;
            }
            let site = office::visit_site(c, a)?;
            let view = json!({"start":a["start"],"end":a["end"],"provider":a["provider"],"office":site.as_ref().map(|s|&s["name"])});
            if selected {
                if self.appointment.is_some() {
                    d["encounter"] = view.clone()
                }
                visits.push(view);
                ids.push(a["id"].clone());
            } else {
                upcoming.push(view);
                choices.push(a["id"].clone());
            }
        }
        if self.appointment.is_some() && visits.len() != 1 {
            return Err(conflict("Review the appointment linked to this summary."));
        }
        if self.has("visits") || self.appointment.is_some() {
            src["visits"] = json!(ids);
            if self.appointment.is_none() {
                visits.sort_by(|a, b| b["start"].as_str().cmp(&a["start"].as_str()));
                d["visits"] = json!(visits);
            }
        }
        if self.has("upcoming") {
            upcoming.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
            d["upcoming"] = json!(upcoming);
            src["upcoming"] = json!(choices);
        }
        Ok(())
    }
    fn vitals(&self, c: &Connection, d: &mut Value, src: &mut Value) -> ApiResult<()> {
        if !self.has("vitals") {
            return Ok(());
        }
        let mut items = vec![];
        let mut ids = vec![];
        let chart = list(c, "vital_signs")?
            .into_iter()
            .filter(|v| v["patient_id"] == self.pid)
            .collect::<Vec<_>>();
        let replaced = chart
            .iter()
            .filter_map(|v| v["supersedes_id"].as_i64())
            .collect::<BTreeSet<_>>();
        let catalog = vitals::catalog();
        for v in chart {
            if v["status"] != "signed"
                || replaced.contains(&integer(&v, "id")?)
                || !self.accepts(date(&v, "service_date")?, &v["appointment_id"])
            {
                continue;
            }
            let mut measures = vec![];
            for metric in catalog.as_array().into_iter().flatten() {
                let key = text(metric, "key")?;
                let r = &v["readings"][key];
                if !r.is_null() {
                    measures.push(json!({"key":key,"title":metric["title"],"value":r["value"],"unit":r["unit"],"calculated":r["calculated"]==true}));
                }
            }
            if let Some(bmi) = v["readings"]
                .get("bmi")
                .filter(|_| !measures.iter().any(|m| m["key"] == "bmi"))
            {
                measures.push(json!({"key":"bmi","title":"BMI","value":bmi["value"],"unit":bmi["unit"],"calculated":true}));
            }
            let mut row = json!({"day":v["service_date"],"time":v["time"],"context":v["context"],"readings":measures});
            if self.performers {
                row["performer"] = json!(text(&v, "provider")?)
            }
            items.push(row);
            ids.push(v["id"].clone());
        }
        items.sort_by(|a, b| {
            b["day"]
                .as_str()
                .cmp(&a["day"].as_str())
                .then_with(|| b["time"].as_str().cmp(&a["time"].as_str()))
        });
        d["vitals"] = json!(items);
        src["vitals"] = json!(ids);
        Ok(())
    }
    fn care(&self, c: &Connection, input: &Value, d: &mut Value, src: &mut Value) -> ApiResult<()> {
        let chosen = input["instruction_ids"]
            .as_array()
            .filter(|a| a.len() <= 10)
            .ok_or_else(|| bad("Select up to ten signed handouts."))?;
        if self.has("instructions") == chosen.is_empty() {
            return Err(bad(
                "Choose the instructions section and the specific signed copies together.",
            ));
        }
        if !self.has("completed") && !self.has("accepted") && chosen.is_empty() {
            return Ok(());
        }
        let mut done = BTreeSet::new();
        let mut planned = vec![];
        let mut services = vec![];
        let mut future = vec![];
        for p in list(c, "procedures")?
            .iter()
            .filter(|p| p["patient_id"] == self.pid)
        {
            let finished = p["status"] == "completed";
            if !finished && (!self.has("accepted") || p["status"] != "accepted") {
                continue;
            }
            let mut line = json!({"code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"]});
            if finished {
                let day = clinical_history::clinical_day(text(p, "completed_at")?)
                    .ok_or_else(|| bad("Check the completion date in the chart."))?;
                if !self.accepts(day, &p["completed_visit_id"]) {
                    continue;
                }
                line["day"] = json!(day);
                line["provider"] = p["provider"].clone();
                done.insert(integer(p, "id")?);
                services.push(line);
            } else {
                planned.push(p["id"].clone());
                future.push(line);
            }
        }
        if self.has("completed") {
            services.sort_by(|a, b| b["day"].as_str().cmp(&a["day"].as_str()));
            d["completed"] = json!(services);
            src["completed"] = json!(done);
        }
        if self.has("accepted") {
            d["accepted"] = json!(future);
            src["accepted"] = json!(planned)
        }
        if chosen.is_empty() {
            return Ok(());
        }
        let mut handouts = vec![];
        let mut seen = BTreeSet::new();
        for raw in chosen {
            let id = raw
                .as_i64()
                .filter(|id| seen.insert(*id))
                .ok_or_else(|| bad("Select each handout once."))?;
            let h = on_patient(c, self.pid, aftercare::LETTER, id)?;
            if h["status"] != "signed"
                || h["patient_name"] != d["patient"]["name"]
                || h["procedure_ids"].as_array().is_none_or(|a| {
                    a.is_empty()
                        || a.iter()
                            .any(|key| key.as_i64().is_none_or(|n| !done.contains(&n)))
                })
            {
                return Err(conflict(
                    "Select current signed instructions for services in this summary’s history or appointment.",
                ));
            }
            handouts.push(json!({"day":h["service_date"],"title":h["title"],"provider":h["provider"],"language":h["language"],"body":h["body"]}));
        }
        src["instructions"] = json!(seen);
        d["instructions"] = json!(handouts);
        Ok(())
    }
}
fn clean<'a>(v: &'a Value, k: &str, limit: usize, required: bool) -> ApiResult<&'a str> {
    let s = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if s.chars().count() > limit
        || s.chars().any(|c| {
            c.is_control()
                && !(matches!(k, "message" | "next_steps") && matches!(c, '\t' | '\n' | '\r'))
        })
    {
        return Err(bad(&format!(
            "Check {k}. Use up to {limit} characters and plain text."
        )));
    }
    Ok(s)
}
pub(super) fn build(c: &Connection, q: &Value, as_of: NaiveDate) -> ApiResult<Value> {
    object(
        q,
        &[
            "patient_id",
            "appointment_id",
            "from",
            "through",
            "sections",
            "performers",
            "instruction_ids",
            "title",
            "message",
            "next_steps",
            "contact",
            "office",
        ],
    )?;
    let scope = Scope::new(c, q, as_of)?;
    let p = record(c, "patients", scope.pid)?;
    if p["status"] != "active" {
        return Err(conflict(
            "Review the chart status before signing or sharing a summary.",
        ));
    }
    if !q["office"].is_boolean() {
        return Err(bad("Choose whether to include office contact information."));
    }
    let mut doc = json!({
      "title":clean(q,"title",120,true)?,"patient":{"name":text(&p,"name")?,"dob":p["dob"]},
      "as_of":as_of,"from":scope.from,"through":scope.through,"message":clean(q,"message",6000,true)?,
      "next_steps":clean(q,"next_steps",4000,false)?,"contact":clean(q,"contact",300,false)?
    });
    if q["office"] == true {
        let office = office::portal_contact(c)?;
        if office.is_null() {
            return Err(conflict(
                "Set up a practice profile before including office details.",
            ));
        }
        doc["office"] = json!({"name":office["name"],"phone":office["phone"],"email":office["email"],"address":office["address"]});
    }
    let mut sources = json!({});
    scope.visits(c, &mut doc, &mut sources)?;
    scope.care(c, q, &mut doc, &mut sources)?;
    scope.vitals(c, &mut doc, &mut sources)?;
    scope.medical(c, &mut doc, &mut sources)?;
    if doc.to_string().len() > 350_000 {
        return Err(bad(
            "Choose a shorter period or fewer sections for one patient copy.",
        ));
    }
    let digest = sha256_hex(&json!([q, doc, sources]).to_string());
    Ok(json!({"document":doc,"sources":sources,"source_digest":digest}))
}
