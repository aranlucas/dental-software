use super::*;
use std::collections::BTreeMap;

/// Index patient collections once per refresh. Clinical text and billing
/// details are never read into a front desk response.
#[derive(Default)]
struct Chart {
    patient: Value,
    visits: Vec<Value>,
    data: BTreeMap<&'static str, Vec<Value>>,
}
impl Chart {
    fn rows(&self, k: &str) -> &[Value] {
        self.data.get(k).map_or(&[], Vec::as_slice)
    }
    fn checks(&self, a: &Value, today: NaiveDate) -> ApiResult<Value> {
        let mut next: Option<&Value> = None;
        for visit in &self.visits {
            if visit["id"] == a["id"] || !active(visit) || visit["status"] == "completed" {
                continue;
            }
            let start = timestamp(visit, "start")?;
            if start.date() >= today
                && start >= timestamp(a, "end")?
                && next.is_none_or(|x| visit["start"].as_str() < x["start"].as_str())
            {
                next = Some(visit);
            }
        }
        let mut due = vec![];
        let mut scheduled = 0;
        for r in self.rows("recalls") {
            if r["status"] == "due" {
                due.push(json!({"id":r["id"],"kind":r["kind"],"due_date":r["due_date"]}));
            } else if r["status"] == "scheduled"
                && self.visits.iter().any(|v| {
                    v["id"] == r["appointment_id"]
                        && active(v)
                        && v["id"] != a["id"]
                        && v["status"] != "completed"
                        && timestamp(v, "start").is_ok_and(|s| s.date() >= today)
                })
            {
                scheduled += 1;
            }
        }
        let has = |k: &str| {
            self.patient[k]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
        };
        let checks = json!({"phone":has("phone"),"email":has("email"),"visit":next.is_some(),"recare":due.is_empty()});
        let missing = ["phone", "email", "visit", "recare"]
            .into_iter()
            .filter(|k| checks[k] == false)
            .collect::<Vec<_>>();
        Ok(
            json!({"checks":checks,"missing":missing,"due":due,"scheduled_recalls":scheduled,
         "next":next.map(|v|json!({"id":v["id"],"start":v["start"],"provider":v["provider"]}))}),
        )
    }
    fn clinical(&self, a: &Value, day: NaiveDate) -> ApiResult<Value> {
        let mut services = Vec::new();
        let mut new_fees = 0_i64;
        let mut other = vec![];
        let ids = a["procedure_ids"].as_array().map_or(&[][..], Vec::as_slice);
        for id in ids {
            let p = self
                .rows("procedures")
                .iter()
                .find(|p| p["id"] == *id)
                .ok_or_else(|| bad("Review the services linked to this appointment."))?;
            if p["status"] != "completed" {
                new_fees = new_fees
                    .checked_add(integer(p, "fee_cents")?)
                    .ok_or_else(|| bad("Visit amount exceeds limit"))?;
            }
            services.push(json!({"id":p["id"],"code":p["code"],"provider":p["provider"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"status":p["status"],"fee_cents":p["fee_cents"]}));
        }
        for p in self.rows("procedures") {
            if !ids.contains(&p["id"]) && completed_on(p, day) {
                other.push(p["id"].clone())
            }
        }
        let associated = |v: &&Value| v["appointment_id"] == a["id"];
        let signed = self.rows("signed_notes").iter().filter(associated).count()
            + self.rows("examinations").iter().filter(associated).count();
        let matched = self
            .rows(aftercare::PROMPT)
            .iter()
            .filter(|q| q["service_date"] == day.to_string() && q["status"] == "pending")
            .count();
        let handouts = self
            .rows(aftercare::LETTER)
            .iter()
            .filter(|x| x["service_date"] == day.to_string() && x["status"] == "signed")
            .count();
        Ok(
            json!({"services":services,"fees":new_fees,"other_completed":other,"linked_notes":signed,"suggestions":matched,"handouts":handouts}),
        )
    }
    fn billing(&self, a: &Value, day: NaiveDate, today: NaiveDate) -> ApiResult<Value> {
        let mut balance = 0i64;
        let mut payments = 0i64;
        let mut charges = 0i64;
        let mut line_ids = Vec::new();
        let mut charged = BTreeSet::new();
        for l in self.rows("ledger") {
            let service = accounts::ledger_day(l)?;
            if service > today {
                continue;
            }
            let amount = integer(l, "amount_cents")?;
            balance = balance
                .checked_add(amount)
                .ok_or_else(|| bad("Account balance exceeds limit."))?;
            line_ids.push(l["id"].clone());
            if l["kind"] == "charge"
                && let Some(id) = l["procedure_id"].as_i64()
            {
                charged.insert(id);
            }
            if service != day || accounts::opening(l) {
                continue;
            }
            if l["kind"] == "charge" {
                charges += amount
            }
            if l["kind"] == "payment" && l["claim_id"].is_null() {
                payments -= amount
            }
            if l["kind"] == "refund" && l["claim_id"].is_null() {
                payments -= amount
            }
        }
        let covered = self
            .rows("enrollments")
            .iter()
            .any(|e| finance::coverage_contains(e, day).unwrap_or(false));
        let mut missing_charges = vec![];
        let mut unclaimed = vec![];
        let mut claims = BTreeMap::new();
        for p in self.rows("procedures") {
            if !completed_on(p, day) || integer(p, "fee_cents")? <= 0 {
                continue;
            }
            let key = integer(p, "id")?;
            if !charged.contains(&key) {
                missing_charges.push(key)
            }
            let mut has_claim = false;
            for claim in self.rows("claims") {
                if claim["status"] != "void"
                    && claim["lines"]
                        .as_array()
                        .is_some_and(|lines| lines.iter().any(|l| l["procedure_id"] == key))
                {
                    has_claim = true;
                    claims.insert(integer(claim, "id")?, claim["status"].clone());
                }
            }
            if covered && !has_claim {
                unclaimed.push(key)
            }
        }
        let copies = self
            .rows("walkouts")
            .iter()
            .filter(|x| x["status"] == "saved" && x["snapshot"]["day"] == day.to_string())
            .map(|x| x["id"].clone())
            .collect::<Vec<_>>();
        let snapshot = json!({"as_of":today,"day":day,"balance":balance,"payments":payments,"charges":charges,"ledger_version":sha256_hex(&json!(line_ids).to_string()),"claims":claims,"unclaimed":unclaimed,"covered":covered,"missing_charges":missing_charges,"walkouts":copies});
        let last = self
            .rows(BILLING)
            .iter()
            .rev()
            .find(|r| r["appointment_id"] == a["id"]);
        // Advancing the calendar alone does not invalidate a checked account.
        let reviewed = last.is_some_and(|l| {
            let mut snap = l["account"].clone();
            snap["as_of"] = json!(today);
            snap == snapshot
        });
        Ok(
            json!({"snapshot":snapshot,"reviewed":reviewed,"last":last.map(|r|json!({"id":r["id"],"at":r["created_at"],"name":r["recorded_by"]["name"],"payment_outcome":r["payment_outcome"]}))}),
        )
    }
    fn card(&self, a: &Value, role: &str, day: NaiveDate, today: NaiveDate) -> ApiResult<Value> {
        let mut card = self.checks(a, today)?;
        let history=self.rows(EVENT).iter().filter(|e|e["appointment_id"]==a["id"]).map(|e|
            json!({"id":e["id"],"action":e["action"],"recorded_by":e["recorded_by"],"at":e["created_at"],"decisions":e["decisions"],"checks":e["checks"],"task_ids":e["task_ids"],"reason":e["reason"],"status":e["status"],"dismissed":e["dismissed"]})).collect::<Vec<_>>();
        let stage = if a["status"] == "completed" {
            history
                .last()
                .and_then(|x| x["status"].as_str())
                .unwrap_or("ready")
        } else if a["seated_at"].is_string() || a["status"] == "seated" {
            "in_chair"
        } else if a["arrived_at"].is_string() {
            "arrived"
        } else {
            "scheduled"
        };
        if stage == "checkout" {
            card["owner"] = history.last().unwrap()["recorded_by"].clone()
        }
        card["stage"] = json!(stage);
        card["history"] = json!(history);
        card["name"] = self.patient["name"].clone();
        for k in [
            "id",
            "patient_id",
            "start",
            "end",
            "provider",
            "operatory",
            "status",
            "arrived_at",
            "seated_at",
            "dismissed_at",
            "completed_at",
            "attendance_revision",
        ] {
            card[k] = a[k].clone()
        }
        if matches!(role, "admin" | "read_only" | "clinician") {
            card["clinical"] = self.clinical(a, day)?;
        }
        if matches!(role, "admin" | "read_only" | "billing") {
            card["billing"] = self.billing(a, day, today)?;
        }
        // Include the underlying contact and visit revisions in stale-form
        // detection, without attaching contact details or raw appointment notes.
        card["digest"] = json!(sha256_hex(
            &json!([
                role,
                card,
                auth::visible_snapshot(a),
                self.patient["phone"],
                self.patient["email"]
            ])
            .to_string()
        ));
        Ok(card)
    }
}
fn completed_on(p: &Value, day: NaiveDate) -> bool {
    p["status"] == "completed"
        && p["completed_at"]
            .as_str()
            .and_then(clinical_history::clinical_day)
            == Some(day)
}
pub(super) fn for_day(c: &Connection, day: NaiveDate, role: &str) -> ApiResult<Value> {
    let today = Local::now().date_naive();
    let mut patients = BTreeMap::<i64, Chart>::new();
    let appointments = list(c, "appointments")?;
    let mut selected = vec![];
    for mut a in appointments
        .iter()
        .filter(|a| {
            active(a)
                && a["start"]
                    .as_str()
                    .is_some_and(|s| s.starts_with(&day.to_string()))
        })
        .cloned()
    {
        defaults("appointments", &mut a);
        patients.entry(integer(&a, "patient_id")?).or_default();
        selected.push(a);
    }
    if !selected.is_empty() {
        for a in appointments {
            if let Some(chart) = patients.get_mut(&integer(&a, "patient_id")?) {
                chart.visits.push(a)
            }
        }
        let mut kinds = vec![EVENT, "recalls"];
        if matches!(role, "admin" | "read_only" | "clinician") {
            kinds.extend([
                "procedures",
                "signed_notes",
                "examinations",
                aftercare::PROMPT,
                aftercare::LETTER,
            ]);
        }
        if matches!(role, "admin" | "read_only" | "billing") {
            if !kinds.contains(&"procedures") {
                kinds.push("procedures");
            }
            kinds.extend(["claims", "enrollments", "ledger", BILLING]);
            for w in list(c, "walkouts")? {
                for id in w["selection"]["members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                {
                    if let Some(chart) = patients.get_mut(&id) {
                        chart.data.entry("walkouts").or_default().push(json!({"id":w["id"],"status":w["status"],"snapshot":{"day":w["snapshot"]["day"]}}));
                    }
                }
            }
        }
        for (id, chart) in &mut patients {
            chart.patient = record(c, "patients", *id)?;
        }
        for k in kinds {
            for mut item in list(c, k)? {
                if let Some(chart) = item["patient_id"]
                    .as_i64()
                    .and_then(|id| patients.get_mut(&id))
                {
                    defaults(k, &mut item);
                    chart.data.entry(k).or_default().push(item);
                }
            }
        }
    }
    selected.sort_by_key(|a| a["start"].as_str().unwrap_or_default().to_owned());
    let cards = selected
        .iter()
        .map(|a| patients[&integer(a, "patient_id")?].card(a, role, day, today))
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(json!({"day":day,"today":today,"visits":cards}))
}
