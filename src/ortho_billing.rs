//! Orthodontic fee schedules project future stages. Only a completed procedure
//! can supply a posted charge, and only that charge can fund an installment plan.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{object, on_patient};
mod schedule;
mod view;

const EVENT: &str = "ortho_billing_events";
pub(super) const RECORDS: &[&str] = &[EVENT];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/ortho_billing.js",
            asset(
                "text/javascript",
                include_str!("../static/ortho_billing.js"),
            ),
        )
        .route(
            "/ortho_billing.css",
            asset("text/css", include_str!("../static/ortho_billing.css")),
        )
        .route("/api/ortho-billing/{id}", get(workspace))
        .route("/api/ortho-billing/preview", post(preview))
        .route("/api/ortho-billing/record", post(record_change))
}
#[derive(Default)]
pub(super) struct Account {
    pub(super) events: Vec<Value>,
    pub(super) links: BTreeMap<String, i64>,
    pub(super) schedule: Value,
    pub(super) schedule_id: i64,
    pub(super) version: i64,
    pub(super) closed: bool,
}
impl Account {
    fn apply(&mut self, e: Value) -> ApiResult<()> {
        self.version = integer(&e, "id")?;
        match text(&e, "action")? {
            "schedule" => {
                self.schedule = e["schedule"].clone();
                self.schedule_id = self.version;
            }
            "link" => {
                self.links
                    .insert(text(&e, "key")?.to_string(), integer(&e, "procedure_id")?);
            }
            "release" => {
                self.links.remove(text(&e, "key")?);
            }
            "close" => self.closed = true,
            "reopen" => self.closed = false,
            "payment_plan" => {}
            _ => return Err(bad("Unrecognized billing history")),
        }
        self.events.push(e);
        Ok(())
    }
}
pub(super) fn accounts_for(c: &Connection, pid: i64) -> ApiResult<BTreeMap<i64, Account>> {
    accounts(c, Some(pid))
}
pub(super) fn accounts(c: &Connection, pid: Option<i64>) -> ApiResult<BTreeMap<i64, Account>> {
    let mut accounts = BTreeMap::<i64, Account>::new();
    for e in list(c, EVENT)?
        .into_iter()
        .filter(|e| pid.is_none_or(|id| e["patient_id"] == id))
    {
        accounts
            .entry(integer(&e, "case_id")?)
            .or_default()
            .apply(e)?;
    }
    Ok(accounts)
}
async fn workspace(State(db): State<Db>, Path(pid): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    record(&c, "patients", pid)?;
    let mut accounts = accounts_for(&c, pid)?;
    let services = view::services(&c, pid)?;
    let unavailable = accounts
        .values()
        .flat_map(|a| a.links.values().copied())
        .collect::<BTreeSet<_>>();
    let available = services
        .iter()
        .filter(|(id, s)| !unavailable.contains(*id) && eligible(s))
        .map(|(_, v)| v)
        .collect::<Vec<_>>();
    let mut cases = Vec::new();
    for original in list(&c, "ortho_cases")?
        .iter()
        .filter(|x| x["patient_id"] == pid)
    {
        let account = accounts
            .remove(&integer(original, "id")?)
            .unwrap_or_default();
        let production = view::project(&account.schedule, &account.links, &services)?;
        cases.push(json!({"case":view::summary(original),"version":account.version,"closed":account.closed,"schedule":account.schedule,"schedule_id":account.schedule_id,
      "event_ids":account.events.iter().map(|e|&e["id"]).collect::<Vec<_>>(),"production":production}));
    }
    cases.reverse();
    audit(&c, "read_ortho_billing", "patients", pid)?;
    Ok(Json(
        json!({"patient_id":pid,"cases":cases,"available":if cases.is_empty(){vec![]}else{available}}),
    ))
}
fn eligible(p: &Value) -> bool {
    matches!(
        p["status"].as_str(),
        Some("planned" | "accepted" | "completed")
    )
}
fn stage<'a>(account: &'a Account, key: &str) -> ApiResult<&'a Value> {
    account.schedule["stages"]
        .as_array()
        .and_then(|stages| stages.iter().find(|s| s["key"] == key))
        .ok_or_else(|| bad("Select a stage on this schedule"))
}
fn prepare_debt(
    tx: &Connection,
    pid: i64,
    id: i64,
    account: &Account,
    services: &BTreeMap<i64, Value>,
    mut input: Value,
) -> ApiResult<Value> {
    object(
        &input,
        &[
            "first_due_date",
            "frequency",
            "installment_count",
            "down_payment_cents",
            "charge_ids",
        ],
    )?;
    let ids = input["charge_ids"]
        .as_array()
        .ok_or_else(|| bad("Select charges on this case"))?;
    let linked = account
        .links
        .values()
        .filter_map(|id| services.get(id))
        .filter_map(|s| s["charge"]["id"].as_i64())
        .collect::<BTreeSet<_>>();
    if ids
        .iter()
        .any(|id| id.as_i64().is_none_or(|x| !linked.contains(&x)))
    {
        return Err(bad("Each charge must belong to this case"));
    }
    input["patient_id"] = json!(pid);
    input["title"] = json!(format!("Orthodontics · Case #{id}"));
    let mut plan = payment_plans::prepare(tx, input)?;
    plan["ortho_case_id"] = json!(id);
    plan["ortho_schedule_id"] = json!(account.schedule_id);
    Ok(plan)
}
struct Prepared {
    event: Value,
    production: Value,
    plan: Option<Value>,
    token: String,
}
fn prepare(tx: &Connection, v: &Value) -> ApiResult<Prepared> {
    object(
        v,
        &[
            "patient_id",
            "case_id",
            "version",
            "plan_id",
            "action",
            "payload",
            "reason",
            "request_id",
            "confirm",
            "token",
        ],
    )?;
    let pid = integer(v, "patient_id")?;
    let id = integer(v, "case_id")?;
    let original = on_patient(tx, pid, "ortho_cases", id)?;
    let case = view::summary(&original);
    let mut accounts = accounts_for(tx, pid)?;
    let mut account = accounts.remove(&id).unwrap_or_default();
    if integer(v, "version")? != account.version || case["plan_id"] != v["plan_id"] {
        return Err(conflict(
            "The case changed. Refresh and review its current schedule.",
        ));
    }
    let services = view::services(tx, pid)?;
    let action = text(v, "action")?;
    let input = &v["payload"];
    if account.schedule_id == 0 && action != "schedule" {
        return Err(conflict("Create the initial fee schedule first"));
    }
    if account.closed != (action == "reopen") {
        return Err(conflict(
            "Only closed schedules can be reopened. Reopen a closed schedule to change it.",
        ));
    }
    let mut event = json!({"patient_id":pid,"case_id":id,"previous_id":account.version,"prior_schedule_id":account.schedule_id,
    "plan_id":case["plan_id"],"action":action,"reason":text(v,"reason")?,"recorded_by":auth::actor_snapshot()});
    let mut plan = None;
    match action {
        "schedule" => {
            let next = schedule::calculate(input, &case)?;
            if account.schedule == next {
                return Err(conflict("The current schedule already has these terms"));
            }
            account.schedule = next.clone();
            for key in account.links.keys() {
                stage(&account, key).map_err(|_| {
                    conflict(
                        "Release links from the removed visits before reducing the visit count",
                    )
                })?;
            }
            event["schedule"] = next;
        }
        "link" | "release" => {
            object(input, &["key", "procedure_id"])?;
            let key = text(input, "key")?;
            let current = stage(&account, key)?;
            let proc = integer(input, "procedure_id")?;
            let service = services
                .get(&proc)
                .ok_or_else(|| bad("Choose a service on the same chart"))?;
            event["key"] = json!(key);
            event["procedure_id"] = json!(proc);
            event["service"] = service.clone();
            event["stage"] = current.clone();
            if action == "link" {
                if key == "start" && case["is_transfer"] == true {
                    return Err(bad("Placement was at the transferring office"));
                }
                if !eligible(service) {
                    return Err(conflict(
                        "Choose a planned, accepted or completed procedure",
                    ));
                }
                if account.links.contains_key(key)
                    || std::iter::once(&account)
                        .chain(accounts.values())
                        .any(|a| a.links.values().any(|p| *p == proc))
                {
                    return Err(conflict("This stage or procedure is already linked"));
                }
                if service["charge"]["payment_case_id"].is_i64()
                    && service["charge"]["payment_case_id"] != id
                {
                    return Err(conflict(
                        "The charge is reserved by a payment plan on another case",
                    ));
                }
                account.links.insert(key.to_string(), proc);
            } else {
                if account.links.get(key) != Some(&proc) {
                    return Err(conflict("The current link changed"));
                }
                if service["charge"]["payment_case_id"] == id {
                    return Err(conflict(
                        "Close the active case installment plan before releasing this link",
                    ));
                }
                account.links.remove(key);
            }
        }
        "close" | "reopen" => object(input, &[])?,
        "payment_plan" => {
            let prepared = prepare_debt(tx, pid, id, &account, &services, input.clone())?;
            event["principal_cents"] = prepared["principal_cents"].clone();
            event["charge_ids"] = input["charge_ids"].clone();
            plan = Some(prepared);
        }
        _ => return Err(bad("Choose a fee schedule action")),
    }
    let production = view::project(&account.schedule, &account.links, &services)?;
    let token = sha256_hex(&json!([&case, &event, &production, &plan]).to_string());
    Ok(Prepared {
        event,
        production,
        plan,
        token,
    })
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let p = prepare(&c, &v)?;
    let plan = p
        .plan
        .as_ref()
        .map(|plan| json!({"schedule":plan["schedule"],"principal_cents":plan["principal_cents"]}));
    Ok(Json(
        json!({"token":p.token,"event":p.event,"production":p.production,"payment_plan":plan}),
    ))
}
async fn record_change(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, EVENT, &v)?;
    if let Some(e) = replay {
        return Ok(Json(e));
    }
    let mut review = prepare(&tx, &v)?;
    if text(&v, "token")? != review.token {
        return Err(conflict(
            "The preview is out of date. Review current fees and balances first.",
        ));
    }
    if let Some(plan) = review.plan {
        let result = insert(&tx, "payment_plans", plan)?;
        review.event["payment_plan_id"] = result["id"].clone();
    }
    review.event["request_id"] = v["request_id"].clone();
    review.event["fingerprint"] = json!(fingerprint);
    let result = workflow::create(&tx, EVENT, review.event)?;
    audit(&tx, "record_ortho_billing", EVENT, integer(&result, "id")?)?;
    tx.commit()?;
    Ok(Json(result))
}
