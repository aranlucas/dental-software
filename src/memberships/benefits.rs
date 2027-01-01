//! Enroll from a current signed household offer. Display and ledger paths
//! share price rules. Each member has an independent cap and allowance log.
use super::*;
use workflow::{check_revision, on_patient, transition};
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/member-benefits.js",
            asset(
                "text/javascript",
                include_str!("../../static/member-benefits.js"),
            ),
        )
        .route("/api/memberships/activate", post(activate))
        .route("/api/memberships/reverse", post(reverse))
}
async fn activate(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "id",
            "revision",
            "decision_id",
            "price_cents",
            "first_due_date",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, SIGNUP, &v)?;
    if let Some(p) = prior {
        return Ok(Json(p));
    }
    let pid = integer(&v, "patient_id")?;
    let mut r = on_patient(&tx, pid, OFFER, integer(&v, "id")?)?;
    check_revision(&r, &v)?;
    if r["status"] != "signed" || r["decision_id"] != v["decision_id"] {
        return Err(conflict("Select a signed offer."));
    }
    let decision = on_patient(&tx, pid, DECISION, integer(&v, "decision_id")?)?;
    let s = &r["snapshot"];
    let h = &s["household"];
    if decision["choice"] != "signed"
        || decision["offer_id"] != r["id"]
        || decision["agreement_digest"] != sha256_hex(&s.to_string())
        || v["price_cents"] != h["price_cents"]
        || v["first_due_date"] != s["start"]
    {
        return Err(conflict(
            "Review the signed price and due dates before activation.",
        ));
    }
    agreements::require_current(&tx, &r)?;
    let payer = integer(h, "guarantor_id")?;
    let title = format!(
        "Membership · {} · {} to {}",
        text(s, "name")?,
        text(s, "start")?,
        text(s, "through")?
    );
    let charge = insert(
        &tx,
        "ledger",
        json!({"kind":"charge","patient_id":payer,"description":title,"amount_cents":h["price_cents"],"membership_offer_id":r["id"]}),
    )?;
    let n = s["schedule"]
        .as_array()
        .ok_or_else(|| bad("Missing agreement schedule."))?
        .len();
    let mut plan = payment_plans::prepare(
        &tx,
        json!({"patient_id":payer,"charge_ids":[charge["id"]],"title":title,"frequency":"monthly","first_due_date":s["start"],"installment_count":n}),
    )?;
    if plan["schedule"] != s["schedule"] || plan["principal_cents"] != s["household"]["price_cents"]
    {
        return Err(conflict(
            "The payment schedule no longer matches the signed offer.",
        ));
    }
    plan["membership_offer_id"] = r["id"].clone();
    let plan = insert(&tx, "payment_plans", plan)?;
    let signup = create(
        &tx,
        SIGNUP,
        json!({"patient_id":payer,"offer_id":r["id"],"decision_id":decision["id"],"charge_id":charge["id"],"payment_plan_id":plan["id"],
   "price_cents":h["price_cents"],"start":s["start"],"through":s["through"],"plan_id":s["plan_id"],"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    for person in h["members"]
        .as_array()
        .ok_or_else(|| bad("Missing household."))?
    {
        create(
            &tx,
            TERM,
            json!({"patient_id":person["id"],"offer_id":r["id"],"signup_id":signup["id"],"plan_id":s["plan_id"],"price_cents":person["price_cents"],
     "start":s["start"],"through":s["through"],"status":"enrolled","events":[]}),
        )?;
    }
    r["signup_id"] = signup["id"].clone();
    transition(
        &tx,
        OFFER,
        &mut r,
        json!({"status":"active","signup_id":signup["id"]}),
    )?;
    tx.commit()?;
    Ok(Json(signup))
}

pub(crate) fn current(c: &Connection, pid: i64, day: NaiveDate) -> ApiResult<Option<Value>> {
    for term in list(c, TERM)?
        .into_iter()
        .rev()
        .filter(|x| x["patient_id"] == pid && x["status"] == "enrolled")
    {
        if date(&term, "start")? <= day && date(&term, "through")? >= day {
            return Ok(Some(term));
        }
    }
    Ok(None)
}
fn credited(c: &Connection) -> ApiResult<BTreeSet<i64>> {
    list(c, RETURN)?
        .iter()
        .map(|r| integer(r, "use_id"))
        .collect()
}
pub(crate) fn has_discount(c: &Connection, lines: &[Value]) -> ApiResult<bool> {
    let ids = lines
        .iter()
        .map(|l| integer(l, "procedure_id"))
        .collect::<ApiResult<BTreeSet<_>>>()?;
    let undo = credited(c)?;
    for used in list(c, USE)?
        .iter()
        .filter(|u| u["discount_cents"].as_i64().is_some_and(|x| x > 0))
    {
        if ids.contains(&integer(used, "procedure_id")?) && !undo.contains(&integer(used, "id")?) {
            return Ok(true);
        }
    }
    Ok(false)
}
pub(super) fn remaining(c: &Connection, term: &Value) -> ApiResult<savings::Usage> {
    let undo = credited(c)?;
    let mut usage = savings::Usage::default();
    for used in list(c, USE)?.iter().filter(|u| u["term_id"] == term["id"]) {
        if undo.contains(&integer(used, "id")?) {
            continue;
        }
        let n = integer(used, "discount_cents")?;
        if n <= 0 {
            continue;
        }
        usage.saved += n;
        if let Some(label) = used["line"]["label"].as_str().filter(|s| !s.is_empty()) {
            *usage.counts.entry(label.into()).or_default() += 1;
        }
    }
    Ok(usage)
}
pub(super) fn benefit(
    c: &Connection,
    term: &Value,
    day: NaiveDate,
    p: &Value,
    usage: &mut savings::Usage,
) -> ApiResult<Value> {
    let billed = integer(p, "fee_cents")?;
    let raw = p["code"].as_str().unwrap_or("");
    let denial = |reason: &str| json!({"fee_cents":billed,"discount_cents":0,"net_cents":billed,"source":reason,"code":raw});
    if code(raw).is_err() {
        return Ok(denial("nonstandard"));
    }
    if agreements::insured(c, integer(term, "patient_id")?, day, day)? {
        return Ok(denial("insurance"));
    }
    let version = record(c, PLAN, integer(term, "plan_id")?)?;
    savings::line(
        c,
        &version["definition"],
        usage,
        &p["service_location"]["id"],
        day,
        raw,
        billed,
    )
}
/// Invoked once from the same transaction as the immutable procedure charge.
pub(crate) fn completed(c: &Connection, p: &Value, charge: &Value) -> ApiResult<()> {
    let pid = integer(p, "patient_id")?;
    let today = accounts::ledger_day(charge)?;
    let Some(term) = current(c, pid, today)? else {
        return Ok(());
    };
    let mut usage = remaining(c, &term)?;
    let line = benefit(c, &term, today, p, &mut usage)?;
    let n = integer(&line, "discount_cents")?;
    let mut result = json!({"patient_id":pid,"term_id":term["id"],"service_date":today,"procedure_id":p["id"],"charge_id":charge["id"],"discount_cents":n,"line":line});
    if n > 0 {
        let row = adjustment(c, charge, &term, p, -n, None)?;
        let allocation = apply(c, pid, &row, charge, n)?;
        result["discount_id"] = row["id"].clone();
        result["allocation_id"] = allocation["id"].clone();
    }
    create(c, USE, result)?;
    Ok(())
}
fn adjustment(
    c: &Connection,
    charge: &Value,
    term: &Value,
    p: &Value,
    n: i64,
    corrects: Option<i64>,
) -> ApiResult<Value> {
    let title = if corrects.is_some() {
        "Reverse membership discount"
    } else {
        "Membership discount"
    };
    let mut item = json!({"kind":"adjustment","provider":p["provider"],"patient_id":term["patient_id"],"membership_term_id":term["id"],"membership_charge_id":charge["id"],
  "amount_cents":n,"description":format!("{title} · {} · charge #{}",text(p,"code")?,charge["id"])});
    if let Some(id) = corrects {
        item["membership_reversal_id"] = json!(id)
    }
    if let Some(site) = charge.get("service_location") {
        item["service_location"] = site.clone();
    }
    insert(c, "ledger", item)
}
pub(super) fn apply(
    c: &Connection,
    pid: i64,
    credit: &Value,
    charge: &Value,
    n: i64,
) -> ApiResult<Value> {
    insert(
        c,
        "allocations",
        json!({"patient_id":pid,"status":"active","system_kind":"membership","credit_id":credit["id"],"charge_id":charge["id"],"amount_cents":n,"effective_date":Local::now().date_naive()}),
    )
}
async fn reverse(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "use_id",
            "discount_cents",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let reason = text(&v, "reason")?;
    if reason.len() > 1000 {
        return Err(bad("Use a brief reason for this correction."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, RETURN, &v)?;
    if let Some(p) = prior {
        return Ok(Json(p));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "use_id")?;
    let usage = on_patient(&tx, pid, USE, id)?;
    let amount = integer(&usage, "discount_cents")?;
    if amount < 1 || usage["discount_cents"] != v["discount_cents"] || credited(&tx)?.contains(&id)
    {
        return Err(conflict(
            "Review the original discount. It may already be reversed.",
        ));
    }
    let term = on_patient(&tx, pid, TERM, integer(&usage, "term_id")?)?;
    let p = on_patient(&tx, pid, "procedures", integer(&usage, "procedure_id")?)?;
    let charge = on_patient(&tx, pid, "ledger", integer(&usage, "charge_id")?)?;
    let discount = on_patient(&tx, pid, "ledger", integer(&usage, "discount_id")?)?;
    let mut old = on_patient(&tx, pid, "allocations", integer(&usage, "allocation_id")?)?;
    if old["credit_id"] != discount["id"]
        || old["charge_id"] != charge["id"]
        || old["status"] != "active"
        || old["system_kind"] != "membership"
        || old["amount_cents"] != amount
        || discount["amount_cents"] != -amount
        || charge["procedure_id"] != p["id"]
        || discount["membership_charge_id"] != charge["id"]
    {
        return Err(conflict(
            "The original allocation no longer matches the discount.",
        ));
    }
    if list(&tx, "payment_plans")?.iter().any(|p| {
        p["status"] == "active"
            && p["charge_snapshots"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s["id"] == charge["id"]))
    }) {
        return Err(conflict(
            "Review and close the active payment plan for this service before reversing its discount.",
        ));
    }
    let undo = adjustment(
        &tx,
        &charge,
        &term,
        &p,
        amount,
        Some(integer(&discount, "id")?),
    )?;
    old["status"] = json!("reversed");
    old["reversed_date"] = json!(Local::now().date_naive());
    old["reversed_at"] = json!(Utc::now().to_rfc3339());
    old["reversal_reason"] = json!(reason);
    save(&tx, "allocations", integer(&old, "id")?, &old)?;
    let closed = apply(&tx, pid, &discount, &undo, amount)?;
    let result = create(
        &tx,
        RETURN,
        json!({"patient_id":pid,"use_id":id,"term_id":term["id"],"amount_cents":amount,"procedure_id":p["id"],"adjustment_id":undo["id"],"allocation_id":closed["id"],"reason":reason,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
