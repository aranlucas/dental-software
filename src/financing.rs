//! Patient-facing comparisons over existing charges. Proposals record no
//! payment or new debt. Rebuild the selected principal on every release.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, on_patient, signed_attempt, transition};
mod activation;
pub(super) mod agreements;
mod amortize;
pub(super) mod interest;
mod manager;
pub(super) mod statement;
pub(super) const OFFER: &str = "financing_offers";
pub(super) const RECORDS: &[&str] = &[
    OFFER,
    agreements::DECISION,
    interest::EVENT,
    manager::FOLLOW,
    "plan_task_runs",
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(agreements::routes())
        .merge(activation::routes())
        .merge(interest::routes())
        .merge(manager::routes())
        .route("/api/financing/statement/{id}", get(statement::print))
        .route(
            "/financing.js",
            asset("text/javascript", include_str!("../static/financing.js")),
        )
        .route(
            "/financing.css",
            asset("text/css", include_str!("../static/financing.css")),
        )
        .route("/api/financing/available/{id}", get(available))
        .route("/api/financing/preview", post(preview))
        .route("/api/financing/offer", post(publish))
        .route("/api/financing/copy/{id}", post(copy))
        .route("/api/financing/withdraw/{id}", post(withdraw))
}

pub(super) fn balances(c: &Connection, pid: i64) -> ApiResult<Value> {
    let today = Local::now().date_naive();
    let s = accounts::summary(c, pid, today)?;
    let reserved = list(c, "payment_plans")?
        .into_iter()
        .filter(|p| p["patient_id"] == pid && p["status"] == "active")
        .flat_map(|p| {
            p["charge_snapshots"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["id"].as_i64())
                .collect::<Vec<_>>()
        })
        .collect::<BTreeSet<_>>();
    let mut choices = vec![];
    let mut committed = 0_i64;
    for l in s["outstanding_charges"]
        .as_array()
        .ok_or_else(|| bad("Review the current account."))?
    {
        let id = integer(l, "id")?;
        let n = integer(l, "outstanding_cents")?;
        if reserved.contains(&id) {
            committed = committed
                .checked_add(n)
                .ok_or_else(|| bad("Plan balance exceeds range."))?;
            continue;
        }
        if l["kind"] == "refund" || !l["finance_plan_id"].is_null() {
            continue;
        }
        choices.push(json!({"id":id,"service_date":accounts::ledger_day(l)?,"description":l["description"],"outstanding_cents":n,"kind":l["kind"]}));
    }
    let net = integer(&s, "net_due_cents")?;
    let credits = s["unallocated_credits"]
        .as_array()
        .is_some_and(|a| !a.is_empty());
    Ok(
        json!({"patient_id":pid,"balance_cents":s["balance_cents"],"has_credit":credits,"committed_cents":committed,"available_cents":(net-committed).max(0),"charges":choices,"today":today}),
    )
}
async fn available(State(db): State<Db>, Path(pid): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let result = balances(&c, pid)?;
    audit(&c, "read_financing", "patients", pid)?;
    Ok(Json(result))
}
fn source(c: &Connection, v: &Value) -> ApiResult<Value> {
    let title = text(v, "title")?;
    if title.chars().count() > 110 || title.chars().any(char::is_control) {
        return Err(bad("Enter a short title for the patient copy."));
    }
    let pid = integer(v, "patient_id")?;
    let p = record(c, "patients", pid)?;
    if matches!(
        p["status"].as_str(),
        Some("inactive" | "deceased" | "archived")
    ) {
        return Err(conflict("Choose an active patient."));
    }
    let valid = canonical_day(text(v, "valid_through")?)?;
    let today = Local::now().date_naive();
    if !(0..=90).contains(&(valid - today).num_days()) {
        return Err(bad(
            "Use an offer date from today through the next 90 days.",
        ));
    }
    // The ordinary reservation rules validate positive, same-patient charges
    // and preexisting allocations. This pending comparison reserves nothing.
    let base = payment_plans::prepare(
        c,
        json!({"patient_id":pid,"title":title,"first_due_date":valid,"frequency":"monthly","installment_count":1,"charge_ids":v["charge_ids"]}),
    )?;
    let open = balances(c, pid)?;
    if integer(&base, "principal_cents")? > integer(&open, "available_cents")? {
        return Err(conflict(
            "Selected principal exceeds the net balance available after current plans. Review credits and allocations.",
        ));
    }
    let mut charges = vec![];
    for line in base["charge_snapshots"]
        .as_array()
        .ok_or_else(|| bad("Missing charges."))?
    {
        let eligible = open["charges"].as_array().and_then(|a| {
            a.iter()
                .find(|q| q["id"] == line["id"] && q["outstanding_cents"] == line["planned_cents"])
        });
        if eligible.is_none() {
            return Err(conflict(
                "Review dated charges and allocations before including these items.",
            ));
        }
        charges.push(json!({"id":line["id"],"date":accounts::ledger_day(line)?,"kind":line["kind"],"principal_cents":line["planned_cents"],"baseline_cents":line["baseline_allocated_cents"]}));
    }
    Ok(
        json!({"title":title,"patient_id":pid,"patient_name":p["name"],"guarantor_id":p["guarantor_id"],"valid_through":valid,"principal_cents":base["principal_cents"],"charges":charges}),
    )
}
fn comparison(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "title",
            "patient_id",
            "valid_through",
            "charge_ids",
            "options",
        ],
    )?;
    let mut snapshot = source(c, v)?;
    let principal = integer(&snapshot, "principal_cents")?;
    let through = date(&snapshot, "valid_through")?;
    let mut options = vec![];
    let mut labels = BTreeSet::new();
    for x in v["options"]
        .as_array()
        .filter(|a| (1..=3).contains(&a.len()))
        .ok_or_else(|| bad("Compare one to three installment options."))?
    {
        let result = amortize::calculate(x, principal, through)?;
        if !labels.insert(text(&result, "label")?.to_lowercase()) {
            return Err(bad("Give each option a distinct name."));
        }
        options.push(result);
    }
    snapshot["options"] = json!(options);
    Ok(snapshot)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let s = comparison(&c, &v)?;
    audit(
        &c,
        "preview_financing",
        "patients",
        integer(&s, "patient_id")?,
    )?;
    Ok(Json(
        json!({"snapshot":s,"digest":sha256_hex(&s.to_string())}),
    ))
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["selection", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, OFFER, &v)?;
    if let Some(item) = replay {
        return Ok(Json(item));
    }
    let snapshot = comparison(&tx, &v["selection"])?;
    if sha256_hex(&snapshot.to_string()) != text(&v, "digest")? {
        return Err(conflict(
            "The terms or underlying charges changed. Refresh the preview.",
        ));
    }
    let saved = create(
        &tx,
        OFFER,
        json!({"patient_id":snapshot["patient_id"],"status":"offered","events":[],"snapshot":snapshot,"selection":v["selection"],"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
fn ensure_current(c: &Connection, item: &Value) -> ApiResult<()> {
    if item["status"] != "offered"
        || date(&item["snapshot"], "valid_through")? < Local::now().date_naive()
    {
        return Err(conflict(
            "This offer is no longer open. Prepare a current comparison.",
        ));
    }
    check_release(c, item)?;
    if !comparison(c, &item["selection"]).is_ok_and(|s| s == item["snapshot"]) {
        return Err(conflict(
            "The patient, balance or terms changed. Prepare a fresh offer.",
        ));
    }
    Ok(())
}
fn check_release(c: &Connection, item: &Value) -> ApiResult<()> {
    let p = record(c, "patients", integer(item, "patient_id")?)?;
    if p["name"] != item["snapshot"]["patient_name"]
        || p["guarantor_id"] != item["snapshot"]["guarantor_id"]
        || matches!(
            p["status"].as_str(),
            Some("deceased" | "inactive" | "archived")
        )
    {
        return Err(conflict(
            "The patient or guarantor changed. Prepare a fresh offer.",
        ));
    }
    if list(c, "collection_events")?
        .iter()
        .rev()
        .find(|e| e["patient_id"] == item["patient_id"])
        .is_some_and(|e| e["hold"] == true)
    {
        return Err(conflict(
            "A statement hold blocks release. Review Collections.",
        ));
    }
    Ok(())
}
async fn copy(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision"])?;
    let c = lock(&db)?;
    let item = on_patient(&c, integer(&v, "patient_id")?, OFFER, id)?;
    check_revision(&item, &v)?;
    ensure_current(&c, &item)?;
    auth::permissions::guard(&c, OFFER, Some(id), &item)?;
    audit(&c, "financing_copy", OFFER, id)?;
    Ok(Json(item["snapshot"].clone()))
}
async fn withdraw(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision", "note", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut x = on_patient(&tx, integer(&v, "patient_id")?, OFFER, id)?;
    check_revision(&x, &v)?;
    if !matches!(x["status"].as_str(), Some("signed" | "offered")) {
        return Err(conflict(
            "Withdraw only an open offer or a signed choice awaiting activation.",
        ));
    }
    let note = text(&v, "note")?;
    if v["confirm"] != true || note.chars().count() > 600 {
        return Err(bad(
            "Confirm the reason for withdrawal in up to 600 characters.",
        ));
    }
    transition(
        &tx,
        OFFER,
        &mut x,
        json!({"status":"withdrawn","note":note}),
    )?;
    tx.commit()?;
    Ok(Json(x))
}
