use super::*;
use axum::extract::Query;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Period {
    from: String,
    to: String,
}
pub(super) async fn period(
    State(db): State<Db>,
    Query(period): Query<Period>,
) -> ApiResult<Json<Value>> {
    let from = canonical_day(&period.from)?;
    let to = canonical_day(&period.to)?;
    if from > to || to > Local::now().date_naive() {
        return Err(bad("Choose a valid range ending today or earlier"));
    }
    let c = lock(&db)?;
    let mut accounts = journal::chart(&c)?;
    let entries = journal::entries(&c)?;
    let mut pending = BTreeMap::new();
    for (code, a) in accounts.iter_mut() {
        for k in [
            "opening_cents",
            "debit_cents",
            "credit_cents",
            "closing_cents",
        ] {
            a[k] = json!(0);
        }
        if a["category"] == "bank" {
            let (last, lines) = pending_bank(&c, code, to, &entries)?;
            pending.insert(code.clone(), json!({"last":last,"lines":lines}));
        }
    }
    let mut debits = 0;
    let mut credits = 0;
    let mut current = vec![];
    for l in entries.iter().filter(|l| l.day <= to) {
        let a = accounts
            .get_mut(&l.account)
            .ok_or_else(|| bad("Journal account missing"))?;
        let n = l.amount_cents;
        a["closing_cents"] = json!(add(integer(a, "closing_cents")?, n)?);
        if l.day < from {
            a["opening_cents"] = json!(add(integer(a, "opening_cents")?, n)?);
        } else {
            let delta = if n > 0 {
                debits = add(debits, n)?;
                "debit_cents"
            } else {
                credits = add(credits, -n)?;
                "credit_cents"
            };
            a[delta] = json!(add(integer(a, delta)?, n.abs())?);
            current.push(l);
        }
    }
    let mut income = 0;
    let mut expense = 0;
    let mut check = 0;
    let mut assets = 0;
    let mut liabilities = 0;
    let mut equity = 0;
    for a in accounts.values() {
        let close = integer(a, "closing_cents")?;
        let net = integer(a, "debit_cents")? - integer(a, "credit_cents")?;
        check = add(check, close)?;
        match text(a, "category")? {
            "income" => {
                income = add(income, -net)?;
                equity = add(equity, -close)?;
            }
            "expense" => {
                expense = add(expense, net)?;
                equity = add(equity, -close)?;
            }
            "asset" | "bank" => assets = add(assets, close)?,
            "liability" => liabilities = add(liabilities, -close)?,
            "equity" => equity = add(equity, -close)?,
            _ => return Err(bad("Unknown account category")),
        }
    }
    if check != 0 || debits != credits {
        return Err(conflict(
            "Journal is out of balance. Check the stored entries.",
        ));
    }
    Ok(Json(
        json!({"from":from,"to":to,"accounts":accounts.values().collect::<Vec<_>>(),"entries":current,"pending":pending,
        "income_cents":income,"expense_cents":expense,"net_cents":add(income,-expense)?,"total_debits_cents":debits,
        "total_credits_cents":credits,"assets_cents":assets,"liabilities_cents":liabilities,"equity_cents":equity}),
    ))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SelectedDay {
    day: String,
}

fn daily(c: &Connection, day: NaiveDate) -> ApiResult<Value> {
    if day > Local::now().date_naive() {
        return Err(bad("Use today or an earlier day"));
    }
    let deposits = list(c, "deposits")?;
    let deposited = used_ids(&deposits, day)?;
    let mut lines = vec![];
    let mut methods = BTreeMap::new();
    let mut openings = None;
    let mut charges = 0;
    let mut adjustments = 0;
    let mut patient = 0;
    let mut insurance = 0;
    let mut refunds = 0;
    let mut unbanked = 0;
    let mut net = 0;
    let mut statement_balance = 0;
    let mut charged = BTreeSet::new();
    for l in list(c, "ledger")? {
        let date = business_date(&l)?;
        let amount = bounded(&l, "amount_cents")?;
        if date <= day {
            statement_balance = add(statement_balance, amount)?;
        }
        if date != day {
            continue;
        }
        let id = integer(&l, "id")?;
        match text(&l, "kind")? {
            _ if accounts::opening(&l) => openings = Some(add(openings.unwrap_or(0), amount)?),
            "charge" => {
                charges = add(charges, amount)?;
                if let Some(id) = l["procedure_id"].as_i64() {
                    charged.insert(id);
                }
            }
            "adjustment" => adjustments = add(adjustments, amount)?,
            "payment" | "refund" => {
                let n = -amount;
                let m = methods.entry(method(&l).to_owned()).or_insert(0);
                *m = add(*m, n)?;
                if l["kind"] == "refund" {
                    refunds = add(refunds, amount)?;
                } else if l["claim_id"].is_number() {
                    insurance = add(insurance, n)?;
                } else {
                    patient = add(patient, n)?;
                }
                if !deposited.contains(&id) {
                    unbanked = add(unbanked, n)?;
                }
            }
            _ => return Err(bad("Unexpected ledger kind")),
        }
        net = add(net, amount)?;
        lines.push(json!({"ledger_id":id,"patient_id":l["patient_id"],"description":l["description"],"amount_cents":amount,
            "kind":l["kind"],"method":l["payment_method"],"deposited":deposited.contains(&id)}));
    }
    let claims = list(c, "claims")?;
    let enrollments = list(c, "enrollments")?;
    let mut unclaimed = Vec::new();
    let mut unchecked = Vec::new();
    for p in list(c, "procedures")? {
        if p["status"] != "completed" || integer(&p, "fee_cents")? == 0 {
            continue;
        }
        let Some(done) = p["completed_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        else {
            continue;
        };
        if done.with_timezone(&Local).date_naive() != day {
            continue;
        }
        let id = integer(&p, "id")?;
        if !charged.contains(&id) {
            unchecked.push(id);
        }
        if enrollments.iter().any(|e| {
            e["patient_id"] == p["patient_id"]
                && finance::coverage_contains(e, day).unwrap_or(false)
        }) && !claims.iter().any(|cl| {
            cl["status"] != "void"
                && cl["lines"]
                    .as_array()
                    .is_some_and(|lines| lines.iter().any(|l| l["procedure_id"] == id))
        }) {
            unclaimed.push(id);
        }
    }
    let mut visits = 0;
    let mut incomplete = Vec::new();
    for a in list(c, "appointments")? {
        if timestamp(&a, "start")?.date() != day || !active(&a) {
            continue;
        }
        visits += 1;
        if a["status"] != "completed" {
            incomplete.push(a["id"].clone());
        }
    }
    let mut deposit_net = 0;
    let mut deposit_ids = vec![];
    for d in &deposits {
        if date(d, "day")? == day {
            deposit_net = add(deposit_net, bounded(d, "net_cents")?)?;
            deposit_ids.push(d["id"].clone());
        }
        if d["status"] == "void" && date(d, "void_day")? == day {
            deposit_net = add(deposit_net, -bounded(d, "net_cents")?)?;
        }
    }
    let cash = methods.get("cash").copied().unwrap_or(0);
    let mut report = json!({"day":day,"charges_cents":charges,"adjustments_cents":adjustments,"patient_cents":patient,"insurance_cents":insurance,
        "refunds_cents":refunds,"net_collections_cents":patient+insurance-refunds,"change_cents":net,"closing_balance_cents":statement_balance,
        "cash_cents":cash,"unbanked_cents":unbanked,"methods":methods,"visits":visits,"incomplete_visits":incomplete,"unclaimed":unclaimed,
        "missing_charges":unchecked,"deposit_net_cents":deposit_net,"deposit_ids":deposit_ids,"items":lines});
    // Preserve the exact snapshot format of closed days before conversion.
    if let Some(total) = openings {
        report["opening_balance_cents"] = json!(total)
    }
    Ok(report)
}

pub(super) async fn day(
    State(db): State<Db>,
    Query(q): Query<SelectedDay>,
) -> ApiResult<Json<Value>> {
    let day = canonical_day(&q.day)?;
    let c = lock(&db)?;
    Ok(Json(daily(&c, day)?))
}
pub(super) async fn close(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "day",
            "last_id",
            "snapshot",
            "counted_cents",
            "note",
            "confirm",
        ],
    )?;
    let day = past_day(&v, "day")?;
    if v["confirm"] != true {
        return Err(bad("Confirm review of the day sheet"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "day_closeouts", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let records = list(&tx, "day_closeouts")?;
    let prior = records.iter().rfind(|s| s["day"] == v["day"]);
    if prior.map(|p| &p["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "Another closeout was recorded. Review the latest version.",
        ));
    }
    let snapshot = daily(&tx, day)?;
    if snapshot != v["snapshot"] {
        return Err(conflict(
            "Day sheet changed. Refresh and review it before closing.",
        ));
    }
    let counted = bounded(&v, "counted_cents")?;
    let variance = counted - integer(&snapshot, "cash_cents")?;
    let note = optional(&v, "note")?;
    if (variance != 0 || prior.is_some() || snapshot["missing_charges"] != json!([]))
        && note.is_empty()
    {
        return Err(bad(
            "Explain the variance, missing charge or revised closeout",
        ));
    }
    let sequence = prior
        .map(|p| integer(p, "sequence"))
        .transpose()?
        .unwrap_or(0)
        + 1;
    let result = workflow::create(
        &tx,
        "day_closeouts",
        json!({"day":day,"request":v,"status":"reviewed","sequence":sequence,"previous_id":v["last_id"],
        "snapshot":snapshot,"counted_cents":counted,"variance_cents":variance,"note":note}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
