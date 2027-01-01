//! Schedules over existing ledger debt. Only the reviewed financing workflow can add interest.
use super::*;
use chrono::{Duration, Months};
use std::collections::{HashMap, HashSet};
fn ok_amount(v: &Value, key: &str) -> ApiResult<i64> {
    let n = integer(v, key)?;
    if !(0..=100_000_000).contains(&n) {
        return Err(bad("Amount must be 0–100,000,000 cents"));
    }
    Ok(n)
}
pub(super) fn used(c: &Connection, charge: i64) -> ApiResult<i64> {
    let mut n = 0i64;
    for a in list(c, "allocations")? {
        if a["charge_id"] == charge && a["status"] != "reversed" {
            n = n
                .checked_add(integer(&a, "amount_cents")?)
                .ok_or_else(|| bad("Allocation total overflow"))?;
        }
    }
    Ok(n)
}
pub(super) fn actor_fields(v: &mut Value) {
    let actor = auth::current_actor();
    v["actor_id"] = json!(actor.as_ref().map(|a| a.id));
    v["actor_name"] = json!(actor.as_ref().map(|a| a.name.clone()));
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value) -> ApiResult<()> {
    reference(c, v, "patient_id", "patients")?;
    match k {
        "payment_plans" => {
            text(v, "title")?;
            choice(v, "status", &["active", "closed"])?;
            ok_amount(v, "principal_cents")?;
            if !v["schedule"].as_array().is_some_and(|a| !a.is_empty()) {
                return Err(bad("Installment schedule required"));
            }
        }
        "payment_plan_payments" => {
            reference(c, v, "plan_id", "payment_plans")?;
            reference(c, v, "payment_id", "ledger")?;
            ok_amount(v, "amount_cents")?;
        }
        _ => return Err(bad("Unknown payment plan collection")),
    }
    Ok(())
}
pub(super) fn build_schedule(
    first: NaiveDate,
    frequency: &str,
    count: i64,
    principal: i64,
    down: i64,
) -> ApiResult<Vec<Value>> {
    let remaining = principal - down;
    if !(1..=120).contains(&count) || down < 0 || down >= principal || remaining < count {
        return Err(bad(
            "Installments must each be at least one cent; down payment must be below principal",
        ));
    }
    let mut schedule = Vec::new();
    if down > 0 {
        schedule.push(json!({"number":0,"due_date":Local::now().date_naive().to_string(),"amount_cents":down,"kind":"down_payment"}));
    }
    for n in 0..count {
        let date = match frequency {
            "weekly" => first.checked_add_signed(Duration::days(n * 7)),
            "biweekly" => first.checked_add_signed(Duration::days(n * 14)),
            "monthly" => first.checked_add_months(Months::new(n as u32)),
            _ => return Err(bad("Invalid installment frequency")),
        }
        .ok_or_else(|| bad("Installment date outside supported range"))?;
        schedule.push(json!({"number":n+1,"due_date":date.to_string(),"amount_cents":remaining/count+if n<remaining%count{1}else{0},"kind":"installment"}));
    }
    Ok(schedule)
}
pub(super) async fn create(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let plan = prepare(&tx, v)?;
    let result = insert(&tx, "payment_plans", plan)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
/// Validate existing unpaid principal and compute a fixed schedule without posting it.
pub(super) fn prepare(tx: &Connection, mut v: Value) -> ApiResult<Value> {
    normalize(&mut v);
    text(&v, "title")?;
    let first = date(&v, "first_due_date")?;
    if first < Local::now().date_naive() {
        return Err(bad("First due date must be today or later"));
    }
    if v.get("down_payment_cents").is_none() {
        v["down_payment_cents"] = json!(0);
    }
    if v.get("interest_rate_bps").is_none() {
        v["interest_rate_bps"] = json!(0);
    }
    if integer(&v, "interest_rate_bps")? != 0 {
        return Err(bad(
            "Use a reviewed and signed financing offer to include interest",
        ));
    }
    let down = ok_amount(&v, "down_payment_cents")?;
    let count = integer(&v, "installment_count")?;
    let frequency = text(&v, "frequency")?;
    let ids = v["charge_ids"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 100)
        .ok_or_else(|| bad("Select 1–100 charges"))?;
    let patient = record(tx, "patients", integer(&v, "patient_id")?)?;
    let plans = list(tx, "payment_plans")?;
    let mut seen = HashSet::new();
    let mut snapshots = Vec::new();
    let mut total = 0i64;
    for id in ids {
        let id = id
            .as_i64()
            .ok_or_else(|| bad("Charge IDs must be integers"))?;
        if !seen.insert(id) {
            return Err(bad("Duplicate charge"));
        }
        if plans.iter().any(|p| {
            p["status"] == "active"
                && p["charge_snapshots"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|s| s["id"] == id))
        }) {
            return Err(conflict(
                "Charge is already reserved by an active payment plan",
            ));
        }
        let mut charge = record(tx, "ledger", id)?;
        let amount = integer(&charge, "amount_cents")?;
        if charge["patient_id"] != v["patient_id"]
            || amount <= 0
            || charge["kind"] == "refund"
            || !charge["finance_plan_id"].is_null()
        {
            return Err(bad(
                "Select positive non-refund ledger entries for this patient",
            ));
        }
        let baseline = used(tx, id)?;
        let outstanding = amount - baseline;
        if outstanding <= 0 {
            return Err(bad("Charge has no outstanding balance"));
        }
        total = total
            .checked_add(outstanding)
            .filter(|n| *n <= 100_000_000)
            .ok_or_else(|| bad("Plan exceeds 100,000,000 cents"))?;
        charge["baseline_allocated_cents"] = json!(baseline);
        charge["planned_cents"] = json!(outstanding);
        snapshots.push(charge);
    }
    snapshots.sort_by_key(|charge| {
        (
            accounts::aging_key(charge)
                .unwrap_or(charge["created_at"].as_str().unwrap_or(""))
                .to_string(),
            charge["id"].as_i64().unwrap_or(0),
        )
    });
    let schedule = build_schedule(first, frequency, count, total, down)?;
    let mut patient_snapshot = json!({});
    for key in [
        "id",
        "name",
        "address",
        "address2",
        "city",
        "region",
        "postal_code",
        "phone",
        "email",
    ] {
        patient_snapshot[key] = patient[key].clone();
    }
    let mut plan = json!({"patient_id":v["patient_id"],"title":v["title"],"first_due_date":first.to_string(),"frequency":frequency,"installment_count":count,"down_payment_cents":down,"interest_rate_bps":0,"status":"active","revision":1,"principal_cents":total,"charge_snapshots":snapshots,"patient_snapshot":patient_snapshot,"schedule":schedule});
    plan["guarantor_at_start"] = json!(
        patient["guarantor_id"]
            .as_i64()
            .unwrap_or(integer(&patient, "id")?)
    );
    actor_fields(&mut plan);
    Ok(plan)
}

