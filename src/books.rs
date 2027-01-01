//! Local financial controls. Patient balances have one source of truth, the
//! immutable ledger. Bank movements and journal entries never update it.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{object, optional, past_day};
mod journal;
mod report;
pub(super) const RECORDS: &[&str] = &[
    "deposits",
    "journal_accounts",
    "journal_entries",
    "reconciliations",
    "day_closeouts",
];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/books.js",
            asset("text/javascript", include_str!("../static/books.js")),
        )
        .route(
            "/books.css",
            asset("text/css", include_str!("../static/books.css")),
        )
        .route("/api/books/deposits", post(deposit))
        .route("/api/books/deposits/{id}/void", post(void))
        .route("/api/books/accounts", post(journal::create_account))
        .route("/api/books/journal", post(journal::post_entry))
        .route("/api/books/journal/{id}/reverse", post(journal::reverse))
        .route("/api/books/reconcile", post(reconcile))
        .route("/api/books/period", get(report::period))
        .route("/api/books/day", get(report::day))
        .route("/api/books/close", post(report::close))
}
fn bounded(v: &Value, key: &str) -> ApiResult<i64> {
    let n = integer(v, key)?;
    if n.unsigned_abs() > 1_000_000_000_000 {
        return Err(bad("The entered amount exceeds the supported range"));
    }
    Ok(n)
}
fn add(a: i64, b: i64) -> ApiResult<i64> {
    a.checked_add(b)
        .ok_or_else(|| bad("Financial total exceeds the supported range"))
}
fn business_date(line: &Value) -> ApiResult<NaiveDate> {
    if line.get("service_date").is_some() {
        return date(line, "service_date");
    }
    // Older data can predate mandatory local service dates.
    canonical_day(
        text(line, "created_at")?
            .get(..10)
            .ok_or_else(|| bad("Invalid ledger date"))?,
    )
}
fn check_reference(c: &Connection, kind: &str, v: &Value) -> ApiResult<String> {
    let reference = text(v, "reference")?;
    if reference.len() > 150 {
        return Err(bad("Keep the reference under 150 bytes"));
    }
    if list(c, kind)?.iter().any(|r| {
        r["reference"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(reference))
    }) {
        return Err(conflict(
            "Reference already in use. Review the prior transaction.",
        ));
    }
    Ok(reference.to_string())
}
fn bank_open(c: &Connection, account: &str, day: NaiveDate) -> ApiResult<()> {
    if !journal::chart(c)?
        .get(account)
        .is_some_and(|a| a["category"] == "bank")
    {
        return Err(bad("Choose a bank account"));
    }
    if let Some(r) = list(c, "reconciliations")?
        .iter()
        .rfind(|r| r["bank"] == account)
        && date(r, "end")? >= day
    {
        return Err(conflict(
            "The bank statement is already reconciled through this date",
        ));
    }
    Ok(())
}
fn method(line: &Value) -> &str {
    line["payment_method"]
        .as_str()
        .filter(|m| cashier::METHODS.contains(m))
        .unwrap_or("other")
}

