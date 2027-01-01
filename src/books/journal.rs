use super::*;

pub(super) type Chart = BTreeMap<String, Value>;

/// System accounts for the receivables and collections subledgers cannot be
/// changed with a manual entry. Other accounts may be added without renumbering.
pub(super) fn chart(c: &Connection) -> ApiResult<Chart> {
    let mut accounts = Chart::new();
    for (code, name, category, controlled) in [
        ("1000", "Operating bank", "bank", false),
        ("1100", "Undeposited funds", "asset", true),
        ("1200", "Patient receivables", "asset", true),
        ("1500", "Equipment", "asset", false),
        ("2000", "Accounts payable", "liability", false),
        ("3000", "Opening equity", "equity", false),
        ("4000", "Patient services", "income", true),
        ("4090", "Patient adjustments", "income", true),
        ("4900", "Other income", "income", false),
        ("5000", "Clinical supplies", "expense", false),
        ("5100", "Bank fees", "expense", false),
        ("5200", "Payroll", "expense", false),
        ("5300", "Rent", "expense", false),
        ("5400", "Laboratory fees", "expense", false),
    ] {
        accounts.insert(
            code.into(),
            json!({"code":code,"name":name,"category":category,"controlled":controlled}),
        );
    }
    for item in list(c, "journal_accounts")? {
        accounts.insert(text(&item, "code")?.to_owned(), item);
    }
    Ok(accounts)
}

