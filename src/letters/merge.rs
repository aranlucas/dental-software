use super::*;
pub(super) fn expand(raw: &str, fields: &Value) -> ApiResult<String> {
    const TAGS: &[&str] = &[
        "name",
        "greeting",
        "first_name",
        "last_name",
        "today",
        "staff",
        "provider",
        "practice",
        "phone",
        "office_address",
        "office_email",
        "appointment_date",
        "appointment_time",
        "appointment_provider",
        "recall_date",
        "recall_type",
    ];
    substitute(raw, fields, TAGS)
}
pub(crate) fn campaign_text(raw: &str, fields: &Value) -> ApiResult<String> {
    substitute(
        raw,
        fields,
        &[
            "name",
            "greeting",
            "first_name",
            "last_name",
            "practice",
            "phone",
            "office_email",
        ],
    )
}
fn substitute(raw: &str, fields: &Value, allowed: &[&str]) -> ApiResult<String> {
    let mut tail = raw;
    let mut text = String::new();
    while let Some((prefix, rest)) = tail.split_once('{') {
        if prefix.contains('}') {
            return Err(bad("Remove unmatched closing braces."));
        }
        text.push_str(prefix);
        let (key, next) = rest
            .split_once('}')
            .ok_or_else(|| bad("Close each letter field with a brace."))?;
        if !allowed.contains(&key) {
            return Err(bad("Choose a supported field from the editor."));
        }
        if !fields.is_null() {
            let value = fields[key]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| conflict(&format!("No current value for {{{key}}}.")))?;
            text.push_str(value);
        }
        if text.len() > 48000 {
            return Err(conflict(
                "This personalized letter is too long. Shorten its fields.",
            ));
        }
        tail = next;
    }
    if tail.contains('}') {
        return Err(bad("Remove unmatched closing braces."));
    }
    text.push_str(tail);
    if text.chars().count() > 9600 {
        return Err(conflict(
            "Keep each completed letter under 9,600 characters.",
        ));
    }
    Ok(text)
}
pub(super) struct Context {
    profile: Value,
    appointments: BTreeMap<i64, Value>,
    recalls: BTreeMap<i64, Value>,
    settings: BTreeMap<i64, Value>,
    held: BTreeSet<i64>,
    treatment: BTreeSet<i64>,
    day: NaiveDate,
}
impl Context {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let day = Local::now().date_naive();
        let mut ctx = Self {
            profile: list(c, "office_profiles")?.pop().unwrap_or_default(),
            appointments: BTreeMap::new(),
            recalls: BTreeMap::new(),
            settings: BTreeMap::new(),
            held: BTreeSet::new(),
            treatment: BTreeSet::new(),
            day,
        };
        let holds = retention::holds(c, day)?;
        for a in list(c, "appointments")? {
            if a["status"] != "scheduled" || timestamp(&a, "start")?.date() < day {
                continue;
            }
            let id = integer(&a, "patient_id")?;
            if ctx
                .appointments
                .get(&id)
                .is_none_or(|r| r["start"].as_str() > a["start"].as_str())
            {
                ctx.appointments.insert(id, a);
            }
        }
        for r in list(c, "recalls")? {
            let id = integer(&r, "patient_id")?;
            if holds.contains(&integer(&r, "id")?) {
                ctx.held.insert(id);
            }
            if r["status"] == "due"
                && ctx
                    .recalls
                    .get(&id)
                    .is_none_or(|old| old["due_date"].as_str() > r["due_date"].as_str())
            {
                ctx.recalls.insert(id, r);
            }
        }
        for pref in list(c, "reminder_settings")? {
            ctx.settings.insert(integer(&pref, "patient_id")?, pref);
        }
        for row in unbooked::outreach::queue(c, day, None)? {
            let id = integer(&row, "patient_id")?;
            if row["status"] == "stopped" {
                ctx.held.insert(id);
            }
            if row["available"] == true {
                ctx.treatment.insert(id);
            }
        }
        Ok(ctx)
    }
    pub(super) fn copy(
        &self,
        p: &Value,
        d: &Value,
        author: &Value,
        issue: NaiveDate,
    ) -> ApiResult<Value> {
        let id = integer(p, "id")?;
        if self.held.contains(&id) {
            return Err(conflict("Contact is on hold. Review outreach preferences."));
        }
        let settings = self.settings.get(&id).unwrap_or(&Value::Null);
        let source = text(d, "purpose")?;
        let both = format!("{}\n{}", text(d, "subject")?, text(d, "body")?);
        let appointment = source == "appointment" || both.contains("{appointment_");
        let recall = source == "recall" || both.contains("{recall_");
        let rule = |event: &str| json!({"channel":"letter","event":event});
        reminders::permitted(p, settings, &rule("followup"), self.day)?;
        if appointment {
            reminders::permitted(p, settings, &rule("appointment"), self.day)?;
            if !self.appointments.contains_key(&id) {
                return Err(conflict("No upcoming scheduled appointment."));
            }
        }
        if recall || source == "treatment" {
            reminders::permitted(p, settings, &rule("recall"), self.day)?;
        }
        if recall && !self.recalls.contains_key(&id) {
            return Err(conflict("No open recall."));
        }
        if source == "treatment" && !self.treatment.contains(&id) {
            return Err(conflict("No open treatment ready for contact."));
        }
        let address = if d["method"] == "mail" {
            Some(reminders::recipient(
                p,
                settings,
                &rule("followup"),
                self.day,
            )?)
        } else {
            None
        };
        let visit = self.appointments.get(&id).unwrap_or(&Value::Null);
        let next = self.recalls.get(&id).unwrap_or(&Value::Null);
        let when = if appointment {
            Some(timestamp(visit, "start")?)
        } else {
            None
        };
        let greeting = ["preferred_name", "first_name", "name"]
            .into_iter()
            .find_map(|key| p[key].as_str().filter(|x| !x.trim().is_empty()));
        let fields = json!({"today":issue,"name":p["name"],"greeting":greeting,"first_name":p["first_name"],"last_name":p["last_name"],
       "provider":p["primary_provider"],"staff":author["name"],"practice":self.profile["name"],"phone":self.profile["phone"],
       "office_address":self.profile["address"],"office_email":self.profile["email"],"appointment_provider":visit["provider"],
       "appointment_date":when.map(|v|v.date()),"appointment_time":when.map(|v|v.format("%H:%M").to_string()),
       "recall_date":next["due_date"],"recall_type":next["kind"]});
        let subject = expand(text(d, "subject")?, &fields)?;
        if subject.chars().count() > 240 || subject.chars().any(char::is_control) {
            return Err(conflict(
                "Check the completed subject length and line breaks.",
            ));
        }
        let lines = if address.is_some() {
            vec![
                p["address"].as_str().unwrap_or_default().to_owned(),
                p["address2"].as_str().unwrap_or_default().to_owned(),
                ["city", "region", "postal_code"]
                    .into_iter()
                    .filter_map(|k| p[k].as_str().filter(|s| !s.is_empty()))
                    .collect::<Vec<_>>()
                    .join(" "),
            ]
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
        } else {
            vec![]
        };
        Ok(
            json!({"patient_id":id,"name":p["name"],"address":address,"lines":lines,"issued":issue,"author":author,"method":d["method"],
      "subject":subject,"body":expand(text(d,"body")?,&fields)?,"purpose":source,
      "practice":{"name":self.profile["name"],"phone":self.profile["phone"],"address":self.profile["address"],"email":self.profile["email"],"show_letterhead":self.profile["show_letterhead"],"footer":self.profile["footer"]},
      "appointment_id":appointment.then_some(&visit["id"]),"recall_id":recall.then_some(&next["id"])}),
        )
    }
}
