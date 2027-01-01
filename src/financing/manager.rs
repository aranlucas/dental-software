//! Practice installment worklist. Never infer a patient payment from
//! write-offs, waivers, insurance or unallocated deposits.
use super::*;
use chrono::DateTime;
use std::collections::BTreeMap;
pub(crate) const FOLLOW: &str = "plan_followups";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/plan-list.js",
            asset("text/javascript", include_str!("../../static/plan-list.js")),
        )
        .route(
            "/plan-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/plan-model.js"),
            ),
        )
        .route(
            "/plan-list.css",
            asset("text/css", include_str!("../../static/plan-list.css")),
        )
        .route("/api/financing/list", get(index))
        .route("/api/financing/followup", post(followup))
}
#[derive(Default)]
struct Context {
    history: payment_plans::History,
    patients: BTreeMap<i64, Value>,
    credits: BTreeMap<i64, Value>,
    allocations: BTreeMap<i64, Vec<Value>>,
    sites: BTreeMap<i64, Value>,
    holds: BTreeSet<i64>,
    followup: BTreeMap<i64, Value>,
    tasks: BTreeMap<i64, Value>,
}
impl Context {
    fn load(c: &Connection, today: NaiveDate) -> ApiResult<Self> {
        let mut result = Context {
            history: payment_plans::History::load(c)?,
            ..Context::default()
        };
        for row in list(c, "patients")? {
            result.patients.insert(integer(&row, "id")?, row);
        }
        for row in list(c, "ledger")? {
            if row["kind"] == "payment"
                && row["claim_id"].is_null()
                && row["remittance_reference"].is_null()
                && row["outcome_id"].is_null()
            {
                result.credits.insert(integer(&row, "id")?, row);
            }
        }
        for a in list(c, "allocations")? {
            if accounts::allocation_active(&a, today)?
                && result.credits.contains_key(&integer(&a, "credit_id")?)
            {
                result
                    .allocations
                    .entry(integer(&a, "charge_id")?)
                    .or_default()
                    .push(a);
            }
        }
        for event in list(c, "collection_events")? {
            let pid = integer(&event, "patient_id")?;
            if event["hold"] == true {
                result.holds.insert(pid);
            } else {
                result.holds.remove(&pid);
            }
        }
        let mut offices = BTreeMap::new();
        for site in list(c, "office_sites")? {
            offices.insert(integer(&site, "id")?, site);
        }
        for link in list(c, "patient_sites")? {
            if date(&link, "effective")? > today {
                continue;
            }
            let id = integer(&link, "patient_id")?;
            if let Some(site) = link["site_id"].as_i64().and_then(|id| offices.get(&id)) {
                result.sites.insert(id, office::tag(site, "home"));
            } else {
                result.sites.remove(&id);
            }
        }
        for row in list(c, FOLLOW)? {
            result.followup.insert(integer(&row, "plan_id")?, row);
        }
        for row in list(c, "tasks")? {
            result.tasks.insert(integer(&row, "id")?, row);
        }
        Ok(result)
    }
    fn last_payment(&self, plan: &Value, d: &Value) -> ApiResult<Value> {
        let mut sums = BTreeMap::<(NaiveDate, i64), i64>::new();
        let time = |r: &Value| {
            DateTime::parse_from_rfc3339(text(r, "created_at")?)
                .map_err(|_| bad("Review payment timing."))
        };
        let since = time(plan)?;
        for ch in d["charges"]
            .as_array()
            .ok_or_else(|| bad("Missing linked charges."))?
        {
            if let Some(items) = self.allocations.get(&integer(ch, "id")?) {
                for alloc in items {
                    if time(alloc)? < since {
                        continue;
                    }
                    let id = integer(alloc, "credit_id")?;
                    if let Some(payment) = self.credits.get(&id) {
                        let day = accounts::ledger_day(payment)?;
                        *sums.entry((day, id)).or_default() += integer(alloc, "amount_cents")?;
                    }
                }
            }
        }
        Ok(sums.last_key_value().map_or(
            Value::Null,
            |((day, id), amount)| json!({"date":day,"id":id,"amount_cents":amount}),
        ))
    }
    fn row(&self, c: &Connection, p: &Value, today: NaiveDate) -> ApiResult<Value> {
        let pid = integer(p, "patient_id")?;
        let patient = self
            .patients
            .get(&pid)
            .ok_or_else(|| bad("Review the chart link."))?;
        let gid = patient["guarantor_id"].as_i64().unwrap_or(pid);
        let guarantor = self
            .patients
            .get(&gid)
            .ok_or_else(|| bad("Review the guarantor link."))?;
        let id = integer(p, "id")?;
        let d = self.history.details(c, p)?;
        let mut first = None;
        let mut next = Value::Null;
        for line in d["schedule"]
            .as_array()
            .ok_or_else(|| bad("Missing schedule."))?
        {
            if line["remaining_cents"] == 0 {
                continue;
            }
            let day = date(line, "due_date")?;
            if first.is_none() {
                first = Some(day)
            }
            if day >= today && next.is_null() {
                next = json!({"date":day,"days":(day-today).num_days(),"amount_cents":line["remaining_cents"],"number":line["number"]});
            }
        }
        let name_change = p["financing"]["signer_name"].as_str().is_some_and(|s| {
            s.to_lowercase()
                != guarantor["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase()
        });
        let prior_id = p["guarantor_at_start"].as_i64();
        let changed = prior_id.is_some_and(|id| id != gid) || name_change;
        let place = self.sites.get(&pid);
        let last = self.followup.get(&id);
        let open_task = last
            .and_then(|e| e["task_id"].as_i64())
            .and_then(|id| self.tasks.get(&id))
            .filter(|t| t["status"] == "open")
            .map(|t| json!({"id":t["id"],"owner":t["assignee"]["name"],"due":t["due_date"]}));
        let start = DateTime::parse_from_rfc3339(text(p, "created_at")?)
            .map_err(|_| bad("Invalid plan date."))?
            .with_timezone(&Local)
            .date_naive();
        let mut result = json!({"id":id,"patient_id":pid,"name":patient["name"],"title":p["title"],"started":start,
       "first_open":first,"next":next,"days_past_due":first.map(|d|(today-d).num_days().max(0)).unwrap_or(0),
       "frequency":p["frequency"],"rate_bps":p["interest_rate_bps"],"site_id":place.map(|s|&s["id"]),"office":place.map(|s|&s["name"]),
       "guarantor_id":gid,"signer":guarantor["name"],"phone":guarantor["phone"],"status":guarantor["status"],"patient_status":patient["status"],
       "hold":self.holds.contains(&pid)||self.holds.contains(&gid),"household_changed":changed,"last_payment":self.last_payment(p,&d)?,
       "open_task":open_task,"followup_id":last.map(|f|&f["id"]),"due_cents":d["due_cents"],"overdue_cents":d["overdue_cents"],
       "remaining_cents":d["remaining_cents"],"paid_cents":d["paid_cents"],"outside_cents":d["outside_plan_cents"],
       "principal_cents":p["principal_cents"],"interest_review_cents":d["interest_for_review_cents"].as_i64().unwrap_or(0)});
        result["digest"] = json!(sha256_hex(&json!([today, result]).to_string()));
        Ok(result)
    }
}
async fn index(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let today = Local::now().date_naive();
    let ctx = Context::load(&c, today)?;
    let mut rows = vec![];
    for plan in list(&c, "payment_plans")?
        .into_iter()
        .filter(|p| p["status"] == "active")
    {
        rows.push(ctx.row(&c, &plan, today)?);
    }
    audit(&c, "review_plans", "payment_plans", 0)?;
    Ok(Json(json!({"today":today,"plans":rows})))
}
async fn followup(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["items", "assignee_id", "due_date", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let items = v["items"]
        .as_array()
        .filter(|items| !items.is_empty() && items.len() <= 100)
        .ok_or_else(|| bad("Select one to 100 plans."))?;
    let (fp, replay) = signed_attempt(&tx, "plan_task_runs", &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let today = Local::now().date_naive();
    let due = canonical_day(text(&v, "due_date")?)?;
    if due < today {
        return Err(bad("Select a current or future date."));
    }
    let owner = integer(&v, "assignee_id")?;
    if !team::directory(&tx)?.iter().any(|member| {
        member["id"] == owner && matches!(member["role"].as_str(), Some("admin" | "billing"))
    }) {
        return Err(bad("Choose an active billing team member."));
    }
    let ctx = Context::load(&tx, today)?;
    let mut seen = BTreeSet::new();
    let mut patients = BTreeMap::<i64, Vec<Value>>::new();
    for item in items {
        object(item, &["plan_id", "patient_id", "digest"])?;
        let id = integer(item, "plan_id")?;
        let pid = integer(item, "patient_id")?;
        if !seen.insert(id) {
            return Err(bad("Choose each plan once."));
        }
        let plan = on_patient(&tx, pid, "payment_plans", id)?;
        if plan["status"] != "active" {
            return Err(conflict("A plan has closed. Refresh the manager."));
        }
        let r = ctx.row(&tx, &plan, today)?;
        if r["digest"] != text(item, "digest")? {
            return Err(conflict(
                "The account or follow-up changed. Refresh and review again.",
            ));
        }
        if r["open_task"].is_object() {
            return Err(conflict(
                "One of the selected plans already has an open task.",
            ));
        }
        patients.entry(pid).or_default().push(r);
    }
    let mut created = vec![];
    for (pid, rs) in patients {
        // Shared tasks intentionally contain no financial amount, plan label,
        // guarantor contact information or patient-facing instructions.
        let task = team::create_task(
            &tx,
            json!({"patient_id":pid,"title":"Review this account with the billing team","due_date":due,"assignee_id":owner}),
        )?;
        for plan in rs {
            create(
                &tx,
                FOLLOW,
                json!({"patient_id":pid,"plan_id":plan["id"],"task_id":task["id"],"due_date":due,"digest":plan["digest"]}),
            )?;
        }
        created.push(task["id"].clone());
    }
    let saved = create(
        &tx,
        "plan_task_runs",
        json!({"task_ids":created,"plan_count":items.len(),"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