/// Reuse one current read of allocation, receipt and interest history for
/// all plans in a worklist or report. Never cache these across transactions.
#[derive(Default)]
pub(super) struct History {
    allocated: HashMap<i64, i64>,
    active: HashMap<i64, i64>,
    payments: HashMap<i64, Vec<Value>>,
    events: HashMap<i64, Vec<Value>>,
}
impl History {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let mut s = Self::default();
        for row in list(c, "allocations")? {
            if row["status"] == "reversed" {
                continue;
            }
            let n = integer(&row, "amount_cents")?;
            s.active.insert(integer(&row, "id")?, n);
            let total = s.allocated.entry(integer(&row, "charge_id")?).or_default();
            *total = total
                .checked_add(n)
                .ok_or_else(|| bad("Allocation total overflow"))?;
        }
        for (kind, index) in [
            ("payment_plan_payments", &mut s.payments),
            (financing::interest::EVENT, &mut s.events),
        ] {
            for row in list(c, kind)? {
                index
                    .entry(integer(&row, "plan_id")?)
                    .or_default()
                    .push(row);
            }
        }
        Ok(s)
    }
    pub(super) fn used(&self, id: i64) -> i64 {
        self.allocated.get(&id).copied().unwrap_or(0)
    }
    pub(super) fn interest(&self, id: i64) -> &[Value] {
        self.events.get(&id).map(Vec::as_slice).unwrap_or_default()
    }
    pub(super) fn details(&self, c: &Connection, plan: &Value) -> ApiResult<Value> {
        let id = integer(plan, "id")?;
        if plan["status"] == "closed" && plan["settlement_snapshot"].is_object() {
            let mut snapshot = plan["settlement_snapshot"].clone();
            snapshot["balances_frozen"] = json!(true);
            snapshot["detail_as_of"] = snapshot["as_of"].clone();
            snapshot["plan"] = plan.clone();
            return Ok(snapshot);
        }

        let mut charges = Vec::new();
        let mut paid = 0i64;
        let mut outside = 0i64;
        let mut source = 0i64;
        for snapshot in plan["charge_snapshots"]
            .as_array()
            .ok_or_else(|| bad("Missing charge snapshots"))?
        {
            let mut charge = snapshot.clone();
            let current = self.used(integer(snapshot, "id")?);
            let baseline = integer(snapshot, "baseline_allocated_cents")?;
            let planned = integer(snapshot, "planned_cents")?;
            let since = (current - baseline).max(0).min(planned);
            let extra = (baseline - current).max(0);
            charge["current_allocated_cents"] = json!(current);
            charge["paid_since_create_cents"] = json!(since);
            charge["remaining_cents"] = json!(planned - since);
            charge["outside_plan_cents"] = json!(extra);
            paid += since;
            outside += extra;
            source += (integer(snapshot, "amount_cents")? - current).max(0);
            charges.push(charge);
        }
        let mut distribute = paid;
        let mut overdue = 0i64;
        let mut due = 0i64;
        let mut schedule = Vec::new();
        for original in plan["schedule"]
            .as_array()
            .ok_or_else(|| bad("Missing schedule"))?
        {
            let mut row = original.clone();
            let amount = integer(original, "amount_cents")?;
            let row_paid = amount.min(distribute);
            distribute -= row_paid;
            let remaining = amount - row_paid;
            let late = date(original, "due_date")? < Local::now().date_naive() && remaining > 0;
            if date(original, "due_date")? <= Local::now().date_naive() {
                due += remaining;
            }
            row["paid_cents"] = json!(row_paid);
            row["remaining_cents"] = json!(remaining);
            row["overdue"] = json!(late);
            if late {
                overdue += remaining;
            }
            schedule.push(row);
        }
        let mut payments = Vec::new();
        for mut receipt in self.payments.get(&id).into_iter().flatten().cloned() {
            let ids = receipt["allocation_ids"]
                .as_array()
                .ok_or_else(|| bad("Missing payment allocation history"))?;
            let mut active = 0i64;
            for key in ids {
                if let Some(n) = key.as_i64().and_then(|id| self.active.get(&id)) {
                    active = active
                        .checked_add(*n)
                        .ok_or_else(|| bad("Allocation total overflow"))?;
                }
            }
            receipt["active_allocated_cents"] = json!(active);
            receipt["reversed_cents"] = json!(integer(&receipt, "amount_cents")? - active);
            payments.push(receipt);
        }
        financing::interest::project(
            c,
            self,
            json!({"as_of":Local::now().date_naive().to_string(),"detail_as_of":Local::now().date_naive().to_string(),"balances_frozen":false,"principal_cents":plan["principal_cents"],"paid_cents":paid,"remaining_cents":integer(plan,"principal_cents")?-paid,"overdue_cents":overdue,"due_cents":due,"future_cents":integer(plan,"principal_cents")?-paid-due,"outside_plan_cents":outside,"source_outstanding_cents":source,"schedule":schedule,"charges":charges,"payments":payments,"plan":plan}),
        )
    }
}
pub(super) fn details(c: &Connection, id: i64) -> ApiResult<Value> {
    let plan = record(c, "payment_plans", id)?;
    History::load(c)?.details(c, &plan)
}
pub(super) async fn detail(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    Ok(Json(details(&c, id)?))
}
pub(super) async fn apply_payment(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    let key = text(&v, "request_id")?;
    if !(16..=128).contains(&key.len())
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(bad("Invalid request ID"));
    }
    let amount = ok_amount(&v, "amount_cents")?;
    if amount == 0 {
        return Err(bad("Payment allocation must be positive"));
    }
    let payment_id = integer(&v, "payment_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    for prior in list(&tx, "payment_plan_payments")? {
        if prior["request_id"] == key {
            if prior["plan_id"] == id
                && prior["payment_id"] == payment_id
                && prior["amount_cents"] == amount
            {
                return Ok((StatusCode::OK, Json(prior)));
            }
            return Err(conflict("Request ID already used with a different payload"));
        }
    }
    let current = details(&tx, id)?;
    if integer(&current, "outside_plan_cents")? > 0 {
        return Err(conflict(
            "Resolve outside-plan balance with ordinary allocations before applying a plan payment",
        ));
    }
    let plan = &current["plan"];
    if plan["status"] != "active" {
        return Err(conflict("Plan is closed"));
    }
    if amount > integer(&current, "remaining_cents")? {
        return Err(conflict("Payment exceeds remaining plan balance"));
    }
    let payment = record(&tx, "ledger", payment_id)?;
    if payment["patient_id"] != plan["patient_id"]
        || payment["kind"] != "payment"
        || integer(&payment, "amount_cents")? >= 0
    {
        return Err(bad("Select this patient's original negative payment"));
    }
    let mut remaining = amount;
    let mut allocation_ids = Vec::new();
    for charge in current["charges"].as_array().unwrap() {
        let part = remaining.min(integer(charge, "remaining_cents")?);
        if part == 0 {
            continue;
        }
        let allocation = insert(
            &tx,
            "allocations",
            json!({"patient_id":plan["patient_id"],"credit_id":payment_id,"charge_id":charge["id"],"amount_cents":part,"status":"active","effective_date":Local::now().date_naive().to_string()}),
        )?;
        allocation_ids.push(allocation["id"].clone());
        remaining -= part;
        if remaining == 0 {
            break;
        }
    }
    if remaining != 0 {
        return Err(conflict("Unable to allocate entire payment"));
    }
    let mut receipt = json!({"patient_id":plan["patient_id"],"plan_id":id,"payment_id":payment_id,"amount_cents":amount,"request_id":key,"allocation_ids":allocation_ids});
    actor_fields(&mut receipt);
    let result = insert(&tx, "payment_plan_payments", receipt)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
