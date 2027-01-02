//! Explicit ledger allocations and historical account summaries.
use super::*;
use axum::extract::Query;
use serde::Deserialize;
use std::collections::HashMap;

pub(super) fn opening(line: &Value) -> bool {
    line["kind"] == "opening"
        || line["kind"] == "adjustment" && line["opening_adjustment_id"].is_i64()
}
pub(super) fn aging_key(line: &Value) -> Option<&str> {
    if opening(line) {
        line["aging_date"].as_str()
    } else {
        line["service_date"].as_str()
    }
}
pub(super) fn ledger_day(v: &Value) -> ApiResult<NaiveDate> {
    if v.get("service_date").is_some() {
        return date(v, "service_date");
    }
    let raw = text(v, "created_at")?;
    let prefix = raw.get(..10).ok_or_else(|| bad("Ledger date is invalid"))?;
    NaiveDate::parse_from_str(prefix, "%Y-%m-%d").map_err(|_| bad("Ledger date is invalid"))
}
pub(super) fn allocation_active(v: &Value, as_of: NaiveDate) -> ApiResult<bool> {
    Ok(date(v, "effective_date")? <= as_of
        && (v["status"] != "reversed" || date(v, "reversed_date")? > as_of))
}
pub(super) fn validate(c: &Connection, v: &Value) -> ApiResult<()> {
    reference(c, v, "patient_id", "patients")?;
    let amount = integer(v, "amount_cents")?;
    if !(1..=100_000_000).contains(&amount) {
        return Err(bad("Allocation amount must be 1–100,000,000 cents"));
    }
    let credit = record(c, "ledger", integer(v, "credit_id")?)?;
    let charge = record(c, "ledger", integer(v, "charge_id")?)?;
    if credit["patient_id"] != v["patient_id"] || charge["patient_id"] != v["patient_id"] {
        return Err(bad("Allocation entries must belong to the same patient"));
    }
    if charge["kind"] == "refund"
        && (v["system_kind"] != "refund" || charge["refund_payment_id"] != credit["id"])
    {
        return Err(bad(
            "Refund allocations are controlled by the refund workflow",
        ));
    }
    let credit_amount = integer(&credit, "amount_cents")?;
    let charge_amount = integer(&charge, "amount_cents")?;
    if credit_amount >= 0 || charge_amount <= 0 {
        return Err(bad("Allocate a negative credit to a positive charge"));
    }
    let today = Local::now().date_naive();
    if ledger_day(&credit)? > today || ledger_day(&charge)? > today {
        return Err(bad("Future ledger entries cannot be allocated"));
    }
    let mut credit_used = 0i64;
    let mut charge_used = 0i64;
    let payer = if credit["kind"] == "payment" && charge["kind"] != "refund" {
        credit["claim_id"].as_i64()
    } else {
        None
    };
    let mut applied = std::collections::BTreeMap::new();
    for allocation in list(c, "allocations")? {
        if allocation["status"] == "reversed" {
            continue;
        }
        if allocation["credit_id"] == v["credit_id"] {
            credit_used += integer(&allocation, "amount_cents")?;
        }
        if allocation["charge_id"] == v["charge_id"] {
            let n = integer(&allocation, "amount_cents")?;
            charge_used += n;
            if payer.is_some() {
                *applied
                    .entry(integer(&allocation, "credit_id")?)
                    .or_default() += n;
            }
        }
    }
    if credit_used + amount > -credit_amount || charge_used + amount > charge_amount {
        return Err(conflict(
            "Allocation exceeds available credit or outstanding charge",
        ));
    }
    if let Some(id) = payer {
        income::credits::guard_payer(c, id, &charge, amount, &applied)?;
    }
    if v["status"] != "active" || date(v, "effective_date")? != today {
        return Err(bad("New allocations must be active and effective today"));
    }
    Ok(())
}
pub(super) async fn allocate(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let item = insert(
        &tx,
        "allocations",
        json!({"patient_id":integer(&v,"patient_id")?,"credit_id":integer(&v,"credit_id")?,"charge_id":integer(&v,"charge_id")?,"amount_cents":integer(&v,"amount_cents")?,"status":"active","effective_date":Local::now().date_naive().to_string()}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
pub(super) async fn reverse(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let reason = text(&v, "reason")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut allocation = record(&tx, "allocations", id)?;
    let target = record(&tx, "ledger", integer(&allocation, "charge_id")?)?;
    if allocation["system_kind"] == "case_discount" {
        return Err(conflict(
            "Use Account → Case discounts to reverse the discount and offset the adjustment.",
        ));
    }
    if allocation["system_kind"] == "membership" {
        return Err(conflict(
            "A membership discount stays allocated. Review the discount in Account → Membership benefits.",
        ));
    }
    if allocation["system_kind"] == "overdue" {
        return Err(conflict(
            "An overdue charge correction must stay applied to its original entry.",
        ));
    }
    if allocation["system_kind"] == "plan_interest" {
        return Err(conflict(
            "The interest credit stays applied to the original adjustment.",
        ));
    }
    if allocation["system_kind"] == "opening" {
        return Err(conflict(
            "Corrections remain allocated to the original opening. Post another adjustment to correct the total.",
        ));
    }
    if allocation["system_kind"] == "transfer" || !target["transfer_id"].is_null() {
        return Err(conflict(
            "Family transfer allocations cannot be reversed. Use a new transfer to move unapplied credit back.",
        ));
    }
    if allocation["system_kind"] == "refund" || target["kind"] == "refund" {
        return Err(conflict(
            "Refund allocations cannot be reversed; refunded credit is no longer available",
        ));
    }
    if allocation["status"] == "reversed" {
        return Err(conflict("Allocation has already been reversed"));
    }
    allocation["status"] = json!("reversed");
    allocation["reversed_date"] = json!(Local::now().date_naive().to_string());
    allocation["reversed_at"] = json!(Utc::now().to_rfc3339());
    allocation["reversal_reason"] = json!(reason);
    save(&tx, "allocations", id, &allocation)?;
    audit(&tx, "reverse", "allocations", id)?;
    tx.commit()?;
    Ok(Json(allocation))
}
#[derive(Deserialize)]
pub(super) struct AccountQuery {
    pub as_of: Option<String>,
}
pub(super) async fn account(
    State(db): State<Db>,
    Path(id): Path<i64>,
    Query(q): Query<AccountQuery>,
) -> ApiResult<Json<Value>> {
    let today = Local::now().date_naive();
    let as_of = match q.as_of {
        Some(s) => {
            NaiveDate::parse_from_str(&s, "%Y-%m-%d").map_err(|_| bad("Invalid as_of date"))?
        }
        None => today,
    };
    if as_of > today {
        return Err(bad("Account as_of cannot be in the future"));
    }
    let c = lock(&db)?;
    let result = summary(&c, id, as_of)?;
    audit(&c, "read_account", "patients", id)?;
    Ok(Json(result))
}
pub(super) fn summary(c: &Connection, patient_id: i64, as_of: NaiveDate) -> ApiResult<Value> {
    record(c, "patients", patient_id)?;
    from_history(
        patient_id,
        as_of,
        patient_records(c, "ledger", patient_id)?,
        patient_records(c, "allocations", patient_id)?,
    )
}

/// Read the ledger and allocation history once when aging a whole practice.
/// Callers supply distinct chart IDs from the patient roster.
pub(super) fn grouped(
    c: &Connection,
    patients: impl IntoIterator<Item = i64>,
    as_of: NaiveDate,
) -> ApiResult<std::collections::BTreeMap<i64, Value>> {
    let mut result = std::collections::BTreeMap::new();
    let group = |kind: &str| -> ApiResult<HashMap<i64, Vec<Value>>> {
        let mut rows = HashMap::new();
        for row in list(c, kind)? {
            let pid = integer(&row, "patient_id")?;
            rows.entry(pid).or_insert_with(Vec::new).push(row);
        }
        Ok(rows)
    };
    let mut ledger = group("ledger")?;
    let mut applied = group("allocations")?;
    for pid in patients {
        if result.contains_key(&pid) {
            continue;
        }
        result.insert(
            pid,
            from_history(
                pid,
                as_of,
                ledger.remove(&pid).unwrap_or_default(),
                applied.remove(&pid).unwrap_or_default(),
            )?,
        );
    }
    Ok(result)
}

fn from_history(
    patient_id: i64,
    as_of: NaiveDate,
    lines: Vec<Value>,
    applied: Vec<Value>,
) -> ApiResult<Value> {
    if as_of > Local::now().date_naive() {
        return Err(bad("Account as_of cannot be in the future"));
    }
    let mut ledger = Vec::new();
    let mut balance = 0i64;
    for line in lines {
        if line["patient_id"] == patient_id && ledger_day(&line)? <= as_of {
            balance = balance
                .checked_add(integer(&line, "amount_cents")?)
                .ok_or_else(|| bad("Balance overflow"))?;
            ledger.push(line);
        }
    }
    let ids: std::collections::HashSet<i64> =
        ledger.iter().filter_map(|v| v["id"].as_i64()).collect();
    let mut allocations = Vec::new();
    let mut history = Vec::new();
    let mut used: HashMap<i64, i64> = HashMap::new();
    for allocation in applied {
        if allocation["patient_id"] == patient_id && date(&allocation, "effective_date")? <= as_of {
            history.push(allocation.clone());
        }
        if allocation["patient_id"] == patient_id && allocation_active(&allocation, as_of)? {
            let credit = integer(&allocation, "credit_id")?;
            let charge = integer(&allocation, "charge_id")?;
            if !ids.contains(&credit) || !ids.contains(&charge) {
                continue;
            }
            let amount = integer(&allocation, "amount_cents")?;
            *used.entry(credit).or_default() += amount;
            *used.entry(charge).or_default() += amount;
            allocations.push(allocation);
        }
    }
    let mut charges = Vec::new();
    let mut credits = Vec::new();
    let mut aging = [0i64; 4];
    for line in &ledger {
        let amount = integer(line, "amount_cents")?;
        let allocated = used.get(&integer(line, "id")?).copied().unwrap_or(0);
        let remaining = amount.abs() - allocated;
        if remaining <= 0 {
            continue;
        }
        let mut item = line.clone();
        item["allocated_cents"] = json!(allocated);
        if amount > 0 {
            item["outstanding_cents"] = json!(remaining);
            let age = (as_of
                - if opening(line) {
                    date(line, "aging_date")?
                } else {
                    ledger_day(line)?
                })
            .num_days();
            let bucket = match age {
                0..=30 => 0,
                31..=60 => 1,
                61..=90 => 2,
                _ => 3,
            };
            aging[bucket] += remaining;
            charges.push(item);
        } else {
            item["unallocated_cents"] = json!(remaining);
            credits.push(item);
        }
    }
    let mut net_aging = aging;
    let mut remaining_credit: i64 = credits
        .iter()
        .filter_map(|credit| credit["unallocated_cents"].as_i64())
        .sum();
    for bucket in net_aging.iter_mut().rev() {
        let offset = remaining_credit.min(*bucket);
        *bucket -= offset;
        remaining_credit -= offset;
    }
    Ok(
        json!({"patient_id":patient_id,"as_of":as_of.to_string(),"ledger":ledger,"allocations":allocations,"allocation_history":history,"outstanding_charges":charges,"unallocated_credits":credits,"balance_cents":balance,"net_due_cents":balance.max(0),"excess_credit_cents":(-balance).max(0),"net_aging":{"current_cents":net_aging[0],"days_31_60_cents":net_aging[1],"days_61_90_cents":net_aging[2],"days_91_plus_cents":net_aging[3]},"aging":{"current_cents":aging[0],"days_31_60_cents":aging[1],"days_61_90_cents":aging[2],"days_91_plus_cents":aging[3]}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn setup() -> (Db, i64, Value, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Test"})));
        let id = p["id"].as_i64().unwrap();
        let charge = ok(insert(
            &c,
            "ledger",
            json!({"patient_id":id,"kind":"charge","amount_cents":10000,"description":"Example","service_date":(Local::now().date_naive()-Duration::days(45)).to_string()}),
        ));
        let credit = ok(insert(
            &c,
            "ledger",
            json!({"patient_id":id,"kind":"payment","amount_cents":6000,"description":"Cash"}),
        ));
        (Arc::new(Mutex::new(c)), id, charge, credit)
    }
    #[tokio::test]
    async fn allocations_enforce_caps_and_reversal_restores_available_amounts() {
        let (db, id, charge, credit) = setup();
        let payload = json!({"patient_id":id,"credit_id":credit["id"],"charge_id":charge["id"],"amount_cents":5000,"effective_date":"2000-01-01"});
        let (_, Json(a)) =
            ok(allocate(State(db.clone()), HeaderMap::new(), Json(payload.clone())).await);
        assert_eq!(a["effective_date"], Local::now().date_naive().to_string());
        assert!(
            allocate(State(db.clone()), HeaderMap::new(), Json(payload.clone()))
                .await
                .is_err()
        );
        let result = {
            let c = ok(lock(&db));
            ok(summary(&c, id, Local::now().date_naive()))
        };
        assert_eq!(result["outstanding_charges"][0]["outstanding_cents"], 5000);
        assert_eq!(result["unallocated_credits"][0]["unallocated_cents"], 1000);
        assert_eq!(result["balance_cents"], 4000);
        assert_eq!(result["aging"]["days_31_60_cents"], 5000);
        let aid = a["id"].as_i64().unwrap();
        let _ = ok(reverse(
            State(db.clone()),
            Path(aid),
            HeaderMap::new(),
            Json(json!({"reason":"Correction"})),
        )
        .await);
        assert!(
            reverse(
                State(db.clone()),
                Path(aid),
                HeaderMap::new(),
                Json(json!({"reason":"Again"}))
            )
            .await
            .is_err()
        );
        let result = {
            let c = ok(lock(&db));
            ok(summary(&c, id, Local::now().date_naive()))
        };
        assert_eq!(result["outstanding_charges"][0]["outstanding_cents"], 10000);
        assert_eq!(result["unallocated_credits"][0]["unallocated_cents"], 6000);
        assert_eq!(result["allocations"].as_array().unwrap().len(), 0);
        assert_eq!(result["allocation_history"].as_array().unwrap().len(), 1);
    }
    #[tokio::test]
    async fn allocations_reject_cross_patient_and_wrong_signed_sources() {
        let (db, id, charge, credit) = setup();
        let other = {
            let c = ok(lock(&db));
            ok(insert(&c, "patients", json!({"name":"Other"})))
        };
        for payload in [
            json!({"patient_id":other["id"],"credit_id":credit["id"],"charge_id":charge["id"],"amount_cents":100}),
            json!({"patient_id":id,"credit_id":charge["id"],"charge_id":credit["id"],"amount_cents":100}),
            json!({"patient_id":id,"credit_id":credit["id"],"charge_id":charge["id"],"amount_cents":0}),
        ] {
            assert!(
                allocate(State(db.clone()), HeaderMap::new(), Json(payload))
                    .await
                    .is_err()
            );
        }
        {
            let c = ok(lock(&db));
            assert!(ok(list(&c, "allocations")).is_empty());
        }
    }
    #[test]
    fn historical_aging_has_no_implicit_credit_allocation() {
        let (db, id, _, _) = setup();
        let c = ok(lock(&db));
        let today = Local::now().date_naive();
        let past = ok(summary(&c, id, today - Duration::days(1)));
        assert_eq!(past["balance_cents"], 10000);
        assert!(past["unallocated_credits"].as_array().unwrap().is_empty());
        let now = ok(summary(&c, id, today));
        assert_eq!(now["aging"]["days_31_60_cents"], 10000);
        assert_eq!(now["net_due_cents"], 4000);
        assert_eq!(now["net_aging"]["days_31_60_cents"], 4000);
        assert_eq!(now["excess_credit_cents"], 0);
        assert_eq!(now["unallocated_credits"][0]["unallocated_cents"], 6000);
        assert!(summary(&c, id, today + Duration::days(1)).is_err());
    }
    #[test]
    fn net_aging_offsets_oldest_balances_without_creating_allocations() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Aging"})));
        let id = p["id"].as_i64().unwrap();
        let today = Local::now().date_naive();
        for age in [10, 45, 75, 100] {
            ok(insert(
                &c,
                "ledger",
                json!({"patient_id":id,"kind":"charge","description":"Example","amount_cents":1000,"service_date":(today-Duration::days(age)).to_string()}),
            ));
        }
        ok(insert(
            &c,
            "ledger",
            json!({"patient_id":id,"kind":"payment","description":"Cash","amount_cents":2500}),
        ));
        let result = ok(summary(&c, id, today));
        assert_eq!(
            result["net_aging"],
            json!({"current_cents":1000,"days_31_60_cents":500,"days_61_90_cents":0,"days_91_plus_cents":0})
        );
        assert_eq!(result["net_due_cents"], 1500);
        assert!(ok(list(&c, "allocations")).is_empty());
        ok(insert(
            &c,
            "ledger",
            json!({"patient_id":id,"kind":"payment","description":"Cash","amount_cents":2000}),
        ));
        let result = ok(summary(&c, id, today));
        assert_eq!(result["excess_credit_cents"], 500);
        assert_eq!(result["net_due_cents"], 0);
    }
}
