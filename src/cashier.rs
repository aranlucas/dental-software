//! Guarantor checkout, family credit transfers and statement runs.
//! Recording a receipt never initiates a charge with an outside processor.
use super::*;
pub(super) mod walkouts;
use std::collections::BTreeSet;
use workflow::{object, on_patient, optional};
pub(super) const METHODS: &[&str] = &["cash", "check", "card", "eft", "other"];
pub(super) const GLOBAL: &[&str] = &["statement_runs"];
pub(super) const RECORDS: &[&str] = &[
    walkouts::KIND,
    "family_receipts",
    "credit_transfers",
    "statement_runs",
    "collection_events",
];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(walkouts::routes())
        .route(
            "/cashier.js",
            asset("text/javascript", include_str!("../static/cashier.js")),
        )
        .route(
            "/cashier.css",
            asset("text/css", include_str!("../static/cashier.css")),
        )
        .route("/api/cashier/checkout/preview", post(preview))
        .route("/api/cashier/checkout", post(post_receipt))
        .route("/api/cashier/transfer", post(transfer))
        .route("/api/cashier/statement-runs", post(run_statements))
        .route("/api/cashier/statement-runs/{id}/status", post(run_status))
        .route("/api/cashier/collections", post(collection))
}
fn household(c: &Connection, pid: i64, head: i64) -> ApiResult<Value> {
    let p = record(c, "patients", pid)?;
    if p["guarantor_id"].as_i64().unwrap_or(pid) != head {
        return Err(conflict(
            "The selected patient is no longer in this family. Refresh the account.",
        ));
    }
    Ok(p)
}
pub(super) fn positive(v: &Value, key: &str) -> ApiResult<i64> {
    integer(v, key).and_then(|n| {
        if (1..=100_000_000).contains(&n) {
            Ok(n)
        } else {
            Err(bad("Enter a positive amount of at most $1,000,000"))
        }
    })
}
pub(super) fn previous(c: &Connection, kind: &str, input: &Value) -> ApiResult<Option<Value>> {
    let key = text(input, "request_id")?;
    if !(16..=128).contains(&key.len())
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(bad("Invalid transaction reference"));
    }
    if let Some(prior) = list(c, kind)?
        .into_iter()
        .find(|i| i["request"]["request_id"] == key)
    {
        if &prior["request"] != input {
            return Err(conflict(
                "That transaction reference belongs to a different request.",
            ));
        }
        return Ok(Some(prior));
    }
    Ok(None)
}

