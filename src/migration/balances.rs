//! Carry forward receivables or credits as of the conversion day.
//! The older due date is used only for aging and the order of allocation.
//! An opening entry is never a receipt or current production.
use super::*;
use workflow::past_day;
pub(super) const OPENINGS: &str = "opening_batches";
pub(super) const CHANGES: &str = "opening_corrections";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/balances.js",
            asset("text/javascript", include_str!("../../static/balances.js")),
        )
        .route("/api/migration/balances/preview", post(quote))
        .route("/api/migration/balances/apply", post(apply))
}
fn open_date(c: &Connection, day: NaiveDate) -> ApiResult<()> {
    for entry in list(c, "day_closeouts")? {
        if date(&entry, "day")? >= day {
            return Err(conflict("Choose a date after the last day closeout"));
        }
    }
    Ok(())
}
fn check_amount(n: i64) -> ApiResult<i64> {
    if !(-100_000_000..=100_000_000).contains(&n) {
        return Err(bad("Use a signed amount up to $1,000,000 per line"));
    }
    Ok(n)
}
fn prepare(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "source",
            "cutover",
            "source_total_cents",
            "rows",
            "operation",
        ],
    )?;
    let source = key(text(v, "source")?)?;
    let day = past_day(v, "cutover")?;
    open_date(c, day)?;
    let links = links(c, &source)?;
    let mut items = vec![];
    let mut seen = BTreeSet::new();
    let mut patients = BTreeSet::new();
    let (mut debit, mut credit) = (0, 0);
    let mut prior = BTreeSet::new();
    for l in list(c, "ledger")? {
        prior.insert(integer(&l, "patient_id")?);
    }
    for r in input(v)? {
        object(r, &["external_id", "line_id", "aging_date", "amount_cents"])?;
        let external = key(text(r, "external_id")?)?;
        let line = key(text(r, "line_id")?)?;
        if !seen.insert((external.clone(), line.clone())) {
            return Err(bad(&format!("Duplicate line {line} for {external}")));
        }
        let date = past_day(r, "aging_date")?;
        if date > day {
            return Err(bad(&format!("Line {line} is newer than the opening date")));
        }
        let amount = check_amount(integer(r, "amount_cents")?)?;
        if amount == 0 {
            return Err(bad("Remove zero balances before posting"));
        }
        let link = links.get(&external).ok_or_else(|| {
            bad(&format!(
                "Import or link patient {external} under {source} first"
            ))
        })?;
        let id = integer(link, "patient_id")?;
        let p = record(c, "patients", id)?;
        if prior.contains(&id) {
            return Err(conflict(&format!(
                "{external} already has ledger activity. Review the chart and correct any existing opening instead."
            )));
        }
        if amount > 0 {
            debit += amount
        } else {
            credit -= amount
        }
        patients.insert(id);
        let head = p["guarantor_id"].as_i64().unwrap_or(id);
        let guarantor = record(c, "patients", head)?;
        items.push(json!({"patient_id":id,"name":p["name"],"dob":p["dob"],"external_id":external,"line_id":line,"aging_date":date,
   "amount_cents":amount,"guarantor_id":head,"guarantor":guarantor["name"],"identity":sha256_hex(&json!([p,guarantor]).to_string())}));
    }
    let net = debit - credit;
    if integer(v, "source_total_cents")? != net {
        return Err(conflict(&format!(
            "The signed rows total {net} cents. Check against the previous system before posting."
        )));
    }
    Ok(
        json!({"operation":"opening","source":source,"cutover":day,"patient_count":patients.len(),"debit_cents":debit,"credit_cents":credit,"net_cents":net,"items":items}),
    )
}
fn correction(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["operation", "ledger_id", "corrected_cents", "reason"])?;
    let today = Local::now().date_naive();
    open_date(c, today)?;
    let id = integer(v, "ledger_id")?;
    let original = record(c, "ledger", id)?;
    if original["kind"] != "opening" {
        return Err(bad("Only original balances can be corrected here"));
    }
    let reason = text(v, "reason")?;
    if !(3..=300).contains(&reason.len()) {
        return Err(bad("Describe why the opening balance needs correction"));
    }
    let patient = integer(&original, "patient_id")?;
    let chart = record(c, "patients", patient)?;
    let account = accounts::summary(c, patient, today)?;
    let belongs = |line: &Value| line["id"] == id || line["opening_adjustment_id"] == id;
    let current = account["ledger"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|line| belongs(line))
        .try_fold(0i64, |n, l| {
            Ok::<_, ApiError>(n + integer(l, "amount_cents")?)
        })?;
    let proposed = check_amount(integer(v, "corrected_cents")?)?;
    if proposed != 0 && proposed.signum() != integer(&original, "amount_cents")?.signum() {
        return Err(bad("Keep the original debit or credit sign, or enter zero"));
    }
    let delta = check_amount(proposed - current)?;
    if delta == 0 {
        return Err(bad("Enter a different corrected value"));
    }
    let mut matches = vec![];
    // Only a reduction can consume open amounts. Previously settled amounts
    // cannot be freed or reassigned by an opening adjustment.
    if proposed.abs() < current.abs() {
        let (side, balance) = if current > 0 {
            ("outstanding_charges", "outstanding_cents")
        } else {
            ("unallocated_credits", "unallocated_cents")
        };
        let mut remaining = delta.abs();
        for l in account[side]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| belongs(l))
        {
            let applied = remaining.min(integer(l, balance)?);
            matches.push(json!({"ledger_id":l["id"],"amount_cents":applied}));
            remaining -= applied;
            if remaining == 0 {
                break;
            }
        }
        if remaining != 0 {
            return Err(conflict(
                "This correction would consume amounts already allocated to another entry. Review the account first.",
            ));
        }
    }
    let before = integer(&account, "balance_cents")?;
    Ok(
        json!({"operation":"correction","day":today,"ledger_id":id,"aging_date":original["aging_date"],"patient_id":patient,
 "name":chart["name"],"dob":chart["dob"],"reason":reason,"previous_cents":current,"corrected_cents":proposed,"delta_cents":delta,
 "before_cents":before,"after_cents":before+delta,"allocations":matches,"snapshot":sha256_hex(&json!([account,chart]).to_string())}),
    )
}
fn review(c: &Connection, v: &Value) -> ApiResult<Value> {
    match text(v, "operation")? {
        "opening" => prepare(c, v),
        "correction" => correction(c, v),
        _ => Err(bad("Choose an opening or correction")),
    }
}
async fn quote(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let q = review(&c, &v)?;
    Ok(Json(
        json!({"review":q,"digest":sha256_hex(&q.to_string())}),
    ))
}
fn post_openings(c: &Connection, q: &mut Value) -> ApiResult<()> {
    let day = q["cutover"].clone();
    for r in q["items"].as_array_mut().unwrap() {
        let item = insert(
            c,
            "ledger",
            json!({"patient_id":r["patient_id"],"kind":"opening","service_date":day,"aging_date":r["aging_date"],
   "description":format!("Opening balance · aged from {}",text(r,"aging_date")?),"provider":"","amount_cents":r["amount_cents"]}),
        )?;
        r["ledger_id"] = item["id"].clone();
        r.as_object_mut().unwrap().remove("identity");
    }
    Ok(())
}
fn post_adjustment(c: &Connection, q: &mut Value) -> ApiResult<()> {
    let n = integer(q, "delta_cents")?;
    let item = insert(
        c,
        "ledger",
        json!({"patient_id":q["patient_id"],"kind":"adjustment","service_date":q["day"],"aging_date":q["aging_date"],
   "description":format!("Opening adjustment · ledger #{}",integer(q,"ledger_id")?),"provider":"","amount_cents":n,"opening_adjustment_id":q["ledger_id"]}),
    )?;
    q["adjustment_id"] = item["id"].clone();
    let mut ids = vec![];
    for a in q["allocations"].as_array().unwrap() {
        let (debit, credit) = if n > 0 {
            (&item["id"], &a["ledger_id"])
        } else {
            (&a["ledger_id"], &item["id"])
        };
        let pair = insert(
            c,
            "allocations",
            json!({"patient_id":q["patient_id"],"charge_id":debit,"credit_id":credit,
   "amount_cents":a["amount_cents"],"status":"active","system_kind":"opening","effective_date":q["day"]}),
        )?;
        ids.push(pair["id"].clone());
    }
    q["allocation_ids"] = json!(ids);
    Ok(())
}
async fn apply(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["request_id", "plan", "digest", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the patient identities, dates and amounts"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let request = json!({"request_id":v["request_id"],"digest":sha256_hex(&v.to_string())});
    for k in [OPENINGS, CHANGES] {
        if let Some(saved) = cashier::previous(&tx, k, &request)? {
            return Ok(Json(saved));
        }
    }
    let mut q = review(&tx, &v["plan"])?;
    if v["digest"] != sha256_hex(&q.to_string()) {
        return Err(conflict("The opening review changed. Preview it again."));
    }
    let k = if q["operation"] == "opening" {
        post_openings(&tx, &mut q)?;
        OPENINGS
    } else {
        post_adjustment(&tx, &mut q)?;
        CHANGES
    };
    q["request"] = request;
    let saved = create(&tx, k, q)?;
    tx.commit()?;
    Ok(Json(saved))
}