pub(super) async fn close(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let reason = text(&v, "reason")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let plan = close_record(&tx, id, integer(&v, "revision")?, reason)?;
    tx.commit()?;
    Ok(Json(plan))
}

/// Freeze the last allocation snapshot within the caller's transaction.
pub(super) fn close_record(
    tx: &Connection,
    id: i64,
    revision: i64,
    reason: &str,
) -> ApiResult<Value> {
    let mut plan = record(tx, "payment_plans", id)?;
    if plan["status"] != "active" || integer(&plan, "revision")? != revision {
        return Err(conflict("Plan is closed or revision is stale"));
    }
    let mut settlement = details(tx, id)?;
    settlement
        .as_object_mut()
        .ok_or_else(|| bad("Invalid settlement snapshot"))?
        .remove("plan");
    plan["settlement_snapshot"] = settlement;
    plan["status"] = json!("closed");
    plan["revision"] = json!(
        integer(&plan, "revision")?
            .checked_add(1)
            .ok_or_else(|| bad("Revision limit reached"))?
    );
    plan["closed_at"] = json!(Utc::now().to_rfc3339());
    plan["close_reason"] = json!(reason);
    if let Some(offer_id) = plan["financing"]["offer_id"].as_i64() {
        let mut offer = workflow::on_patient(
            tx,
            integer(&plan, "patient_id")?,
            financing::OFFER,
            offer_id,
        )?;
        if offer["status"] != "active" || offer["plan_id"] != id {
            return Err(conflict("Review the link to the signed financing record."));
        }
        workflow::transition(
            tx,
            financing::OFFER,
            &mut offer,
            json!({"status":"closed","plan_id":id,"note":reason}),
        )?;
    }
    save(tx, "payment_plans", id, &plan)?;
    audit(tx, "close", "payment_plans", id)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn setup() -> (Db, Value, Value) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Plan patient"})));
        let charge = ok(insert(
            &c,
            "ledger",
            json!({"patient_id":p["id"],"kind":"charge","amount_cents":10001,"description":"Care"}),
        ));
        let payment = ok(insert(
            &c,
            "ledger",
            json!({"patient_id":p["id"],"kind":"payment","amount_cents":10001,"description":"Cash"}),
        ));
        (
            Arc::new(Mutex::new(c)),
            json!({"patient_id":p["id"],"charge_ids":[charge["id"]],"title":"Installments","first_due_date":Local::now().date_naive().to_string(),"frequency":"monthly","installment_count":3}),
            payment,
        )
    }
    #[test]
    fn pennies_and_month_end_are_anchored() {
        let schedule = ok(build_schedule(
            NaiveDate::from_ymd_opt(2028, 1, 31).unwrap(),
            "monthly",
            3,
            10001,
            0,
        ));
        assert_eq!(schedule[0]["amount_cents"], 3334);
        assert_eq!(schedule[1]["amount_cents"], 3334);
        assert_eq!(schedule[2]["amount_cents"], 3333);
        assert_eq!(schedule[1]["due_date"], "2028-02-29");
        assert_eq!(schedule[2]["due_date"], "2028-03-31");
        assert!(
            build_schedule(
                NaiveDate::from_ymd_opt(2028, 1, 31).unwrap(),
                "monthly",
                3,
                2,
                0
            )
            .is_err()
        );
    }
    #[tokio::test]
    async fn apply_replay_reverse_close_and_replan_without_ledger_posts() {
        let (db, v, payment) = setup();
        let (_, Json(plan)) =
            ok(create(State(db.clone()), HeaderMap::new(), Json(v.clone())).await);
        let id = plan["id"].as_i64().unwrap();
        assert!(
            create(State(db.clone()), HeaderMap::new(), Json(v.clone()))
                .await
                .is_err()
        );
        let request = json!({"payment_id":payment["id"],"amount_cents":5000,"request_id":"plan-payment-0001"});
        let (status, Json(receipt)) = ok(apply_payment(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(request.clone()),
        )
        .await);
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            ok(apply_payment(State(db.clone()), Path(id), HeaderMap::new(), Json(request)).await).0,
            StatusCode::OK
        );
        let Json(d) = ok(detail(State(db.clone()), Path(id)).await);
        assert_eq!(d["paid_cents"], 5000);
        assert_eq!(d["remaining_cents"], 5001);
        assert_eq!(d["due_cents"], 0);
        assert_eq!(d["future_cents"], 5001);
        assert_eq!(d["overdue_cents"], 0);
        assert!(apply_payment(State(db.clone()),Path(id),HeaderMap::new(),Json(json!({"payment_id":payment["id"],"amount_cents":6000,"request_id":"plan-payment-0002"}))).await.is_err());
        let _ = ok(accounts::reverse(
            State(db.clone()),
            Path(receipt["allocation_ids"][0].as_i64().unwrap()),
            HeaderMap::new(),
            Json(json!({"reason":"Correction"})),
        )
        .await);
        let Json(reversed) = ok(detail(State(db.clone()), Path(id)).await);
        assert_eq!(reversed["paid_cents"], 0);
        assert_eq!(reversed["payments"][0]["amount_cents"], 5000);
        assert_eq!(reversed["payments"][0]["active_allocated_cents"], 0);
        assert_eq!(reversed["payments"][0]["reversed_cents"], 5000);
        let _ = ok(close(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"reason":"New arrangement"})),
        )
        .await);
        assert!(
            close(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"reason":"Again"}))
            )
            .await
            .is_err()
        );
        assert!(
            create(State(db.clone()), HeaderMap::new(), Json(v))
                .await
                .is_ok()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "ledger")).len(), 2);
        assert_eq!(ok(list(&c, "payment_plan_payments")).len(), 1);
    }
    #[tokio::test]
    async fn baseline_reversal_reported_outside_plan_and_payment_blocked() {
        let (db, v, payment) = setup();
        let(_,Json(allocation))=ok(accounts::allocate(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":v["patient_id"],"credit_id":payment["id"],"charge_id":v["charge_ids"][0],"amount_cents":1000}))).await);
        let (_, Json(plan)) = ok(create(State(db.clone()), HeaderMap::new(), Json(v)).await);
        let id = plan["id"].as_i64().unwrap();
        assert_eq!(plan["principal_cents"], 9001);
        let _ = ok(accounts::reverse(
            State(db.clone()),
            Path(allocation["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(json!({"reason":"Reverse baseline"})),
        )
        .await);
        let Json(result) = ok(detail(State(db.clone()), Path(id)).await);
        assert_eq!(result["outside_plan_cents"], 1000);
        assert_eq!(result["remaining_cents"], 9001);
        assert_eq!(result["source_outstanding_cents"], 10001);
        assert!(apply_payment(State(db),Path(id),HeaderMap::new(),Json(json!({"payment_id":payment["id"],"amount_cents":1000,"request_id":"baseline-payment-001"}))).await.is_err());
    }
    #[tokio::test]
    async fn cross_patient_and_nonzero_interest_rejected() {
        let (db, v, _) = setup();
        let other = {
            let c = ok(lock(&db));
            ok(insert(&c, "patients", json!({"name":"Other"})))
        };
        let mut bad = v.clone();
        bad["patient_id"] = other["id"].clone();
        assert!(
            create(State(db.clone()), HeaderMap::new(), Json(bad))
                .await
                .is_err()
        );
        let mut bad = v;
        bad["interest_rate_bps"] = json!(100);
        assert!(
            create(State(db), HeaderMap::new(), Json(bad))
                .await
                .is_err()
        );
    }
    #[tokio::test]
    async fn failed_receipt_rolls_back_every_allocation_then_competing_payments_respect_cap() {
        let (db, mut v, payment) = setup();
        let second = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "ledger",
                json!({"patient_id":v["patient_id"],"kind":"charge","amount_cents":9999,"description":"Second care"}),
            ))
        };
        v["charge_ids"]
            .as_array_mut()
            .unwrap()
            .push(second["id"].clone());
        let (_, Json(plan)) = ok(create(State(db.clone()), HeaderMap::new(), Json(v)).await);
        let id = plan["id"].as_i64().unwrap();
        let before = {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER reject_plan_receipt BEFORE INSERT ON records WHEN NEW.kind='payment_plan_payments' BEGIN SELECT RAISE(ABORT,'injected receipt failure'); END;").unwrap();
            c.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        // Lower the first charge's remaining balance so this request spans two allocations.
        let another = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "ledger",
                json!({"patient_id":plan["patient_id"],"kind":"payment","amount_cents":8000,"description":"Earlier credit"}),
            ))
        };
        let _=ok(accounts::allocate(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":plan["patient_id"],"credit_id":another["id"],"charge_id":plan["charge_snapshots"][0]["id"],"amount_cents":8000}))).await);
        let before = {
            let c = ok(lock(&db));
            let count = c
                .query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
                .unwrap();
            assert!(count > before);
            count
        };
        let request = json!({"payment_id":payment["id"],"amount_cents":8000,"request_id":"rollback-request-001"});
        assert!(
            apply_payment(State(db.clone()), Path(id), HeaderMap::new(), Json(request))
                .await
                .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(list(&c, "allocations")).len(), 1);
            assert_eq!(
                c.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                before
            );
            assert!(ok(list(&c, "payment_plan_payments")).is_empty());
            c.execute_batch("DROP TRIGGER reject_plan_receipt").unwrap();
        }
        let a = json!({"payment_id":payment["id"],"amount_cents":7000,"request_id":"competing-plan-001"});
        let b = json!({"payment_id":payment["id"],"amount_cents":7000,"request_id":"competing-plan-002"});
        let (a, b) = tokio::join!(
            apply_payment(State(db.clone()), Path(id), HeaderMap::new(), Json(a)),
            apply_payment(State(db.clone()), Path(id), HeaderMap::new(), Json(b))
        );
        assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
        let Json(detail) = ok(detail(State(db), Path(id)).await);
        assert_eq!(detail["paid_cents"], 15000);
        assert_eq!(detail["remaining_cents"], 5000);
    }
    #[tokio::test]
    async fn closed_detail_freezes_before_later_allocations() {
        let (db, v, payment) = setup();
        let (_, Json(plan)) = ok(create(State(db.clone()), HeaderMap::new(), Json(v)).await);
        let id = plan["id"].as_i64().unwrap();
        let _ = ok(close(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"reason":"End schedule"})),
        )
        .await);
        let _=ok(accounts::allocate(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":plan["patient_id"],"credit_id":payment["id"],"charge_id":plan["charge_snapshots"][0]["id"],"amount_cents":1000}))).await);
        let Json(result) = ok(detail(State(db), Path(id)).await);
        assert_eq!(result["paid_cents"], 0);
        assert_eq!(result["remaining_cents"], 10001);
        assert_eq!(result["plan"]["status"], "closed");
        assert!(result["as_of"].is_string());
    }
    #[tokio::test]
    async fn today_down_payment_is_due_not_overdue() {
        let (db, mut v, _) = setup();
        v["down_payment_cents"] = json!(1000);
        v["first_due_date"] = json!((Local::now().date_naive() + Duration::days(1)).to_string());
        let (_, Json(plan)) = ok(create(State(db.clone()), HeaderMap::new(), Json(v)).await);
        let Json(result) = ok(detail(State(db), Path(plan["id"].as_i64().unwrap())).await);
        assert_eq!(result["due_cents"], 1000);
        assert_eq!(result["future_cents"], 9001);
        assert_eq!(result["overdue_cents"], 0);
        assert_eq!(result["balances_frozen"], false);
    }
}
