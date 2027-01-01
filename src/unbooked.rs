//! Review active patients' unscheduled services alongside benefit periods.
//! Never add alternative options, secondary benefits or shared family limits.
use super::*;
pub(crate) mod outreach;
mod results;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, signed_attempt};
pub(crate) const BATCH: &str = "treatment_followup_runs";
pub(crate) const LINK: &str = "treatment_followups";
pub(super) const RECORDS: &[&str] = &[BATCH, LINK, outreach::ACTION];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/unbooked.js",
            asset("text/javascript", include_str!("../static/unbooked.js")),
        )
        .route(
            "/unbooked-model.js",
            asset(
                "text/javascript",
                include_str!("../static/unbooked-model.js"),
            ),
        )
        .route(
            "/unbooked.css",
            asset("text/css", include_str!("../static/unbooked.css")),
        )
        .merge(outreach::routes())
        .merge(results::routes())
        .route("/api/reports/unbooked", get(report))
        .route("/api/unbooked/tasks", post(assign))
}
#[derive(Default)]
struct Care {
    services: Vec<Value>,
    plans: Vec<Value>,
    last: Option<NaiveDate>,
    next: Option<NaiveDate>,
    missed: Option<NaiveDate>,
    site: Value,
    linked: BTreeSet<i64>,
    last_task: Option<i64>,
    last_contact: Option<NaiveDate>,
    last_contact_id: Option<i64>,
    visit_evidence: Vec<Value>,
    cases: BTreeMap<i64, Value>,
    reserved: BTreeMap<i64, Vec<Value>>,
}
fn latest(old: &mut Option<NaiveDate>, d: NaiveDate) {
    *old = (*old).max(Some(d));
}
fn rows(
    c: &Connection,
    today: NaiveDate,
    selection: Option<&BTreeSet<i64>>,
) -> ApiResult<Vec<Value>> {
    let mut patients = BTreeMap::<i64, Care>::new();
    for p in list(c, "procedures")? {
        if !matches!(p["status"].as_str(), Some("planned" | "accepted"))
            || integer(&p, "fee_cents")? <= 0
        {
            continue;
        }
        let pid = integer(&p, "patient_id")?;
        if selection.is_some_and(|ids| !ids.contains(&pid)) {
            continue;
        }
        let day = p["created_at"]
            .as_str()
            .and_then(clinical_history::clinical_day);
        patients.entry(pid).or_default().services.push(json!({"id":p["id"],"date":day,"status":p["status"],"provider":p["provider"],
           "code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"fee_cents":p["fee_cents"]}));
    }
    if patients.is_empty() {
        return Ok(Vec::new());
    }
    let offices = list(c, "office_sites")?
        .into_iter()
        .map(|s| Ok((integer(&s, "id")?, office::tag(&s, "home"))))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    for kind in [
        "appointments",
        "enrollments",
        "recalls",
        "appointment_queue",
        "treatment_cases",
        "communications",
        "patient_sites",
        LINK,
    ] {
        for item in list(c, kind)? {
            let Some(ctx) = item["patient_id"]
                .as_i64()
                .and_then(|id| patients.get_mut(&id))
            else {
                continue;
            };
            match kind {
                "appointments" => {
                    let day = timestamp(&item, "start")?.date();
                    ctx.visit_evidence
                        .push(json!([item["id"], item["start"], item["status"]]));
                    if active(&item) {
                        ctx.linked.extend(
                            item["procedure_ids"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_i64),
                        );
                    }
                    match item["status"].as_str() {
                        Some("scheduled" | "arrived" | "seated") => {
                            if day >= today {
                                ctx.next = Some(ctx.next.map_or(day, |d| d.min(day)));
                            }
                        }
                        Some("completed") => latest(&mut ctx.last, day),
                        Some("broken" | "cancelled") => latest(&mut ctx.missed, day),
                        _ => {}
                    }
                }
                "treatment_cases" if item["status"] == "accepted" => {
                    if let Some(index) = item["selected_option"].as_u64() {
                        let selected = &item["options"][index as usize];
                        for line in selected["lines"].as_array().into_iter().flatten() {
                            ctx.cases.insert(
                                integer(line, "procedure_id")?,
                                json!({"id":item["id"],"phase":line["phase"]}),
                            );
                        }
                    }
                }
                "recalls" | "appointment_queue"
                    if (kind == "recalls"
                        && !matches!(item["status"].as_str(), Some("disabled" | "completed")))
                        || (kind == "appointment_queue"
                            && matches!(
                                item["status"].as_str(),
                                Some("planned" | "unscheduled" | "scheduled")
                            )) =>
                {
                    for pid in item["procedure_ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_i64)
                    {
                        ctx.reserved
                            .entry(pid)
                            .or_default()
                            .push(json!({"source":kind,"id":item["id"]}));
                    }
                }
                "enrollments" if finance::coverage_contains(&item, today)? => ctx.plans.push(item),
                "communications" => {
                    if let Some(day) = item["created_at"]
                        .as_str()
                        .and_then(clinical_history::clinical_day)
                    {
                        latest(&mut ctx.last_contact, day);
                        ctx.last_contact_id = item["id"].as_i64();
                    }
                }
                "patient_sites" if date(&item, "effective")? <= today => {
                    ctx.site = item["site_id"]
                        .as_i64()
                        .and_then(|id| offices.get(&id).cloned())
                        .unwrap_or_default()
                }
                LINK => ctx.last_task = Some(integer(&item, "task_id")?),
                _ => {}
            }
        }
    }
    let routing = outreach::Contacts::load(c, today)?;
    let balances = benefits::balance::History::load(c)?;
    let mut rows = Vec::new();
    for (id, mut ctx) in patients {
        ctx.services
            .retain(|s| s["id"].as_i64().is_some_and(|id| !ctx.linked.contains(&id)));
        if ctx.services.is_empty() {
            continue;
        }
        for line in &mut ctx.services {
            let id = integer(line, "id")?;
            line["case"] = json!(ctx.cases.get(&id));
            line["links"] = json!(ctx.reserved.get(&id));
        }
        let p = record(c, "patients", id)?;
        if !matches!(p["status"].as_str(), None | Some("active")) {
            continue;
        }
        ctx.plans
            .sort_by_key(|e| (e["priority"].as_i64(), e["id"].as_i64()));
        let mut coverage = Vec::new();
        let mut evidence = Vec::new();
        for e in &ctx.plans {
            let s = balances.summary(c, e, today)?;
            let incomplete = benefits::projections::needs_review(&s, true)?;
            evidence.push(s["digest"].clone());
            let general = |d: &Value| {
                if d.is_null() {
                    Value::Null
                } else {
                    json!({"max":d["annual_max_cents"],"used":d["used_cents"],"pending":d["pending_cents"],"remaining":d["available_cents"]})
                }
            };
            coverage.push(json!({"plan_id":e["plan_id"],"enrollment_id":e["id"],"priority":e["priority"],"carrier":s["carrier"],"plan":s["plan_name"],
               "from":s["from"],"through":s["through"],"individual":general(&s["individual"]),"family":general(&s["family"]),
               "remaining":s["remaining_cents"],"available":s["available_cents"],"review":incomplete,
               "categories":s["categories"].as_array().into_iter().flatten().map(|r|json!({"name":r["name"],"separate":r["separate"],"available":r["available_cents"]})).collect::<Vec<_>>()}));
        }
        let open = ctx
            .last_task
            .map(|k| record(c, "tasks", k))
            .transpose()?
            .filter(|t| t["status"] == "open")
            .map(|t| json!({"id":t["id"],"due":t["due_date"],"owner":t["assignee"]["name"]}));
        let contacts = if routing.closed(id, &ctx.services) {
            json!({})
        } else {
            routing.patient_routes(&p, today)?
        };
        let blocked = contacts.as_object().unwrap().is_empty();
        let mut row = json!({"patient_id":id,"name":p["name"],"home":ctx.site,"provider":p["primary_provider"],"last":ctx.last,
          "next":ctx.next,"last_cancelled":ctx.missed,"last_contact":ctx.last_contact,"preference":p["contact_preference"],
          "contact":contacts,"held":blocked,"services":ctx.services,"coverage":coverage,"task":open});
        row["digest"] = json!(sha256_hex(
            &json!([
                today,
                &row,
                ctx.last_task,
                ctx.last_contact_id,
                ctx.visit_evidence,
                evidence,
                routing.settings.get(&id),
                routing.revision(id)
            ])
            .to_string()
        ));
        rows.push(row);
    }
    Ok(rows)
}
async fn report(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let today = Local::now().date_naive();
    let result = rows(&c, today, None)?;
    audit(&c, "review_unbooked_treatment", "procedures", 0)?;
    Ok(Json(json!({"as_of":today,"rows":result})))
}
async fn assign(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patients",
            "assignee_id",
            "due_date",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, previous) = signed_attempt(&tx, BATCH, &v)?;
    if let Some(item) = previous {
        return Ok(Json(item));
    }
    let selected = v["patients"]
        .as_array()
        .filter(|xs| !xs.is_empty() && xs.len() <= 100)
        .ok_or_else(|| bad("Select 1–100 patients."))?;
    let today = Local::now().date_naive();
    let due = date(&v, "due_date")?;
    if due < today {
        return Err(bad("Choose today or a later due date."));
    }
    let owner = integer(&v, "assignee_id")?;
    if !team::directory(&tx)?.iter().any(|m| {
        m["id"] == owner
            && matches!(
                m["role"].as_str(),
                Some("admin" | "billing" | "clinician" | "receptionist")
            )
    }) {
        return Err(bad("Choose an active team member."));
    }
    let mut ids = BTreeSet::new();
    for patient in selected {
        object(patient, &["patient_id", "digest"])?;
        if !ids.insert(integer(patient, "patient_id")?) {
            return Err(bad("Select a patient only once."));
        }
    }
    let current = rows(&tx, today, Some(&ids))?;
    let mut tasks = Vec::new();
    for item in selected {
        let pid = integer(item, "patient_id")?;
        let r = current
            .iter()
            .find(|r| r["patient_id"] == pid && r["digest"] == item["digest"])
            .ok_or_else(|| {
                conflict(
                    "A visit, plan, balance, preference or service changed. Refresh the finder.",
                )
            })?;
        if r["task"].is_object() {
            return Err(conflict(
                "This patient already has an open treatment review.",
            ));
        }
        if r["held"] == true {
            return Err(conflict(
                "Review contact preferences before arranging follow-up.",
            ));
        }
        let ids = json!(
            r["services"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| &s["id"])
                .collect::<Vec<_>>()
        );
        tasks.push(create_review(&tx, r, &ids, owner, due)?);
    }
    let run = create(
        &tx,
        BATCH,
        json!({"task_ids":tasks,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(run))
}

fn create_review(
    c: &Connection,
    r: &Value,
    lines: &Value,
    owner: i64,
    due: NaiveDate,
) -> ApiResult<Value> {
    let pid = integer(r, "patient_id")?;
    let mut task = team::create_task(
        c,
        json!({"patient_id":pid,"title":"Review unscheduled care and contact preferences","assignee_id":owner,"due_date":due}),
    )?;
    task["treatment_outreach"] = json!(true);
    save(c, "tasks", integer(&task, "id")?, &task)?;
    create(
        c,
        LINK,
        json!({"patient_id":pid,"task_id":task["id"],"due_date":due,"digest":r["digest"],"procedure_ids":lines}),
    )?;
    Ok(task["id"].clone())
}
pub(crate) fn check_reopen(c: &Connection, item: &Value) -> ApiResult<()> {
    let pid = integer(item, "patient_id")?;
    let latest = list(c, LINK)?
        .into_iter()
        .rev()
        .find(|r| r["patient_id"] == pid);
    if latest.as_ref().is_none_or(|r| r["task_id"] != item["id"]) {
        return Err(conflict(
            "A newer treatment review already exists. Open the latest review instead.",
        ));
    }
    let last = list(c, outreach::ACTION)?
        .into_iter()
        .rev()
        .find(|r| r["patient_id"] == pid);
    if last
        .as_ref()
        .is_some_and(|r| matches!(r["status"].as_str(), Some("closed" | "stopped")))
    {
        return Err(conflict(
            "Review the previous decision in Treatment outreach before reopening.",
        ));
    }
    Ok(())
}
