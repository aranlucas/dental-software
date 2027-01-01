use super::*;

pub(super) struct Book {
    pub(super) day: NaiveDate,
    pub(super) patients: BTreeMap<i64, Value>,
    pub(super) members: BTreeMap<i64, Vec<i64>>,
    pub(super) accounts: BTreeMap<i64, Value>,
    prefs: BTreeMap<i64, Value>,
    homes: BTreeMap<i64, Value>,
    reminders: BTreeMap<i64, Value>,
    holds: BTreeMap<i64, Value>,
    last: BTreeMap<i64, NaiveDate>,
    personal: BTreeMap<i64, i64>,
    pub(super) latest_family: BTreeMap<i64, i64>,
    pub(super) portions: BTreeMap<i64, Value>,
    pub(super) messages: Vec<Value>,
    pub(super) missed: BTreeMap<i64, i64>,
}

fn latest(c: &Connection, k: &str) -> ApiResult<BTreeMap<i64, Value>> {
    let mut map = BTreeMap::new();
    for v in list(c, k)? {
        map.insert(integer(&v, "patient_id")?, v);
    }
    Ok(map)
}
const BUCKETS: [&str; 4] = [
    "current_cents",
    "days_31_60_cents",
    "days_61_90_cents",
    "days_91_plus_cents",
];
pub(super) fn add(a: i64, b: i64) -> ApiResult<i64> {
    a.checked_add(b)
        .ok_or_else(|| bad("Total exceeds the billing range."))
}
fn issued(v: &Value) -> ApiResult<NaiveDate> {
    let as_of = date(v, "as_of")?;
    let created = v["created_at"]
        .as_str()
        .and_then(|x| chrono::DateTime::parse_from_rfc3339(x).ok())
        .map(|s| s.with_timezone(&Local).date_naive());
    Ok(as_of.max(created.unwrap_or(as_of)))
}
fn stamp(dates: &mut BTreeMap<i64, NaiveDate>, pid: i64, d: NaiveDate) {
    dates
        .entry(pid)
        .and_modify(|s| *s = (*s).max(d))
        .or_insert(d);
}
impl Book {
    pub(super) fn load(c: &Connection, day: NaiveDate) -> ApiResult<Self> {
        let mut patients = BTreeMap::new();
        let mut members: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        for mut p in list(c, "patients")? {
            defaults("patients", &mut p);
            let pid = integer(&p, "id")?;
            let head = p["guarantor_id"].as_i64().unwrap_or(pid);
            members.entry(head).or_default().push(pid);
            patients.insert(pid, p);
        }
        let accounts = accounts::grouped(c, patients.keys().copied(), day)?;
        let mut last = BTreeMap::new();
        let mut personal = BTreeMap::new();
        for v in list(c, "statements")? {
            personal.insert(integer(&v, "patient_id")?, integer(&v, "id")?);
            stamp(&mut last, integer(&v, "patient_id")?, issued(&v)?);
        }
        let mut latest_family = BTreeMap::new();
        let withdrawn = handling::withdrawn(c)?;
        for v in list(c, COPY)? {
            let id = integer(&v, "id")?;
            if withdrawn.contains(&id) {
                continue;
            }
            for pid in handling::covered(&v)? {
                stamp(&mut last, pid, issued(&v)?);
                latest_family.insert(pid, id);
            }
        }
        let sources = portions::Sources::load(c)?;
        let mut portions = BTreeMap::new();
        let mut missed = BTreeMap::new();
        for (id, person) in &patients {
            if let Some(mut v) = sources.reconcile(c, person, &accounts[id])? {
                // Keep statement evidence comparable with saved copies. The
                // selected message is checked independently before printing.
                if let Some(p) = v["amounts"].as_object_mut()
                    && let Some(n) = p.remove("missed").and_then(|x| x.as_i64())
                {
                    missed.insert(*id, n);
                }
                portions.insert(*id, v);
            }
        }
        Ok(Self {
            day,
            patients,
            members,
            accounts,
            last,
            personal,
            latest_family,
            portions,
            missed,
            messages: messages::active(c)?,
            prefs: latest(c, PREF)?,
            homes: latest(c, "patient_sites")?,
            reminders: latest(c, "reminder_settings")?,
            holds: latest(c, "collection_events")?,
        })
    }
    pub(super) fn row(&self, head: i64) -> ApiResult<Value> {
        let ids = self
            .members
            .get(&head)
            .ok_or_else(|| conflict("Select the current guarantor."))?;
        let p = &self.patients[&head];
        if !ids.contains(&head) || !p["guarantor_id"].is_null() {
            return Err(conflict("Review the guarantor assignment."));
        }
        let pref = self.prefs.get(&head).unwrap_or(&Value::Null);
        let terms = &pref["settings"];
        let mut issues = Vec::new();
        let mut charges = 0;
        let mut excess = 0;
        let mut aging = [0i64; 4];
        let mut members = Vec::new();
        let mut identities = Vec::new();
        let mut holds = false;
        let mut active = true;
        let mut claims = false;
        let mut plans = false;
        let mut latest_issue = None;
        let mut future = 0;
        let mut pending = 0;
        let mut plan_due = 0;
        let mut problem = false;
        for pid in ids {
            let person = &self.patients[pid];
            let account = &self.accounts[pid];
            let held = self.holds.get(pid).is_some_and(|e| e["hold"] == true);
            holds |= held;
            active &= person["status"] == "active";
            let due = integer(account, "net_due_cents")?;
            let credit = integer(account, "excess_credit_cents")?;
            charges = add(charges, due)?;
            excess = add(excess, credit)?;
            for (i, key) in BUCKETS.iter().enumerate() {
                aging[i] = add(aging[i], integer(&account["net_aging"], key)?)?;
            }
            latest_issue = latest_issue.max(self.last.get(pid).copied());
            let part = self.portions.get(pid).unwrap_or(&Value::Null);
            let claim = part["claim"] == true;
            let plan = part["plan"] == true;
            claims |= claim && due > 0 && terms["estimate_pending"] != true;
            plans |= plan && due > 0 && terms["defer_future"] != true;
            if due > 0 && (claim || plan) {
                if let Some(issue) = part["issue"].as_str() {
                    problem = true;
                    if !issues.contains(&issue) {
                        issues.push(issue);
                    }
                } else {
                    future = add(future, integer(&part["amounts"], "future_cents")?)?;
                    pending = add(pending, integer(&part["amounts"], "pending_cents")?)?;
                    plan_due = add(
                        plan_due,
                        integer(&part["amounts"], "installments_due_cents")?,
                    )?;
                }
            }
            identities.push(json!([
                pid,
                person["name"],
                person["dob"],
                person["status"],
                person["guarantor_id"]
            ]));
            members.push(json!({"patient_id":pid,"name":person["name"],"status":person["status"],"balance_cents":account["balance_cents"],
            "net_due_cents":due,"excess_credit_cents":credit,"hold":held,"open_claim":claim,"payment_plan":plan,"portion":part["amounts"],"review":part["issue"],"last":self.last.get(pid)}));
        }
        let address: Vec<_> = ["address", "address2", "city", "region", "postal_code"]
            .iter()
            .map(|k| p[*k].as_str().unwrap_or_default().trim())
            .collect();
        let identity = sha256_hex(&json!([head, identities, address]).to_string());
        let needs_setup = pref.is_null() || pref["identity"] != identity;
        let mut wait = false;
        let mut scheduled = None;
        let mut next = None;
        let mut eligible = None;
        let mut due_date = None;
        if holds {
            issues.push("Statement hold");
        }
        if !active {
            issues.push("Inactive family member");
        }
        if charges == 0 {
            issues.push("No positive balances");
        }
        if claims {
            issues.push("Open insurance claim");
        }
        if plans {
            issues.push("Active payment plan");
        }
        if needs_setup {
            issues.push(if pref.is_null() {
                "Set billing preferences"
            } else {
                "Confirm changed household or address"
            });
        }
        let review = claims || plans || problem;
        let request = charges - pending - future;
        if !pref.is_null() {
            let (current, following) = cycle(date(terms, "starts_on")?, self.day)?;
            scheduled = current;
            next = Some(following);
            due_date = Some(plus(self.day, integer(terms, "due_days")?)?);
            let mut first = current.unwrap_or(following);
            if let Some(day) = latest_issue {
                if day >= first {
                    first = following;
                }
                first = first.max(plus(day, integer(terms, "interval_days")?)?);
            }
            eligible = Some(first);
            if first > self.day {
                wait = true;
                issues.push("Cycle or statement interval pending");
            }
            if !review && charges > 0 && request == 0 {
                wait = true;
                issues.push("Nothing due after estimates and future installments");
            }
            if !review && request > 0 && request < integer(terms, "minimum_cents")? {
                wait = true;
                issues.push("Below billing minimum");
            }
            if terms["method"] == "pause" {
                holds = true;
                issues.push("Household cycle paused");
            }
            if terms["method"] == "mail" {
                let settings = self.reminders.get(&head).unwrap_or(&Value::Null);
                if [0, 2, 3, 4].iter().any(|i| address[*i].is_empty())
                    || address.iter().any(|x| x.chars().any(char::is_control))
                {
                    issues.push("Incomplete mailing address");
                    holds = true;
                }
                if reminders::permitted(
                    p,
                    settings,
                    &json!({"channel":"letter","event":"followup"}),
                    self.day,
                )
                .is_err()
                {
                    holds = true;
                    issues.push("Review mailing preferences");
                }
            }
        }
        let status = if holds || !active {
            "hold"
        } else if charges == 0 {
            "settled"
        } else if needs_setup {
            "setup"
        } else if review {
            "review"
        } else if wait {
            "later"
        } else {
            "ready"
        };
        let mut r = json!({"patient_id":head,"name":p["name"],"address":address,"identity":identity,
        "site_id":self.homes.get(&head).map(|v|&v["site_id"]),"members":members,
        "preference_id":pref["id"],"settings":terms,"last":latest_issue,"cycle":scheduled,"next":next,"eligible":eligible,
        "request_cents":(!review).then_some(request),"pending_cents":pending,"future_cents":future,"installments_due_cents":plan_due,"due_date":due_date,"status":status,"issues":issues,"net_due_cents":charges,"excess_credit_cents":excess,"aging":aging});
        r["notice"] = messages::choose(self, head, &r)?;
        Ok(r)
    }
}
impl Book {
    pub(super) fn confirmed(&self, row: &Value) -> bool {
        row["patient_id"]
            .as_i64()
            .and_then(|head| self.prefs.get(&head))
            .is_some_and(|pref| {
                pref["identity"] == row["identity"] && pref["id"] == row["preference_id"]
            })
    }
    pub(super) fn evidence(&self, r: &Value) -> ApiResult<String> {
        let head = integer(r, "patient_id")?;
        let mut evidence = Vec::new();
        for id in &self.members[&head] {
            let a = &self.accounts[id];
            evidence.push(json!([
                id,
                a["ledger"],
                a["allocation_history"],
                self.holds.get(id).map(|h| &h["id"]),
                self.personal.get(id),
                self.portions.get(id)
            ]));
        }
        let delivery = if r["settings"]["method"] == "mail" {
            self.reminders.get(&head).map(|s| &s["id"])
        } else {
            None
        };
        Ok(sha256_hex(
            &json!([r["identity"], r["preference_id"], delivery, evidence]).to_string(),
        ))
    }
}
