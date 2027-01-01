//! Staff reconcile payments handled elsewhere. There are no card credentials,
//! outside requests, timers or automatic debits. A successful reconciliation
//! uses the checkout transaction and the existing plan's receipt history.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, signed_attempt};
mod batch;
mod outcome;
pub(super) const ENROLL: &str = "installment_mandates";
pub(super) const ENTRY: &str = "installment_results";
pub(super) const BATCH: &str = "installment_batches";
pub(super) const RECORDS: &[&str] = &[ENROLL, ENTRY, BATCH];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/installments.js",
            asset("text/javascript", include_str!("../static/installments.js")),
        )
        .route(
            "/installments.css",
            asset("text/css", include_str!("../static/installments.css")),
        )
        .route(
            "/payment-files.js",
            asset(
                "text/javascript",
                include_str!("../static/payment-files.js"),
            ),
        )
        .route("/api/installments/sheet", post(batch::sheet))
        .route("/api/installments/check-sheet", post(batch::preview))
        .route("/api/installments/apply-sheet", post(batch::apply))
        .route("/api/installments/list", get(index))
        .route("/api/installments/mandate", post(edit))
        .route("/api/installments/preview", post(outcome::preview))
        .route("/api/installments/record", post(outcome::record_result))
        .route("/api/installments/resolve", post(outcome::resolve))
}
pub(super) fn reference_code(v: &Value, key: &str) -> ApiResult<String> {
    let s = text(v, key)?.to_ascii_uppercase();
    if !(4..=36).contains(&s.len())
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        || !s.bytes().any(|c| c.is_ascii_alphabetic())
        || s.bytes().filter(u8::is_ascii_digit).count() > 9
    {
        return Err(bad(
            "Use a fictional reference with a letter and up to nine digits (4 to 36 letters, digits, dashes or underscores). Never enter card or bank details.",
        ));
    }
    Ok(s)
}
fn current(rows: &[Value], id: i64) -> Option<&Value> {
    rows.iter().rev().find(|r| r["plan_id"] == id)
}
#[derive(Default)]
struct Context {
    plans: payment_plans::History,
    mandates: Vec<Value>,
    results: Vec<Value>,
    holds: BTreeSet<i64>,
    patients: BTreeMap<i64, Value>,
    credits: BTreeMap<i64, i64>,
}
impl Context {
    fn load(c: &Connection) -> ApiResult<Self> {
        let mut s = Self {
            plans: payment_plans::History::load(c)?,
            mandates: list(c, ENROLL)?,
            results: list(c, ENTRY)?,
            ..Self::default()
        };
        for ev in list(c, "collection_events")? {
            let pid = integer(&ev, "patient_id")?;
            if ev["hold"] == true {
                s.holds.insert(pid);
            } else {
                s.holds.remove(&pid);
            }
        }
        for p in list(c, "patients")? {
            s.patients.insert(integer(&p, "id")?, p);
        }
        let mut allocations = BTreeMap::<i64, i64>::new();
        for a in list(c, "allocations")?
            .into_iter()
            .filter(|a| a["status"] != "reversed")
        {
            *allocations.entry(integer(&a, "credit_id")?).or_default() +=
                integer(&a, "amount_cents")?;
        }
        for line in list(c, "ledger")? {
            let amount = integer(&line, "amount_cents")?;
            if amount < 0 {
                let n = -amount
                    - allocations
                        .get(&integer(&line, "id")?)
                        .copied()
                        .unwrap_or_default();
                *s.credits.entry(integer(&line, "patient_id")?).or_default() += n;
            }
        }
        Ok(s)
    }
    fn summary(&self, d: &Value) -> ApiResult<Value> {
        let p = &d["plan"];
        let id = integer(p, "id")?;
        let pid = integer(p, "patient_id")?;
        let patient = self
            .patients
            .get(&pid)
            .ok_or_else(|| bad("Missing patient."))?;
        let gid = patient["guarantor_id"].as_i64().unwrap_or(pid);
        let head = self
            .patients
            .get(&gid)
            .ok_or_else(|| bad("Missing guarantor."))?;
        let m = current(&self.mandates, id);
        let last = current(&self.results, id);
        let today = Local::now().date_naive();
        let first = d["schedule"]
            .as_array()
            .ok_or_else(|| bad("Missing schedule."))?
            .iter()
            .find(|s| s["remaining_cents"] != 0);
        let line = first.cloned().unwrap_or_default();
        let amount = line["remaining_cents"].as_i64().unwrap_or(0);
        let due = if first.is_some() {
            Some(date(&line, "due_date")?)
        } else {
            None
        };
        let changed = p["guarantor_at_start"].as_i64().is_some_and(|i| i != gid)
            || m.is_some_and(|m| {
                m["status"] != "revoked"
                    && (m["guarantor_id"] != gid
                        || m["guarantor"] != head["name"]
                        || m["patient_name"] != patient["name"])
            });
        let inactive = patient["status"] != "active" || head["status"] != "active";
        let held = self.holds.contains(&pid) || self.holds.contains(&gid);
        let pending = last.is_some_and(|e| e["status"] == "declined");
        let enabled = m.is_some_and(|r| r["status"] == "active");
        let expired = if let Some(m) = m {
            date(m, "through")? < today
        } else {
            false
        };
        let credits = self.credits.get(&pid).copied().unwrap_or_default();
        let (state, note) = if p["status"] != "active" {
            ("closed", "Payment plan closed.")
        } else if changed || inactive {
            ("household", "Review the patient and guarantor.")
        } else if pending {
            ("declined", "Review the declined attempt.")
        } else if amount == 0 {
            ("paid", "No remaining posted balance.")
        } else if held {
            ("hold", "Review the statement hold before reconciliation.")
        } else if !enabled {
            ("inactive", "Record or resume an outside authorization.")
        } else if expired {
            ("expired", "Outside authorization expired.")
        } else if d["outside_plan_cents"] != 0 {
            ("outside", "Resolve the outside-plan balance.")
        } else if d["interest_for_review_cents"].as_i64().unwrap_or(0) > 0 {
            ("interest", "Review due interest on the payment plan.")
        } else if credits > 0 {
            ("credit", "Review unapplied account credits.")
        } else if due.is_some_and(|dt| dt > today) {
            ("future", "The installment is not yet due.")
        } else if amount
            > m.and_then(|m| m["limit_cents"].as_i64())
                .unwrap_or_default()
        {
            (
                "limit",
                "The first due installment exceeds the agreed limit.",
            )
        } else {
            ("ready", "Ready for review.")
        };
        let mut row = json!({"patient_id":pid,"patient_name":patient["name"],"guarantor_id":gid,"guarantor":head["name"],"plan_id":id,"title":p["title"],
          "status":p["status"],"number":line["number"],"due":due,"amount_cents":amount,"due_cents":d["due_cents"],"remaining_cents":d["remaining_cents"],"credit_cents":credits,
          "state":state,"note":note,"mandate_id":m.map(|r|&r["id"]),"authorization":m.map(|r|&r["status"]),"expired":expired,
          "last_id":last.map(|e|&e["id"]),"pending":pending,"can_enroll":!changed&&!inactive&&!held&&!pending&&amount>0&&p["status"]=="active"});
        row["digest"] = json!(sha256_hex(
            &json!([row, today, d["charges"], d["schedule"]]).to_string()
        ));
        Ok(row)
    }
}
async fn index(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let ctx = Context::load(&c)?;
    // Load the timeline with the balances. The session's last state may be
    // older than another cashier's receipt or change of authorization.
    let mut history = BTreeMap::<i64, Vec<Value>>::new();
    for item in ctx.mandates.iter().chain(ctx.results.iter()) {
        let mut h = json!({});
        for key in [
            "id",
            "created_at",
            "recorded_by",
            "action",
            "status",
            "method",
            "reference",
            "limit_cents",
            "through",
            "resolution",
            "reason",
            "amount_cents",
            "number",
            "family_receipt_id",
            "payment_id",
        ] {
            if let Some(value) = item.get(key) {
                h[key] = value.clone();
            }
        }
        history
            .entry(integer(item, "plan_id")?)
            .or_default()
            .push(h);
    }
    let mut rows = vec![];
    for p in list(&c, "payment_plans")? {
        if p["status"] == "active" || current(&ctx.mandates, integer(&p, "id")?).is_some() {
            let mut row = ctx.summary(&ctx.plans.details(&c, &p)?)?;
            let mut events = history.remove(&integer(&p, "id")?).unwrap_or_default();
            events.sort_by_key(|h| std::cmp::Reverse(h["id"].as_i64()));
            row["history"] = Value::Array(events);
            rows.push(row);
        }
    }
    audit(&c, "review_installments", "payment_plans", 0)?;
    Ok(Json(json!({"today":Local::now().date_naive(),"rows":rows})))
}
fn checked(c: &Connection, v: &Value, ctx: &Context) -> ApiResult<(Value, Value)> {
    let p = on_patient(
        c,
        integer(v, "patient_id")?,
        "payment_plans",
        integer(v, "plan_id")?,
    )?;
    let d = ctx.plans.details(c, &p)?;
    let row = ctx.summary(&d)?;
    if row["digest"] != text(v, "digest")? {
        return Err(conflict(
            "The account or authorization changed. Review this schedule again.",
        ));
    }
    Ok((row, d))
}
async fn edit(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let action = text(&v, "action")?;
    let mut keys = vec![
        "patient_id",
        "plan_id",
        "action",
        "digest",
        "confirm",
        "request_id",
    ];
    if action == "enroll" {
        keys.extend(["reference", "method", "through", "limit_cents"]);
    }
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, ENROLL, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let ctx = Context::load(&tx)?;
    let (row, _) = checked(&tx, &v, &ctx)?;
    let prior = current(&ctx.mandates, integer(&row, "plan_id")?);
    let mut next = json!({"plan_id":row["plan_id"],"patient_id":row["patient_id"],"previous_id":row["mandate_id"],"action":action,"request_id":v["request_id"],"fingerprint":fp});
    if action == "enroll" {
        if row["can_enroll"] != true
            || prior.is_some_and(|r| r["status"] != "revoked" && row["expired"] != true)
        {
            return Err(conflict(
                "Review eligibility and retire any current authorization first.",
            ));
        }
        choice(&v, "method", &["card", "eft"])?;
        let through = canonical_day(text(&v, "through")?)?;
        let limit = cashier::positive(&v, "limit_cents")?;
        let reference = reference_code(&v, "reference")?;
        if through < Local::now().date_naive() {
            return Err(bad("Choose an authorization end date on or after today."));
        }
        if ctx
            .mandates
            .iter()
            .any(|x| x["action"] == "enroll" && x["reference"] == reference)
        {
            return Err(conflict("An authorization already uses this reference."));
        }
        for key in ["patient_name", "guarantor", "guarantor_id"] {
            next[key] = row[key].clone();
        }
        next["reference"] = json!(reference);
        next["limit_cents"] = json!(limit);
        next["through"] = json!(through);
        next["method"] = v["method"].clone();
        next["status"] = json!("active");
    } else {
        let p = prior.ok_or_else(|| conflict("No authorization is on file."))?;
        next["status"] = json!(match action {
            "pause" if p["status"] == "active" => "paused",
            "resume"
                if p["status"] == "paused"
                    && row["can_enroll"] == true
                    && row["expired"] == false =>
                "active",
            "revoke" if p["status"] != "revoked" => "revoked",
            _ => return Err(conflict("Review the current authorization.")),
        });
        copy_authorization(p, &mut next);
    }
    let saved = create(&tx, ENROLL, next)?;
    tx.commit()?;
    Ok(Json(saved))
}

fn copy_authorization(p: &Value, next: &mut Value) {
    for key in [
        "patient_name",
        "guarantor",
        "guarantor_id",
        "reference",
        "method",
        "through",
        "limit_cents",
    ] {
        next[key] = p[key].clone();
    }
}
