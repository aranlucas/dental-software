//! Finance worklist for existing, unapplied payment dollars. Automatic
//! suggestions stay within one patient's chart. Manual payer splits must
//! match actual submitted services and any reviewed service-level outcome.
use super::*;
use accounts::{allocation_active, ledger_day};
use history::{History, key};
use std::collections::BTreeSet;
use workflow::{create, signed_attempt};

pub(crate) const RUN: &str = "credit_allocation_runs";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/credit-manager.js",
            asset(
                "text/javascript",
                include_str!("../../static/credit-manager.js"),
            ),
        )
        .route(
            "/credit-manager.css",
            asset("text/css", include_str!("../../static/credit-manager.css")),
        )
        .route("/api/income/credits", get(work))
        .route("/api/income/preview", post(preview))
        .route("/api/income/allocate", post(allocate))
}
#[derive(Default)]
struct Chart {
    credits: Vec<Value>,
    charges: Vec<Value>,
}
fn amount(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or_default()
}
fn stale() -> ApiError {
    conflict("An account changed. Refresh the credits and review the selection again.")
}
fn payer_limit(claim: &Value, service: i64, open: i64, outcome: Option<&Value>, used: i64) -> i64 {
    if service == 0
        || claim["status"] != "received"
        || claim["outcome_reconciliation_required"] == true
        || !claim["procedure_ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|v| v == service))
    {
        return 0;
    }
    if claim["outcome_id"].is_null() {
        return open;
    }
    let Some(line) = outcome
        .filter(|o| o["id"] == claim["outcome_id"] && o["claim_id"] == claim["id"])
        .and_then(|o| o["lines"].as_array())
        .and_then(|lines| lines.iter().find(|l| l["procedure_id"] == service))
    else {
        return 0;
    };
    (amount(line, "payment_cents") - used).max(0).min(open)
}

// Apply the same service rules to existing individual allocation and
// payment plan paths. Supplemental payments share the primary receipt's cap.
pub(crate) fn guard_payer(
    c: &Connection,
    claim_id: i64,
    charge: &Value,
    amount: i64,
    applied: &BTreeMap<i64, i64>,
) -> ApiResult<()> {
    let claim = record(c, "claims", claim_id)?;
    let outcome = claim["outcome_id"]
        .as_i64()
        .map(|id| record(c, "claim_outcomes", id))
        .transpose()?;
    let mut used = 0;
    for (&id, &n) in applied {
        let source = record(c, "ledger", id)?;
        if source["kind"] == "payment" && source["claim_id"] == claim_id {
            used += n;
        }
    }
    if claim["patient_id"] != charge["patient_id"]
        || charge["kind"] != "charge"
        || payer_limit(
            &claim,
            key(charge, "procedure_id"),
            amount,
            outcome.as_ref(),
            used,
        ) < amount
    {
        return Err(conflict(
            "Apply insurance to a service on its received claim within the reviewed payment breakdown.",
        ));
    }
    Ok(())
}

fn accounts(c: &Connection, day: NaiveDate) -> ApiResult<BTreeMap<i64, Value>> {
    let h = History::load(c, day)?;
    let mut charts = BTreeMap::<i64, Chart>::new();
    let plans = list(c, "payment_plans")?
        .into_iter()
        .filter(|p| p["status"] == "active")
        .flat_map(|p| {
            p["charge_snapshots"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| key(s, "id"))
                .collect::<Vec<_>>()
        })
        .collect::<BTreeSet<_>>();
    let claims = history::indexed(c, "claims")?;
    let outcomes = history::indexed(c, "claim_outcomes")?;
    let mut unapplied_payers = BTreeSet::new();
    for id in h.roots.keys() {
        if let Some(claim) = h.ledger[id]["claim_id"].as_i64()
            && h.available(*id)? > 0
        {
            unapplied_payers.insert(claim);
        }
    }
    let pending = claims
        .values()
        .filter(|cl| {
            matches!(cl["status"].as_str(), Some("draft" | "ready" | "submitted"))
                || cl["outcome_reconciliation_required"] == true
                || unapplied_payers.contains(&key(cl, "id"))
        })
        .flat_map(|cl| {
            cl["procedure_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
        })
        .collect::<BTreeSet<_>>();
    let mut paid = BTreeMap::<(i64, i64), i64>::new();
    for a in &h.allocations {
        if allocation_active(a, day)? {
            let credit = &h.ledger[&key(a, "credit_id")];
            let charge = &h.ledger[&key(a, "charge_id")];
            if let (Some(claim), Some(service)) =
                (credit["claim_id"].as_i64(), charge["procedure_id"].as_i64())
                && credit["kind"] == "payment"
            {
                *paid.entry((claim, service)).or_default() += integer(a, "amount_cents")?;
            }
        }
    }
    for &id in h.roots.keys() {
        let n = h.available(id)?;
        if n == 0 {
            continue;
        }
        let mut row = h.source(id)?;
        row["remaining_cents"] = json!(n);
        let pid = integer(&row, "patient_id")?;
        charts.entry(pid).or_default().credits.push(row);
    }
    for (&id, line) in &h.ledger {
        let Some(chart) = charts.get_mut(&key(line, "patient_id")) else {
            continue;
        };
        if integer(line, "amount_cents")? <= 0
            || line["kind"] == "refund"
            || !line["transfer_id"].is_null()
        {
            continue;
        }
        let n = h.available(id)?;
        if n == 0 {
            continue;
        }
        let mut row = h.charge(line)?;
        row["open_cents"] = json!(n);
        row["age_day"] = json!(if accounts::opening(line) {
            date(line, "aging_date")?
        } else {
            ledger_day(line)?
        });
        row["plan"] = json!(plans.contains(&id));
        row["pending"] = json!(pending.contains(&key(line, "procedure_id")));
        chart.charges.push(row);
    }
    let mut out = BTreeMap::new();
    for (pid, mut chart) in charts {
        chart.credits.sort_by_key(|r| {
            (
                r["receipt_date"].as_str().unwrap_or("").to_owned(),
                key(r, "credit_id"),
            )
        });
        chart.charges.sort_by_key(|r| {
            (
                r["age_day"].as_str().unwrap_or("").to_owned(),
                key(r, "charge_id"),
            )
        });
        for credit in &mut chart.credits {
            if let Some(id) = credit["claim_id"].as_i64() {
                let cl = claims.get(&id).ok_or_else(stale)?;
                if cl["patient_id"] != pid {
                    return Err(stale());
                }
                let limits = chart
                    .charges
                    .iter()
                    .map(|debit| {
                        (
                            key(debit, "charge_id"),
                            payer_limit(
                                cl,
                                key(debit, "procedure_id"),
                                amount(debit, "open_cents"),
                                outcomes.get(&key(cl, "outcome_id")),
                                paid.get(&(key(cl, "id"), key(debit, "procedure_id")))
                                    .copied()
                                    .unwrap_or(0),
                            ),
                        )
                    })
                    .collect::<BTreeMap<_, _>>();
                credit["limits"] = json!(limits);
                credit["outcome_id"] = cl["outcome_id"].clone();
            }
        }
        let patient = h.patients.get(&pid).ok_or_else(stale)?;
        let mut data = json!({"patient_id":pid,"name":h.name(pid),"day":day,"status":patient["status"],"guarantor_id":patient["guarantor_id"],"credits":chart.credits,"charges":chart.charges});
        data["digest"] = json!(sha256_hex(&data.to_string()));
        out.insert(pid, data);
    }
    Ok(out)
}
async fn work(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let day = Local::now().date_naive();
    Ok(Json(
        json!({"today":day,"rows":accounts(&c,day)?.into_values().collect::<Vec<_>>()}),
    ))
}
fn split(credit: &Value, charge: &Value, n: i64) -> Value {
    json!({"credit_id":credit["credit_id"],"receipt_id":credit["receipt_id"],"payer":credit["payer"],"claim_id":credit["claim_id"],"charge_id":charge["charge_id"],"service_date":charge["service_date"],"code":charge["code"],"provider":charge["provider"],"site":charge["site"],"pending":charge["pending"],"plan":charge["plan"],"amount_cents":n})
}
fn automatic(chart: &Value, prefer: bool) -> ApiResult<Vec<Value>> {
    let mut result = vec![];
    let mut open = chart["charges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| {
            l["plan"] != true
                && l["pending"] != true
                && matches!(l["category"].as_str(), Some("procedure" | "other"))
        })
        .map(|l| (l, amount(l, "open_cents")))
        .collect::<Vec<_>>();
    for credit in chart["credits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["payer"] == "patient")
    {
        let mut left = integer(credit, "remaining_cents")?;
        let name = credit["receipt_provider"].as_str().unwrap_or("");
        if prefer {
            open.sort_by_key(|(l, _)| {
                (
                    !name.is_empty() && l["provider"] != name,
                    l["age_day"].as_str().unwrap_or(""),
                    key(l, "charge_id"),
                )
            });
        }
        for (charge, available) in &mut open {
            if left <= 0 {
                break;
            }
            let n = left.min(*available);
            if n > 0 {
                result.push(split(credit, charge, n));
                left -= n;
                *available -= n;
            }
        }
    }
    if result.is_empty() {
        return Err(conflict(
            "Select charts with patient cash and ordinary charges outside pending claims and active plans.",
        ));
    }
    Ok(result)
}
fn manual(chart: &Value, v: &Value) -> ApiResult<Vec<Value>> {
    let id = integer(v, "credit_id")?;
    let credit = chart["credits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["credit_id"] == id)
        .ok_or_else(stale)?;
    let items = v["splits"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 100)
        .ok_or_else(|| bad("Choose 1 to 100 allocation amounts."))?;
    let mut result = vec![];
    let mut left = integer(credit, "remaining_cents")?;
    let mut seen = BTreeSet::new();
    for input in items {
        object(input, &["charge_id", "amount_cents"])?;
        let charge_id = integer(input, "charge_id")?;
        if !seen.insert(charge_id) {
            return Err(bad("Choose a charge once per payment."));
        }
        let charge = chart["charges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["charge_id"] == charge_id)
            .ok_or_else(stale)?;
        let n = integer(input, "amount_cents")?;
        if n <= 0 || n > integer(charge, "open_cents")? || n > left {
            return Err(bad(
                "Enter a positive amount within the open charge and payment credit.",
            ));
        }
        if credit["payer"] == "insurance" && n > amount(&credit["limits"], &charge_id.to_string()) {
            return Err(conflict(
                "Check the claim and its remaining payment on this service.",
            ));
        }
        if charge["plan"] == true && credit["payer"] == "patient" {
            return Err(conflict(
                "Apply patient credit to active installments in Payment plans.",
            ));
        }
        result.push(split(credit, charge, n));
        left -= n;
    }
    Ok(result)
}
fn proposal(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["mode", "charts", "credit_id", "splits"])?;
    choice(v, "mode", &["manual", "oldest", "provider"])?;
    let which = v["charts"]
        .as_array()
        .filter(|arr| (1..=50).contains(&arr.len()))
        .ok_or_else(|| bad("Choose 1 to 50 patient accounts."))?;
    let custom = v["mode"] == "manual";
    if custom && which.len() != 1
        || !custom && (!v["credit_id"].is_null() || !v["splits"].is_null())
    {
        return Err(bad(
            "Enter manual amounts for a single payment on one chart.",
        ));
    }
    let day = Local::now().date_naive();
    let current = accounts(c, day)?;
    let mut charts = vec![];
    let mut total = 0i64;
    let mut count = 0;
    let mut seen = BTreeSet::new();
    for request in which {
        object(request, &["patient_id", "digest"])?;
        let pid = integer(request, "patient_id")?;
        let data = current.get(&pid).ok_or_else(stale)?;
        if data["digest"] != request["digest"] {
            return Err(stale());
        }
        if !seen.insert(pid) {
            return Err(bad("Select a chart only once."));
        }
        let rows = if custom {
            manual(data, v)?
        } else {
            automatic(data, v["mode"] == "provider")?
        };
        count += rows.len();
        if count > 200 {
            return Err(bad(
                "Review at most 200 allocations at a time. Select fewer charts.",
            ));
        }
        let cents = rows.iter().map(|r| amount(r, "amount_cents")).sum::<i64>();
        total += cents;
        charts.push(json!({"patient_id":pid,"name":data["name"],"digest":data["digest"],"amount_cents":cents,"splits":rows}));
    }
    let mut view =
        json!({"day":day,"mode":v["mode"],"charts":charts,"count":count,"amount_cents":total});
    view["digest"] = json!(sha256_hex(&view.to_string()));
    Ok(view)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(proposal(&c, &v)?))
}
async fn allocate(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "request",
            "digest",
            "expected_cents",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, RUN, &v)?;
    if let Some(saved) = old {
        return Ok(Json(saved));
    }
    let mut out = proposal(&tx, &v["request"])?;
    if out["digest"] != v["digest"] || out["amount_cents"] != v["expected_cents"] {
        return Err(stale());
    }
    for chart in out["charts"].as_array_mut().unwrap() {
        let pid = integer(chart, "patient_id")?;
        for part in chart["splits"].as_array_mut().unwrap() {
            let item = insert(
                &tx,
                "allocations",
                json!({"patient_id":pid,"status":"active","credit_id":part["credit_id"],"charge_id":part["charge_id"],
         "amount_cents":part["amount_cents"],"effective_date":Local::now().date_naive(),"allocation_request":v["request_id"]}),
            )?;
            part["allocation_id"] = item["id"].clone();
        }
    }
    out["request_id"] = v["request_id"].clone();
    out["fingerprint"] = json!(fp);
    let result = create(&tx, RUN, out)?;
    tx.commit()?;
    Ok(Json(result))
}
