use super::*;
pub(super) fn permitted(c: &Connection, p: &Value) -> ApiResult<bool> {
    let settings = list(c, "reminder_settings")?
        .into_iter()
        .rev()
        .find(|r| r["patient_id"] == p["id"])
        .unwrap_or(Value::Null);
    Ok(can_receive(p, &settings))
}
fn can_receive(p: &Value, settings: &Value) -> bool {
    reminders::permitted(
        p,
        settings,
        &json!({"channel":"portal","event":"survey"}),
        Local::now().date_naive(),
    )
    .is_ok()
}
fn index(c: &Connection, kind: &str, field: &str) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, kind)?
        .into_iter()
        .map(|x| Ok((integer(&x, field)?, x)))
        .collect()
}
pub(super) struct Board {
    pub forms: BTreeMap<i64, Value>,
    rules: BTreeMap<i64, Value>,
    choices: BTreeMap<i64, Value>,
    adjustments: BTreeMap<i64, Value>,
    stages: BTreeMap<i64, Value>,
    answered: BTreeSet<(i64, i64)>,
    decisions: BTreeMap<i64, Value>,
    now: i64,
}
impl Board {
    pub fn load(c: &Connection) -> ApiResult<Self> {
        Ok(Self {
            forms: latest(c)?,
            rules: rules(c)?,
            choices: index(c, CHOICE, "patient_id")?,
            adjustments: index(c, "reminder_settings", "patient_id")?,
            stages: index(c, departures::EVENT, "appointment_id")?,
            decisions: index(c, DECISION, "invitation_id")?,
            now: Utc::now().timestamp(),
            answered: list(c, RESPONSE)?
                .into_iter()
                .map(|r| Ok((integer(&r, "survey_id")?, integer(&r, "appointment_id")?)))
                .collect::<ApiResult<_>>()?,
        })
    }
    pub fn status(&self, c: &Connection, o: &Value) -> ApiResult<&'static str> {
        let id = integer(o, "id")?;
        let patient = integer(o, "patient_id")?;
        let visit = integer(o, "appointment_id")?;
        let survey = integer(o, "survey_id")?;
        if let Some(result) = self.decisions.get(&id) {
            return Ok(if result["choice"] == "decline" {
                "declined"
            } else {
                "completed"
            });
        }
        if self.answered.contains(&(survey, visit)) {
            return Ok("answered_elsewhere");
        }
        if self.now >= integer(o, "expires")? {
            return Ok("expired");
        }
        if !self
            .rules
            .get(&survey)
            .is_some_and(|r| r["enabled"] == true && r["id"] == o["rule_id"])
            || !self
                .forms
                .get(&survey)
                .is_some_and(|f| f["status"] == "published" && f["id"] == o["edition_id"])
        {
            return Ok("superseded");
        }
        if !self
            .stages
            .get(&visit)
            .is_some_and(|e| e["status"] == "closed" && e["id"] == o["checkout_id"])
        {
            return Ok("reopened");
        }
        if !self
            .choices
            .get(&patient)
            .is_some_and(|x| x["id"] == o["preference_id"] && x["status"] == "allowed")
        {
            return Ok("withdrawn");
        }
        let prefs = self.adjustments.get(&patient).unwrap_or(&Value::Null);
        if !can_receive(&record(c, "patients", patient)?, prefs) {
            return Ok("blocked");
        }
        let a = record(c, "appointments", visit)?;
        if !access::visit(c, visit).is_ok_and(|v| v == o["visit"])
            || office::visit_site(c, &a)?.unwrap_or(Value::Null)["id"] != o["site_id"]
        {
            return Ok("changed");
        }
        Ok(if self.now < integer(o, "opens")? {
            "scheduled"
        } else {
            "available"
        })
    }
}
