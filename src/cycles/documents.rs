//! Recipient-facing statements contain an allowlist of fields. Do not print
//! clinical descriptions, payment references, internal notes or record IDs.
use super::*;
use register::add;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/family-statements.js",
            asset(
                "text/javascript",
                include_str!("../../static/family-statements.js"),
            ),
        )
        .route(
            "/family-statements.css",
            asset(
                "text/css",
                include_str!("../../static/family-statements.css"),
            ),
        )
        .route("/api/cycles/preview", post(preview))
        .route("/api/cycles/prepare", post(prepare))
}
fn label(l: &Value) -> ApiResult<&'static str> {
    Ok(match text(l, "kind")? {
        "charge" => "Charge",
        "opening" => "Opening balance",
        "payment" if l["claim_id"].is_i64() => "Insurance payment",
        "payment" => "Payment",
        "adjustment" if accounts::opening(l) => "Opening balance adjustment",
        "adjustment" if l["transfer_id"].is_string() => "Credit transfer",
        "adjustment" => "Adjustment",
        "refund" if l["claim_id"].is_i64() => "Insurance return",
        "refund" => "Refund",
        _ => return Err(conflict("Review the account before including this entry.")),
    })
}
fn patient(book: &Book, id: i64, start: Option<NaiveDate>) -> ApiResult<Value> {
    let account = &book.accounts[&id];
    let mut prior = 0;
    let mut total = 0;
    let mut lines = Vec::new();
    let mut entries = account["ledger"]
        .as_array()
        .ok_or_else(|| bad("Missing ledger."))?
        .iter()
        .map(|line| Ok((accounts::ledger_day(line)?, integer(line, "id")?, line)))
        .collect::<ApiResult<Vec<_>>>()?;
    entries.sort_by_key(|(when, id, _)| (*when, *id));
    // The running balance may cross zero several times on the same day.
    // Keep the last nonzero segment, using the immutable entry ID as tiebreaker.
    for (day, _, entry) in entries {
        let amount = integer(entry, "amount_cents")?;
        total = add(total, amount)?;
        if start.is_some_and(|d| day < d) {
            prior = add(prior, amount)?;
            continue;
        }
        lines.push(json!({"day":day,"label":label(entry)?,"amount_cents":amount}));
        if start.is_none() && total == 0 {
            lines.clear();
        }
    }
    if total != integer(account, "balance_cents")? || total <= 0 {
        return Err(conflict("Refresh the open balance."));
    }
    Ok(
        json!({"name":book.patients[&id]["name"],"prior_cents":prior,"lines":lines,"balance_cents":total}),
    )
}
pub(super) fn stationery(c: &Connection) -> ApiResult<Value> {
    let profile = list(c, "office_profiles")?.pop().unwrap_or_default();
    Ok(
        json!({"name":profile["name"].as_str().unwrap_or("Enamel Dental"),"phone":profile["phone"],"address":profile["address"],"footer":profile["footer"]}),
    )
}
fn copy(book: &Book, head: i64, form: &Value, office: &Value) -> ApiResult<Value> {
    let r = book.row(head)?;
    if r["status"] != "ready" {
        return Err(conflict(
            "A selected family is no longer ready. Refresh the cycles and review holds, payments and statements.",
        ));
    }
    let t = &r["settings"];
    let start = match text(form, "period")? {
        "activity" => Some(plus(book.day, 1 - integer(t, "activity_days")?)?),
        "since_zero" => None,
        "custom" => {
            let from = canonical_day(text(form, "from")?)?;
            if from > book.day {
                return Err(bad("Start the statement on or before today."));
            }
            Some(from)
        }
        _ => return Err(bad("Choose a statement period.")),
    };
    let mut people = Vec::new();
    let mut ids = Vec::new();
    let mut total = 0;
    for &id in &book.members[&head] {
        let due = integer(&book.accounts[&id], "net_due_cents")?;
        if due <= 0 {
            continue;
        }
        total = add(total, due)?;
        ids.push(id);
        let mut page = patient(book, id, start)?;
        if let Some(portion) = book.portions.get(&id) {
            for key in [
                "pending_cents",
                "future_cents",
                "installments_due_cents",
                "request_cents",
            ] {
                page[key] = json!(integer(&portion["amounts"], key)?);
            }
        }
        people.push(page);
    }
    if total != integer(&r, "net_due_cents")? || people.is_empty() {
        return Err(conflict("The balance changed."));
    }
    let address = if t["method"] == "mail" {
        r["address"].clone()
    } else {
        Value::Null
    };
    let snapshot = json!({"office":office,"name":r["name"],"address":address,"as_of":book.day,"due_date":r["due_date"],"from":start,"people":people,"aging":r["aging"],"open_balance_cents":total,"net_due_cents":r["request_cents"],"pending_cents":r["pending_cents"],"future_cents":r["future_cents"],"installments_due_cents":r["installments_due_cents"],"message":t["message"],"notice":r["notice"]["body"],"emphasis":r["notice"]["emphasis"]});
    let review = book.evidence(&r)?;
    Ok(
        json!({"patient_id":head,"member_ids":ids,"cycle":r["cycle"],"preference_id":r["preference_id"],"method":t["method"],"evidence":review,"notice_rule_id":r["notice"]["rule_id"],"snapshot":snapshot}),
    )
}