fn split(c: &Connection, v: &Value, head: i64) -> ApiResult<Value> {
    object(v, &["patient_id", "amount_cents", "mode", "allocations"])?;
    let pid = integer(v, "patient_id")?;
    let p = household(c, pid, head)?;
    let amount = positive(v, "amount_cents")?;
    choice(v, "mode", &["oldest", "manual", "unallocated"])?;
    let account = accounts::summary(c, pid, Local::now().date_naive())?;
    let mut charges = account["outstanding_charges"]
        .as_array()
        .ok_or_else(|| bad("Invalid account"))?
        .iter()
        .filter(|line| line["kind"] != "refund" && line["transfer_id"].is_null())
        .collect::<Vec<_>>();
    charges.sort_by_key(|l| (accounts::aging_key(l), l["id"].as_i64()));
    let mut remaining = amount;
    let mut items = Vec::new();
    let mut used = BTreeSet::new();
    let mut apply = |charge: &Value, part: i64| -> ApiResult<()> {
        let id = integer(charge, "id")?;
        let open = integer(charge, "outstanding_cents")?;
        if !used.insert(id) || part > remaining || part > open || part <= 0 {
            return Err(conflict(
                "Review the outstanding charges and split amounts before continuing.",
            ));
        }
        remaining -= part;
        items.push(json!({"charge_id":id,"amount_cents":part,"open_cents":open,"service_date":charge["service_date"],"description":charge["description"]}));
        Ok(())
    };
    if v["mode"] == "manual" {
        let choices = v["allocations"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 500)
            .ok_or_else(|| bad("Enter at least one allocation or choose unapplied credit"))?;
        for line in choices {
            object(line, &["charge_id", "amount_cents"])?;
            let id = integer(line, "charge_id")?;
            let charge = charges
                .iter()
                .find(|l| l["id"] == id)
                .ok_or_else(|| conflict("An outstanding charge is no longer available."))?;
            apply(charge, positive(line, "amount_cents")?)?;
        }
    } else {
        if v.get("allocations").is_some_and(|a| a != &json!([])) {
            return Err(bad("Only manual splits can specify charges"));
        }
        if v["mode"] == "oldest" {
            let mut budget = amount;
            for charge in charges {
                if budget == 0 {
                    break;
                }
                let part = integer(charge, "outstanding_cents")?.min(budget);
                apply(charge, part)?;
                budget -= part;
            }
        }
    }
    let balance = integer(&account, "balance_cents")?;
    Ok(
        json!({"patient_id":pid,"name":p["name"],"amount_cents":amount,"balance_before_cents":balance,"balance_after_cents":balance-amount,
        "allocations":items,"unallocated_cents":remaining}),
    )
}
pub(super) fn quote(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "guarantor_id",
            "paid_by",
            "method",
            "reference",
            "received_on",
            "amount_cents",
            "splits",
            "request_id",
        ],
    )?;
    let head = integer(v, "guarantor_id")?;
    let payer = household(c, head, head)?;
    let method = text(v, "method")?;
    choice(v, "method", METHODS)?;
    let reference = optional(v, "reference")?;
    if reference.len() > 100
        || text(v, "paid_by")?.len() > 200
        || matches!(method, "card" | "eft" | "check") && reference.is_empty()
    {
        return Err(bad(
            "Enter a payer name and short receipt reference for cards, checks or transfers. Never record card details.",
        ));
    }
    if method == "card" && reference.chars().filter(char::is_ascii_digit).count() >= 12 {
        return Err(bad(
            "Use a short receipt reference. Do not enter a card number.",
        ));
    }
    let day = workflow::past_day(v, "received_on")?;
    let amount = positive(v, "amount_cents")?;
    let choices = v["splits"]
        .as_array()
        .filter(|s| (1..=40).contains(&s.len()))
        .ok_or_else(|| bad("Choose 1–40 family members"))?;
    let mut used = BTreeSet::new();
    let mut splits = vec![];
    let mut sum = 0;
    let mut left = 0;
    for item in choices {
        if !used.insert(integer(item, "patient_id")?) {
            return Err(bad("Enter one payment split per patient"));
        }
        let allocation = split(c, item, head)?;
        sum += integer(&allocation, "amount_cents")?;
        left += integer(&allocation, "unallocated_cents")?;
        splits.push(allocation);
    }
    if sum != amount {
        return Err(bad("The family splits must equal the payment total"));
    }
    if !reference.is_empty()
        && list(c, "family_receipts")?.iter().any(|r| {
            r["patient_id"] == head
                && r["review"]["method"] == method
                && r["review"]["reference"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(reference))
                && r["review"]["received_on"] == day.to_string()
        })
    {
        return Err(conflict(
            "This family, method, date and reference already have a receipt. Review payment history.",
        ));
    }
    Ok(
        json!({"guarantor_id":head,"guarantor":payer["name"],"paid_by":text(v,"paid_by")?,"received_on":day,"method":method,
        "reference":reference,"amount_cents":amount,"unallocated_cents":left,"splits":splits}),
    )
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    if previous(&c, "family_receipts", &v)?.is_some() {
        return Err(conflict("Payment already recorded. See receipt history."));
    }
    Ok(Json(quote(&c, &v)?))
}
async fn post_receipt(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(&v, &["request", "review", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the reviewed payment"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let q = &v["request"];
    if let Some(prior) = previous(&tx, "family_receipts", q)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let review = quote(&tx, q)?;
    if review != v["review"] {
        return Err(conflict(
            "The account changed after review. Preview this payment again.",
        ));
    }
    let item = record_reviewed(&tx, q, &review)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

/// Keep ledger rows, allocations and the family receipt in one transaction
/// with the caller's plan application or checkout decision.
pub(super) fn record_reviewed(tx: &Connection, q: &Value, review: &Value) -> ApiResult<Value> {
    let mut entries = Vec::new();
    for item in review["splits"].as_array().unwrap() {
        let payment = insert(
            tx,
            "ledger",
            json!({"patient_id":item["patient_id"],"kind":"payment","checkout_id":q["request_id"],
          "description":format!("Patient payment · {}",text(review,"method")?),"amount_cents":item["amount_cents"],
          "payment_method":review["method"],"service_date":review["received_on"],"payment_reference":review["reference"]}),
        )?;
        let mut ids = vec![];
        for line in item["allocations"].as_array().unwrap() {
            let allocation = insert(
                tx,
                "allocations",
                json!({"patient_id":item["patient_id"],"status":"active","credit_id":payment["id"],
                "charge_id":line["charge_id"],"amount_cents":line["amount_cents"],"effective_date":Local::now().date_naive()}),
            )?;
            ids.push(allocation["id"].clone());
        }
        entries.push(json!({"patient_id":item["patient_id"],"payment_id":payment["id"],"allocation_ids":ids}));
    }
    let item = workflow::create(
        tx,
        "family_receipts",
        json!({"patient_id":review["guarantor_id"],"request":q,"review":review,"entries":entries,"status":"posted"}),
    )?;
    Ok(item)
}

async fn transfer(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "guarantor_id",
            "from_id",
            "to_id",
            "credit_id",
            "amount_cents",
            "reason",
            "request_id",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm the credit transfer"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = previous(&tx, "credit_transfers", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let head = integer(&v, "guarantor_id")?;
    household(&tx, head, head)?;
    let from = integer(&v, "from_id")?;
    let to = integer(&v, "to_id")?;
    if from == to {
        return Err(bad("Choose another member of the family"));
    }
    let source = household(&tx, from, head)?;
    let target = household(&tx, to, head)?;
    let credit = on_patient(&tx, from, "ledger", integer(&v, "credit_id")?)?;
    if !credit["claim_id"].is_null()
        || !(credit["kind"] == "payment"
            || accounts::opening(&credit)
            || (credit["kind"] == "adjustment" && credit["transfer_id"].is_string()))
    {
        return Err(bad(
            "Transfer only unapplied patient payments, opening credits or family credit",
        ));
    }
    let amount = positive(&v, "amount_cents")?;
    let a = accounts::summary(&tx, from, Local::now().date_naive())?;
    if integer(&a, "excess_credit_cents")? < amount {
        return Err(conflict("Transfer cannot exceed the patient's net credit"));
    }
    let reason = text(&v, "reason")?;
    let debit = insert(
        &tx,
        "ledger",
        json!({"patient_id":from,"kind":"adjustment","amount_cents":amount,
        "description":format!("Family credit to {} · {reason}",text(&target,"name")?),"transfer_id":v["request_id"],"counterparty_id":to}),
    )?;
    let used = insert(
        &tx,
        "allocations",
        json!({"patient_id":from,"credit_id":credit["id"],"charge_id":debit["id"],"amount_cents":amount,
        "effective_date":Local::now().date_naive(),"system_kind":"transfer","status":"active"}),
    )?;
    let transferred = insert(
        &tx,
        "ledger",
        json!({"patient_id":to,"kind":"adjustment","amount_cents":-amount,
        "description":format!("Family credit from {} · {reason}",text(&source,"name")?),"transfer_id":v["request_id"],"counterparty_id":from}),
    )?;
    let item = workflow::create(
        &tx,
        "credit_transfers",
        json!({"patient_id":head,"request":v,"from":source["name"],"to":target["name"],
        "debit_id":debit["id"],"credit_id":transferred["id"],"allocation_id":used["id"],"status":"posted"}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
fn latest(rows: &[Value], pid: i64) -> Option<&Value> {
    rows.iter().rfind(|r| r["patient_id"] == pid)
}
async fn collection(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "last_id",
            "status",
            "note",
            "due_date",
            "promise_cents",
            "assignee_id",
            "request_id",
            "expected_balance_cents",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = previous(&tx, "collection_events", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let pid = integer(&v, "patient_id")?;
    let status = text(&v, "status")?;
    choice(
        &v,
        "status",
        &["contacted", "promised", "hold", "released", "resolved"],
    )?;
    let activity = list(&tx, "collection_events")?;
    let prior = latest(&activity, pid);
    if prior.map(|e| &e["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "Collection history changed. Review this account again.",
        ));
    }
    let held = prior.is_some_and(|e| e["hold"] == true);
    if (status == "released" && !held) || (status == "hold" && held) {
        return Err(conflict("Review the current statement hold"));
    }
    let today = Local::now().date_naive();
    let account = accounts::summary(&tx, pid, today)?;
    let balance = integer(&account, "balance_cents")?;
    if balance != integer(&v, "expected_balance_cents")? {
        return Err(conflict("The balance changed. Review it before saving."));
    }
    if status == "resolved" && balance > 0 {
        return Err(conflict(
            "An open balance remains. Record payment or adjustment before resolving.",
        ));
    }
    if status == "promised" && positive(&v, "promise_cents")? > balance {
        return Err(bad("Promise cannot exceed the current amount due"));
    }
    if status != "promised" && !v["promise_cents"].is_null() {
        return Err(bad("Choose a payment promise to specify its amount"));
    }
    let next = optional(&v, "due_date")?;
    let task_id = if !next.is_empty() {
        if canonical_day(next)? < today || status == "resolved" {
            return Err(bad(
                "Use a current or future follow-up date on an unresolved account",
            ));
        }
        let task = team::create_task(
            &tx,
            json!({"patient_id":pid,"title":"Follow up with the billing team","due_date":next,"assignee_id":v["assignee_id"]}),
        )?;
        task["id"].clone()
    } else {
        if status == "promised" || !v["assignee_id"].is_null() {
            return Err(bad("Choose the date to follow up on this account"));
        }
        Value::Null
    };
    let item = workflow::create(
        &tx,
        "collection_events",
        json!({"request":v,"patient_id":pid,"status":status,"hold":status=="hold"||
        (held&&!matches!(status,"released"|"resolved")),"note":text(&v,"note")?,"balance_cents":balance,"promise_cents":v["promise_cents"],
         "prior_id":v["last_id"],"due_date":next,"task_id":task_id}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

async fn run_statements(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &["request_id", "items", "reference", "as_of", "confirm"],
    )?;
    let day = workflow::past_day(&v, "as_of")?;
    let reference = text(&v, "reference")?;
    if v["confirm"] != true {
        return Err(bad(
            "Review the selected accounts before creating the statements",
        ));
    }
    let items = v["items"]
        .as_array()
        .filter(|a| (1..=200).contains(&a.len()))
        .ok_or_else(|| bad("Select 1–200 accounts per run"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = previous(&tx, "statement_runs", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let runs = list(&tx, "statement_runs")?;
    if runs.iter().any(|r| {
        r["reference"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(reference))
    }) {
        return Err(conflict("Statement run reference already exists"));
    }
    let activity = list(&tx, "collection_events")?;
    let issued = list(&tx, "statements")?;
    let mut seen = BTreeSet::new();
    let mut total_i64 = 0_i64;
    let mut saved = vec![];
    for input in items {
        object(
            input,
            &[
                "patient_id",
                "balance_cents",
                "last_statement_id",
                "last_entry_id",
                "last_event_id",
            ],
        )?;
        let pid = integer(input, "patient_id")?;
        if !seen.insert(pid) {
            return Err(bad("Select each patient once"));
        }
        let latest_event = latest(&activity, pid);
        if latest_event.is_some_and(|e| e["hold"] == true) {
            return Err(conflict("A selected account is on statement hold"));
        }
        let prev = latest(&issued, pid);
        if prev.map(|s| &s["id"]).unwrap_or(&Value::Null) != &input["last_statement_id"]
            || latest_event.map(|s| &s["id"]).unwrap_or(&Value::Null) != &input["last_event_id"]
        {
            return Err(conflict(
                "A statement or collection entry changed. Review the batch again.",
            ));
        }
        let statement = statements::capture(&tx, pid, day)?;
        let account = &statement["account"];
        let balance = integer(account, "balance_cents")?;
        if balance <= 0
            || input["balance_cents"] != balance
            || account["ledger"]
                .as_array()
                .and_then(|l| l.last())
                .map(|l| &l["id"])
                != Some(&input["last_entry_id"])
        {
            return Err(conflict(
                "A selected balance or ledger changed. Check the statements before continuing.",
            ));
        }
        if prev.is_some_and(|prior| {
            prior["as_of"] == v["as_of"]
                && prior["account"] == statement["account"]
                && prior["recipient"] == statement["recipient"]
        }) {
            return Err(conflict(
                "An identical statement is already on file for that date. Reprint the saved copy.",
            ));
        }
        total_i64 = total_i64
            .checked_add(balance)
            .ok_or_else(|| bad("Statement total is too large"))?;
        saved.push(json!({"patient_id":pid,"name":statement["recipient"]["name"],"balance_cents":balance,"statement_id":statement["id"]}));
    }
    let run = workflow::create(
        &tx,
        "statement_runs",
        json!({"request":v,"reference":reference,"as_of":day,"items":saved,"total_cents":total_i64,
        "status":"prepared","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(run)))
}

async fn run_status(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "status", "note"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut run = record(&tx, "statement_runs", id)?;
    workflow::check_revision(&run, &v)?;
    let target = text(&v, "status")?;
    if !matches!(
        (run["status"].as_str(), target),
        (Some("prepared"), "printed" | "delivered" | "retired")
            | (Some("printed"), "delivered" | "retired")
    ) {
        return Err(conflict(
            "This statement run cannot make the selected change",
        ));
    }
    let note = text(&v, "note")?;
    workflow::transition(
        &tx,
        "statement_runs",
        &mut run,
        json!({"status":target,"note":note}),
    )?;
    tx.commit()?;
    Ok(Json(run))
}
