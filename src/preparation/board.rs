use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Chart {
    patient: Value,
    records: BTreeMap<&'static str, Vec<Value>>,
    consents: Option<consents::coverage::Index>,
}
struct Check {
    area: &'static str,
    key: String,
    label: String,
    observation: String,
    warning: bool,
    evidence: Value,
    due_on: Option<NaiveDate>,
}
fn check(
    area: &'static str,
    key: &str,
    label: &str,
    observation: String,
    warning: bool,
    evidence: Value,
) -> Check {
    Check {
        area,
        key: key.into(),
        label: label.into(),
        observation,
        warning,
        evidence,
        due_on: None,
    }
}

impl Chart {
    fn rows(&self, kind: &str) -> &[Value] {
        self.records.get(kind).map_or(&[], Vec::as_slice)
    }
    fn pending(&self, kind: &str) -> Vec<&Value> {
        self.rows(kind)
            .iter()
            .filter(|r| r["status"] == "pending")
            .collect()
    }
    fn desk(&self, a: &Value) -> Vec<Check> {
        let p = &self.patient;
        let missing = ["phone", "email"]
            .into_iter()
            .filter(|k| {
                let blank = |v: &Value| v.as_str().is_none_or(|s| s.trim().is_empty());
                blank(&p[*k]) && (*k != "phone" || blank(&p["mobile_phone"]))
            })
            .collect::<Vec<_>>();
        let pending = self.pending("contact_intakes");
        let mut details = vec![];
        if !missing.is_empty() {
            details.push(format!("Missing {}", missing.join(" and ")));
        }
        if !pending.is_empty() {
            details.push(format!("{} contact changes to review", pending.len()));
        }
        if matches!(
            p["status"].as_str(),
            Some("inactive" | "deceased" | "archived")
        ) {
            details.push("Check patient status".into());
        }
        let warning = !details.is_empty();
        let confirmed = a["confirmation"] == "confirmed";
        let present = a["arrived_at"].is_string()
            || matches!(a["status"].as_str(), Some("arrived" | "seated"));
        let label = if present {
            "Patient arrived"
        } else if confirmed {
            "Visit confirmed"
        } else if a["confirmation"] == "declined" {
            "Patient declined"
        } else if a["confirmation"] == "contacted" {
            "Contact recorded, awaiting confirmation"
        } else {
            "Unconfirmed"
        };
        vec![
            check(
                "desk",
                "contact",
                "Contact & intake",
                if warning {
                    details.join(" · ")
                } else {
                    "Phone and email on file".into()
                },
                warning,
                json!([
                    p["phone"],
                    p["mobile_phone"],
                    p["email"],
                    p["status"],
                    pending
                ]),
            ),
            check(
                "desk",
                "confirmation",
                "Confirmation",
                label.into(),
                !present && !confirmed,
                json!([a["confirmation"], a["confirmation_revision"], present]),
            ),
        ]
    }
    fn health(&self, day: NaiveDate) -> Check {
        let last = self.rows("health_reviews").last().unwrap_or(&Value::Null);
        let lists = self.rows("list_reviews").last().unwrap_or(&Value::Null);
        let replaced = self
            .rows("medical_entries")
            .iter()
            .filter_map(|e| e["previous_id"].as_i64())
            .collect::<BTreeSet<_>>();
        let ids = self
            .rows("medical_entries")
            .iter()
            .filter_map(|e| e["id"].as_i64())
            .filter(|id| !replaced.contains(id))
            .collect::<Vec<_>>();
        let submitted = self.pending("health_intakes");
        let mut lines = vec![];
        if !submitted.is_empty() {
            lines.push(format!(
                "{} patient submissions awaiting review",
                submitted.len()
            ));
        }
        if last.is_null() {
            lines.push("No health review on file".into());
        }
        if lists.is_null() {
            lines.push("Lists awaiting review".into());
        } else if lists["entry_ids"] != json!(ids) || lists["health_review_id"] != last["id"] {
            lines.push("Lists or history changed".into());
        } else if lists["next_date"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s <= day.to_string().as_str())
        {
            lines.push("List review due by this visit".into());
        }
        let warning = !lines.is_empty();
        if !warning {
            lines.push(format!(
                "History reviewed {} · lists reviewed {}",
                last["reviewed_on"].as_str().unwrap_or(""),
                lists["service_date"].as_str().unwrap_or("")
            ));
        }
        check(
            "care",
            "history",
            "Health history & lists",
            lines.join(" · "),
            warning,
            json!([
                submitted,
                last["id"],
                lists["id"],
                ids,
                self.patient["medical_alerts"]
            ]),
        )
    }
    fn clinical(
        &self,
        a: &Value,
        day: NaiveDate,
        packets: &packets::Index,
    ) -> ApiResult<Vec<Check>> {
        let assignments = packets.for_visit(a)?;
        let lines = assignments
            .iter()
            .flat_map(|r| r["lines"].as_array().into_iter().flatten())
            .collect::<Vec<_>>();
        let missing = lines.iter().filter(|r| r["status"] != "current").count();
        let forms = if lines.is_empty() {
            "No automatic form requirements".into()
        } else {
            format!("{missing} of {} packet items outstanding", lines.len())
        };
        let ids = a["procedure_ids"].as_array().map_or(&[][..], Vec::as_slice);
        let services = self
            .rows("procedures")
            .iter()
            .filter(|s| ids.contains(&s["id"]))
            .collect::<Vec<_>>();
        let count = services.len();
        let service_info = if count == 0 {
            "No services attached".into()
        } else {
            services
                .iter()
                .map(|p| {
                    format!(
                        "{}{}",
                        p["code"].as_str().unwrap_or(""),
                        p["tooth"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .map(|s| format!(" #{s}"))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let discrepancy = count == 0
            || count != ids.len()
            || services
                .iter()
                .any(|p| !matches!(p["status"].as_str(), Some("planned" | "accepted")));
        let labs = self
            .rows("lab_cases")
            .iter()
            .filter(|l| l["appointment_id"] == a["id"] && l["status"] != "cancelled")
            .collect::<Vec<_>>();
        let ready = labs
            .iter()
            .filter(|l| {
                l["status"] == "delivered"
                    || l["status"] == "received" && l["quality"] == "approved"
            })
            .count();
        let lab_info = if labs.is_empty() {
            "No lab orders linked to this visit".into()
        } else {
            format!(
                "{ready} of {} orders delivered or received and approved",
                labs.len()
            )
        };
        Ok(vec![
            check(
                "care",
                "forms",
                "Form packets",
                forms,
                missing > 0,
                json!(assignments),
            ),
            self.health(day),
            check(
                "care",
                "services",
                "Attached care",
                service_info,
                discrepancy,
                json!([ids, services]),
            ),
            check(
                "care",
                "lab",
                "Lab orders",
                lab_info,
                ready != labs.len(),
                json!(labs),
            ),
        ])
    }
    fn account(&self) -> ApiResult<Check> {
        let entries = self.rows("ledger");
        let mut total = 0_i64;
        for entry in entries {
            total = total
                .checked_add(integer(entry, "amount_cents")?)
                .ok_or_else(|| bad("Review the balance."))?;
        }
        let info = match total.cmp(&0) {
            std::cmp::Ordering::Equal => "No current balance",
            std::cmp::Ordering::Greater => "Positive balance · review the account",
            std::cmp::Ordering::Less => "Patient credit on file",
        };
        Ok(check(
            "account",
            "balance",
            "Account review",
            info.into(),
            total > 0,
            json!([entries.last().map(|r| &r["id"]), total]),
        ))
    }
    fn status(&self, a: &Value, role: &str, item: Check) -> Value {
        let history = self
            .rows(EVENT)
            .iter()
            .filter(|e| {
                e["appointment_id"] == a["id"] && e["key"] == item.key && e["area"] == item.area
            })
            .collect::<Vec<_>>();
        let last = history.last().copied().unwrap_or(&Value::Null);
        let task = self
            .rows("tasks")
            .iter()
            .find(|t| t["id"] == last["task_id"]);
        let evidence = sha256_hex(
            &json!([
                a["id"],
                a["patient_id"],
                a["start"],
                a["end"],
                a["provider"],
                a["operatory"],
                a["visit_type"],
                a["reason"],
                item.key,
                item.area,
                item.evidence,
                item.warning,
                item.observation
            ])
            .to_string(),
        );
        let current = last["evidence"] == evidence;
        let status = if last.is_null() {
            "pending"
        } else if !current {
            "changed"
        } else if last["status"] == "assign" && task.is_some_and(|t| t["status"] == "open") {
            "assigned"
        } else if last["status"] == "review" || last["status"] == "exception" {
            if task.is_some_and(|t| t["status"] == "open") {
                "changed"
            } else {
                last["status"].as_str().unwrap_or("pending")
            }
        } else {
            "pending"
        };
        let summary=task.map(|t|json!({"id":t["id"],"revision":t["revision"],"assignee":t["assignee"],"status":t["status"],"priority":t["priority"],"due_date":t["due_date"]}));
        let digest = sha256_hex(&json!([evidence, last["id"], summary, role]).to_string());
        json!({"key":item.key,"area":item.area,"label":item.label,"warning":item.warning,"observation":item.observation,"evidence":evidence,"digest":digest,
    "due_on":item.due_on,"status":status,"task":summary,"can_review":can_review(role,item.area),
    "history":history.iter().filter(|_|role=="read_only"||can_review(role,item.area)).map(|r|json!({"id":r["id"],"name":r["recorded_by"]["name"],"at":r["created_at"],"note":r["note"],"start":r["start"],"status":r["status"],"observation":r["observation"],"assignee":r["assignee"],"due_date":r["due_date"]})).collect::<Vec<_>>()})
    }
}

fn insurance(
    index: &insurance_verification::ScheduleIndex,
    pid: i64,
    day: NaiveDate,
) -> ApiResult<Check> {
    let checks = index.checks(pid, day)?;
    let eligible = checks
        .iter()
        .filter(|c| c["eligibility"] == "verified")
        .count();
    let benefits = checks
        .iter()
        .filter(|c| c["benefits"] == "verified")
        .count();
    let info = if checks.is_empty() {
        "No active enrollment · confirm self-pay or coverage".into()
    } else {
        format!(
            "Enrollments {} · Eligibility verified {eligible} · Benefits verified {benefits}",
            checks.len()
        )
    };
    Ok(check(
        "coverage",
        "coverage",
        "Insurance checks",
        info,
        checks.is_empty() || eligible != checks.len() || benefits != checks.len(),
        json!(checks),
    ))
}

pub(super) fn for_day(c: &Connection, day: NaiveDate, role: &str) -> ApiResult<Vec<Value>> {
    let prefix = day.to_string();
    let mut visits = vec![];
    let mut patients = BTreeMap::<i64, Chart>::new();
    for mut a in list(c, "appointments")? {
        if active(&a)
            && a["status"] != "completed"
            && a["start"].as_str().is_some_and(|d| d.starts_with(&prefix))
        {
            defaults("appointments", &mut a);
            patients.entry(integer(&a, "patient_id")?).or_default();
            visits.push(a);
        }
    }
    if visits.is_empty() {
        return Ok(vec![]);
    }
    visits.sort_by(|a, b| {
        a["start"]
            .as_str()
            .cmp(&b["start"].as_str())
            .then(a["id"].as_i64().cmp(&b["id"].as_i64()))
    });
    let care = can_view(role, "care");
    let cover = can_view(role, "coverage");
    let account = can_view(role, "account");
    let mut kinds = vec![EVENT, "tasks", "contact_intakes"];
    if care {
        kinds.extend([
            "procedures",
            "health_reviews",
            "health_intakes",
            "medical_entries",
            "list_reviews",
            "lab_cases",
        ]);
    }
    if account {
        kinds.push("ledger");
    }
    for k in kinds {
        for r in list(c, k)? {
            if let Some(chart) = r["patient_id"]
                .as_i64()
                .and_then(|id| patients.get_mut(&id))
            {
                chart.records.entry(k).or_default().push(r);
            }
        }
    }
    for (pid, chart) in &mut patients {
        chart.patient = record(c, "patients", *pid)?;
        if care {
            chart.consents = Some(consents::coverage::Index::load(c, *pid)?);
        }
    }
    let insurance_index = cover
        .then(|| insurance_verification::ScheduleIndex::load(c))
        .transpose()?;
    let packet_index = care
        .then(|| packets::Index::load(c, day, None))
        .transpose()?;
    let mut rows = vec![];
    let rules = templates::current(c)?;
    let consent_rules = if care {
        consents::rules::Policy::load(c)?
    } else {
        vec![]
    };
    for a in &visits {
        let pid = integer(a, "patient_id")?;
        let chart = &patients[&pid];
        let mut checks = chart.desk(a);
        if let Some(index) = &insurance_index {
            checks.push(insurance(index, pid, day)?);
        }
        if let Some(index) = &packet_index {
            checks.extend(chart.clinical(a, day, index)?);
            if let Some(consent) = &chart.consents
                && let Some(summary) =
                    consent.visit(a, &chart.patient, chart.rows("procedures"), &consent_rules)?
            {
                checks.push(check(
                    "care",
                    "consents",
                    "Procedure consents",
                    summary.text,
                    summary.warning,
                    summary.evidence,
                ));
            }
        }
        if account {
            checks.push(chart.account()?);
        }
        for (id, rule) in &rules {
            let def = &rule["definition"];
            if rule["status"] != "active"
                || (!def["visit_type_id"].is_null() && def["visit_type_id"] != a["visit_type_id"])
            {
                continue;
            }
            let area = templates::area(def)?;
            if role != "read_only" && !can_review(role, area) {
                continue;
            }
            let mut manual = check(
                area,
                &format!("office-{id}"),
                text(def, "label")?,
                text(def, "instruction")?.into(),
                false,
                rule["id"].clone(),
            );
            manual.due_on = Some(
                day.checked_sub_days(chrono::Days::new(integer(def, "lead_days")? as u64))
                    .ok_or_else(|| bad("Review the preparation date."))?,
            );
            checks.push(manual);
        }
        let steps = checks
            .into_iter()
            .map(|x| chart.status(a, role, x))
            .collect::<Vec<_>>();
        let other = chart
            .rows("tasks")
            .iter()
            .filter(|t| {
                t["status"] == "open"
                    && t["preparation"]["appointment_id"] == a["id"]
                    && (role == "read_only"
                        || t["preparation"]["area"]
                            .as_str()
                            .is_some_and(|area| can_review(role, area)))
                    && !steps.iter().any(|s| s["task"]["id"] == t["id"])
            })
            .map(|t| &t["id"])
            .collect::<Vec<_>>();
        rows.push(json!({"other_tasks":other,"id":a["id"],"patient_id":pid,"name":chart.patient["name"],"start":a["start"],"end":a["end"],"provider":a["provider"],"operatory":a["operatory"],
     "visit_type":a["visit_type"]["name"],"confirmation":a["confirmation"],"steps":steps}));
    }
    Ok(rows)
}