fn review(c: &Connection, form: &Value) -> ApiResult<Value> {
    object(form, &["patient_ids", "period", "from"])?;
    if form["period"] != "custom" && !form["from"].is_null() {
        return Err(bad("Only enter a start date for a custom period."));
    }
    let ids = form["patient_ids"]
        .as_array()
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or_else(|| bad("Select one to fifty guarantors."))?;
    let day = Local::now().date_naive();
    let book = Book::load(c, day)?;
    let office = stationery(c)?;
    let mut seen = BTreeSet::new();
    let mut copies = Vec::new();
    let mut total = 0;
    let mut count = 0;
    for raw in ids {
        let id = raw.as_i64().ok_or_else(|| bad("Choose a guarantor."))?;
        if !seen.insert(id) {
            return Err(bad("Select each guarantor once."));
        }
        let copy = copy(&book, id, form, &office)?;
        total = add(total, integer(&copy["snapshot"], "net_due_cents")?)?;
        for p in copy["snapshot"]["people"].as_array().into_iter().flatten() {
            count += 1 + p["lines"].as_array().map(Vec::len).unwrap_or(0);
        }
        if count > 5000 {
            return Err(bad(
                "Select a shorter activity period or fewer households for this run.",
            ));
        }
        copies.push(copy);
    }
    let digest = sha256_hex(&json!([form, day, copies]).to_string());
    Ok(json!({"as_of":day,"digest":digest,"copies":copies,"total_cents":total}))
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(review(&c, &v)?))
}

async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["form", "digest", "reference", "request_id", "confirm"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, BATCH, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let reference = text(&v, "reference")?;
    if reference.chars().count() > 80 || reference.chars().any(char::is_control) {
        return Err(bad("Use a single reference of up to 80 characters."));
    }
    if list(&tx, BATCH)?.iter().any(|r| {
        r["reference"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(reference))
    }) {
        return Err(conflict("Choose a unique reference for this run."));
    }
    let report = review(&tx, &v["form"])?;
    if report["digest"] != v["digest"] {
        return Err(conflict(
            "The statements changed. Review the families again before preparing this run.",
        ));
    }
    let copies = report["copies"]
        .as_array()
        .ok_or_else(|| bad("No statements."))?;
    let batch = create(
        &tx,
        BATCH,
        json!({"as_of":report["as_of"],"reference":reference,"count":copies.len(),"period":v["form"]["period"],"from":v["form"]["from"],"total_cents":report["total_cents"],"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    for copy in copies {
        let mut item = copy.clone();
        item["as_of"] = report["as_of"].clone();
        item["batch_id"] = batch["id"].clone();
        item["digest"] = json!(sha256_hex(&copy["snapshot"].to_string()));
        create(&tx, COPY, item)?;
    }
    tx.commit()?;
    Ok(Json(batch))
}