pub(super) async fn create_account(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["code", "name", "category"])?;
    let code = text(&v, "code")?;
    let name = text(&v, "name")?;
    if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_digit()) || name.len() > 120 {
        return Err(bad("Use a four-digit code and short account name"));
    }
    choice(
        &v,
        "category",
        &["asset", "bank", "liability", "equity", "income", "expense"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let accounts = chart(&tx)?;
    if accounts.contains_key(code)
        || accounts.values().any(|a| {
            a["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
    {
        return Err(conflict("Account code or name already in use"));
    }
    let item = workflow::create(
        &tx,
        "journal_accounts",
        json!({"code":code,"name":name,"category":v["category"],"controlled":false}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(super) fn record_entry(
    c: &Connection,
    v: &Value,
    lines: Vec<Value>,
    reversal: Option<i64>,
) -> ApiResult<Value> {
    let day = past_day(v, "day")?;
    let memo = text(v, "memo")?;
    let reference = check_reference(c, "journal_entries", v)?;
    let accounts = chart(c)?;
    if !(2..=30).contains(&lines.len()) || memo.len() > 2000 {
        return Err(bad("Use 2–30 lines with a short reason"));
    }
    let mut codes = BTreeSet::new();
    let mut total = 0;
    let mut debits = 0;
    let mut cleaned = vec![];
    for line in lines {
        object(&line, &["account", "amount_cents"])?;
        let code = text(&line, "account")?.to_owned();
        if !codes.insert(code.clone()) {
            return Err(bad("Use each account once per journal entry"));
        }
        let account = accounts
            .get(&code)
            .ok_or_else(|| bad("Choose an existing account"))?;
        if account["controlled"] == true {
            return Err(bad(
                "Use the patient ledger or deposit slip to post to this account",
            ));
        }
        if account["category"] == "bank" {
            bank_open(c, &code, day)?;
        }
        let n = bounded(&line, "amount_cents")?;
        if n == 0 {
            return Err(bad("Enter a debit or credit on every journal line"));
        }
        total = add(total, n)?;
        debits = add(debits, n.max(0))?;
        cleaned.push(json!({"account":code,"amount_cents":n}));
    }
    if total != 0 {
        return Err(bad("The total debits and credits must be equal"));
    }
    workflow::create(
        c,
        "journal_entries",
        json!({"request":v,"reference":reference,"day":day,"memo":memo,"lines":cleaned,
        "total_cents":debits,"reversal_of":reversal,"status":"posted"}),
    )
}
pub(super) async fn post_entry(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["request_id", "day", "memo", "reference", "lines"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "journal_entries", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let lines = v["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing journal lines"))?;
    let item = record_entry(&tx, &v, lines.clone(), None)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
pub(super) async fn reverse(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(&v, &["request_id", "day", "memo", "reference"])?;
    v["source_id"] = json!(id);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "journal_entries", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let source = record(&tx, "journal_entries", id)?;
    if source["request"]["supply_invoice_id"].is_number() {
        return Err(conflict(
            "Use the linked supplier invoice to reverse this posting",
        ));
    }
    if !source["reversal_of"].is_null()
        || list(&tx, "journal_entries")?
            .iter()
            .any(|j| j["reversal_of"] == id)
    {
        return Err(conflict(
            "A reversal is already on file or the selected entry is itself a reversal",
        ));
    }
    if past_day(&v, "day")? < date(&source, "day")? {
        return Err(bad("Reversal cannot predate the journal entry"));
    }
    let mut lines = source["lines"]
        .as_array()
        .ok_or_else(|| bad("Invalid journal record"))?
        .clone();
    for line in &mut lines {
        line["amount_cents"] = json!(-bounded(line, "amount_cents")?);
    }
    let item = record_entry(&tx, &v, lines, Some(id))?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

#[derive(Clone, serde::Serialize)]
pub(super) struct Posting {
    pub(super) day: NaiveDate,
    pub(super) key: String,
    pub(super) account: String,
    pub(super) reference: String,
    pub(super) memo: String,
    // A positive amount is a debit. A negative amount is a credit.
    pub(super) amount_cents: i64,
}
pub(super) fn entries(c: &Connection) -> ApiResult<Vec<Posting>> {
    let mut entries = Vec::new();
    let mut pair = |day: NaiveDate,
                    key: String,
                    reference: String,
                    memo: String,
                    accounts: (&str, &str),
                    n: i64| {
        for (account, amount) in [(accounts.0, n), (accounts.1, -n)] {
            entries.push(Posting {
                day,
                key: key.clone(),
                reference: reference.clone(),
                memo: memo.clone(),
                account: account.to_owned(),
                amount_cents: amount,
            });
        }
    };
    for line in list(c, "ledger")? {
        let id = integer(&line, "id")?;
        let offset = match text(&line, "kind")? {
            _ if accounts::opening(&line) => "3000",
            "charge" => "4000",
            "adjustment" => "4090",
            "payment" | "refund" => "1100",
            _ => return Err(bad("Unrecognized patient ledger entry")),
        };
        pair(
            business_date(&line)?,
            format!("ledger-{id}"),
            format!("Ledger #{id}"),
            text(&line, "description")?.into(),
            ("1200", offset),
            bounded(&line, "amount_cents")?,
        );
    }
    for d in list(c, "deposits")? {
        let id = integer(&d, "id")?;
        let net = bounded(&d, "net_cents")?;
        let accounts = (text(&d, "bank")?, "1100");
        let reference = text(&d, "reference")?.to_owned();
        pair(
            date(&d, "day")?,
            format!("deposit-{id}"),
            reference.clone(),
            format!("Deposit #{id}"),
            accounts,
            net,
        );
        if d["status"] == "void" {
            pair(
                date(&d, "void_day")?,
                format!("void-{id}"),
                reference,
                format!("Void deposit #{id}"),
                accounts,
                -net,
            );
        }
    }
    for entry in list(c, "journal_entries")? {
        let id = integer(&entry, "id")?;
        for line in entry["lines"]
            .as_array()
            .ok_or_else(|| bad("Invalid journal lines"))?
        {
            entries.push(Posting {
                day: date(&entry, "day")?,
                key: format!("journal-{id}"),
                account: text(line, "account")?.to_owned(),
                reference: text(&entry, "reference")?.to_owned(),
                memo: text(&entry, "memo")?.to_owned(),
                amount_cents: bounded(line, "amount_cents")?,
            });
        }
    }
    entries.sort_by_key(|l| l.day);
    Ok(entries)
}