async fn deposit(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "reference",
            "bank",
            "day",
            "ledger_ids",
            "expected_cents",
            "note",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "deposits", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let bank = text(&v, "bank")?;
    let day = past_day(&v, "day")?;
    bank_open(&tx, bank, day)?;
    let reference = check_reference(&tx, "deposits", &v)?;
    let ids = v["ledger_ids"]
        .as_array()
        .filter(|a| (1..=500).contains(&a.len()))
        .ok_or_else(|| bad("Select 1–500 receipts or refunds"))?;
    // A payment is available again from the effective day of its void.
    // Earlier re-deposits would double count it in a historical period.
    let mut deposited = BTreeSet::new();
    for prior in list(&tx, "deposits")? {
        if prior["status"] == "void" && date(&prior, "void_day")? <= day {
            continue;
        }
        for line in prior["lines"]
            .as_array()
            .ok_or_else(|| bad("Invalid deposit lines"))?
        {
            deposited.insert(integer(line, "ledger_id")?);
        }
    }
    let mut selected = BTreeSet::new();
    let mut net = 0;
    let mut by_method = BTreeMap::new();
    let mut lines = vec![];
    let mut checkouts = BTreeSet::new();
    for id in ids {
        let id = id.as_i64().ok_or_else(|| bad("Invalid receipt ID"))?;
        if !selected.insert(id) || deposited.contains(&id) {
            return Err(conflict("A receipt is duplicated or already deposited"));
        }
        let entry = record(&tx, "ledger", id)?;
        if !matches!(entry["kind"].as_str(), Some("payment" | "refund"))
            || business_date(&entry)? > day
        {
            return Err(bad(
                "Select only payments and refunds on or before the deposit date",
            ));
        }
        if let Some(key) = entry["checkout_id"].as_str() {
            checkouts.insert(key.to_owned());
        }
        let patient = record(&tx, "patients", integer(&entry, "patient_id")?)?;
        let amount = -integer(&entry, "amount_cents")?;
        let pay_method = method(&entry).to_owned();
        let bucket = by_method.entry(pay_method.clone()).or_insert(0);
        *bucket = add(*bucket, amount)?;
        net = add(net, amount)?;
        lines.push(json!({"ledger_id":id,"kind":entry["kind"],"patient_id":patient["id"],"name":patient["name"],"method":pay_method,
            "service_date":business_date(&entry)?,"amount_cents":amount,"reference":entry.get("payment_reference").unwrap_or(&entry["remittance_reference"])}));
    }
    for receipt in list(&tx, "family_receipts")? {
        if checkouts.contains(text(&receipt["request"], "request_id")?)
            && receipt["entries"].as_array().is_some_and(|a| {
                a.iter()
                    .any(|p| !selected.contains(&p["payment_id"].as_i64().unwrap_or(0)))
            })
        {
            return Err(bad("Include every payment split on the family receipt"));
        }
    }
    for remittance in list(&tx, "remittances")? {
        let ids = remittance["links"]
            .as_array()
            .ok_or_else(|| bad("Invalid payer receipt"))?
            .iter()
            .filter_map(|l| l["payment_id"].as_i64())
            .collect::<BTreeSet<_>>();
        if !selected.is_disjoint(&ids) && !ids.is_subset(&selected) {
            return Err(bad("Include every payment on the payer remittance"));
        }
    }
    if v["confirm"] != true || net != bounded(&v, "expected_cents")? {
        return Err(conflict("Confirm the deposit against the selected total"));
    }
    let out = workflow::create(
        &tx,
        "deposits",
        json!({"request":v,"reference":reference,"bank":bank,"day":day,"status":"posted","events":[],
        "lines":lines,"net_cents":net,"methods":by_method,"note":optional(&v,"note")?}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}

fn used_ids(deposits: &[Value], as_of: NaiveDate) -> ApiResult<BTreeSet<i64>> {
    let mut used = BTreeSet::new();
    for d in deposits {
        if date(d, "day")? > as_of || (d["status"] == "void" && date(d, "void_day")? <= as_of) {
            continue;
        }
        for l in d["lines"]
            .as_array()
            .ok_or_else(|| bad("Invalid deposit lines"))?
        {
            used.insert(integer(l, "ledger_id")?);
        }
    }
    Ok(used)
}

async fn void(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut d = record(&tx, "deposits", id)?;
    workflow::check_revision(&d, &v)?;
    if d["status"] != "posted" {
        return Err(conflict("Only a posted deposit can be voided"));
    }
    // Never invalidate an already matched bank line or rewrite a locked period.
    let bank = text(&d, "bank")?;
    bank_open(&tx, bank, Local::now().date_naive())?;
    let key = format!("deposit-{id}");
    for r in list(&tx, "reconciliations")?
        .iter()
        .filter(|r| r["bank"] == bank)
    {
        if r["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["key"] == key))
        {
            return Err(conflict("A cleared deposit cannot be voided"));
        }
    }
    d["void_day"] = json!(Local::now().date_naive());
    workflow::transition(
        &tx,
        "deposits",
        &mut d,
        json!({"status":"void","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(d))
}

fn pending_bank(
    c: &Connection,
    bank: &str,
    as_of: NaiveDate,
    entries: &[journal::Posting],
) -> ApiResult<(Option<Value>, Vec<Value>)> {
    let reconciled = list(c, "reconciliations")?;
    let mut used = BTreeSet::new();
    let mut last = None;
    for r in reconciled.iter().filter(|r| r["bank"] == bank) {
        for item in r["items"]
            .as_array()
            .ok_or_else(|| bad("Invalid reconciliation"))?
        {
            used.insert(text(item, "key")?.to_string());
        }
        last = Some(r.clone());
    }
    let mut pending = vec![];
    for line in entries {
        if line.account == bank && line.day <= as_of && !used.contains(&line.key) {
            pending.push(json!({"key":line.key,"day":line.day,"reference":line.reference,"memo":line.memo,"amount_cents":line.amount_cents}));
        }
    }
    Ok((last, pending))
}

async fn reconcile(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "reference",
            "bank",
            "end",
            "last_id",
            "opening_cents",
            "closing_cents",
            "keys",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "reconciliations", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let bank = text(&v, "bank")?;
    let end = past_day(&v, "end")?;
    bank_open(&tx, bank, end)?;
    let reference = check_reference(&tx, "reconciliations", &v)?;
    let entries = journal::entries(&tx)?;
    let (last, pending) = pending_bank(&tx, bank, end, &entries)?;
    if last.as_ref().map(|r| &r["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "The last bank statement changed. Refresh and review.",
        ));
    }
    let opening = last
        .as_ref()
        .map(|r| integer(r, "closing_cents"))
        .transpose()?
        .unwrap_or(0);
    if opening != bounded(&v, "opening_cents")? {
        return Err(conflict(
            "Opening balance must match the last reconciled balance. Record any initial funding as a journal entry.",
        ));
    }
    let mut selected = BTreeSet::new();
    let mut cleared = vec![];
    let mut closing = opening;
    for item in v["keys"]
        .as_array()
        .ok_or_else(|| bad("Select the cleared transactions"))?
    {
        let key = item
            .as_str()
            .ok_or_else(|| bad("Invalid transaction key"))?;
        if !selected.insert(key) {
            return Err(bad("Duplicate bank transaction"));
        }
        let line = pending
            .iter()
            .find(|p| p["key"] == key)
            .ok_or_else(|| conflict("A selected bank item is not available"))?;
        closing = add(closing, integer(line, "amount_cents")?)?;
        cleared.push(line.clone());
    }
    if v["confirm"] != true || bounded(&v, "closing_cents")? != closing {
        return Err(conflict(
            "The cleared balance must match the statement before locking",
        ));
    }
    let result = workflow::create(
        &tx,
        "reconciliations",
        json!({"bank":bank,"request":v,"reference":reference,"opening_cents":opening,
       "closing_cents":closing,"items":cleared,"end":end,"previous_id":v["last_id"],"status":"locked"}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
/// Keep the payable and both sides of its posting in the caller's transaction.
/// Separate from patient services, with no path to the patient subledger.
pub(super) fn supply_post(
    c: &Connection,
    document: &Value,
    pair: (&str, &str),
    amount: i64,
) -> ApiResult<i64> {
    let day = past_day(document, "day")?;
    let debit = pair.0;
    let credit = pair.1;
    for code in [debit, credit] {
        if !matches!(code, "5000" | "5400" | "2000") {
            bank_open(c, code, day)?;
        }
    }
    let v = json!({"day":day,"reference":document["reference"],"memo":document["memo"],"supply_invoice_id":document["invoice_id"]});
    let entry = journal::record_entry(
        c,
        &v,
        vec![
            json!({"account":debit,"amount_cents":amount}),
            json!({"account":credit,"amount_cents":-amount}),
        ],
        None,
    )?;
    integer(&entry, "id")
}
