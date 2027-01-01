//! Only an explicitly accepted and revalidated choice can activate terms.
//! Principal remains on the original ledger entries. Each interest entry
//! requires separate billing review when the period is due.
use super::*;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/financing/activation", post(review))
        .route("/api/financing/activate", post(activate))
}
struct Activation {
    offer: Value,
    plan: Value,
    digest: String,
}
fn prepare(c: &Connection, v: &Value) -> ApiResult<Activation> {
    let pid = integer(v, "patient_id")?;
    let offer = on_patient(c, pid, OFFER, integer(v, "offer_id")?)?;
    check_revision(&offer, v)?;
    if offer["status"] != "signed" || offer["decision_id"] != integer(v, "decision_id")? {
        return Err(conflict("Only a signed, unused choice may be activated."));
    }
    check_release(c, &offer)?;
    if !comparison(c, &offer["selection"]).is_ok_and(|s| s == offer["snapshot"]) {
        return Err(conflict(
            "Terms have lapsed or the account has changed. Review a fresh offer.",
        ));
    }
    let d = agreements::linked(c, &offer)?;
    agreements::require_signer(c, &offer, &d)?;
    let selected = agreements::selected(&offer, &d)?;
    let s = &offer["snapshot"];
    let mut plan = payment_plans::prepare(
        c,
        json!({
            "patient_id":pid,"title":s["title"],"charge_ids":offer["selection"]["charge_ids"],
            "first_due_date":selected["first"],"frequency":"monthly","installment_count":1
        }),
    )?;
    let mut schedule = vec![];
    let down = integer(&selected, "down_cents")?;
    let today = Local::now().date_naive();
    if down > 0 {
        schedule.push(json!({"number":0,"kind":"down_payment","due_date":today,"amount_cents":down,"scheduled_interest_cents":0,"opening_cents":s["principal_cents"]}));
    }
    let mut total = down;
    for line in selected["rows"]
        .as_array()
        .ok_or_else(|| bad("Review the selected schedule."))?
    {
        let amount = integer(line, "principal_cents")?;
        total += amount;
        schedule.push(json!({"number":line["number"],"kind":"installment","due_date":line["due_date"],"amount_cents":amount,
            "scheduled_interest_cents":line["interest_cents"],"opening_cents":line["opening_cents"]}));
    }
    if total != integer(&plan, "principal_cents")? {
        return Err(conflict("The principal changed."));
    }
    plan["schedule"] = json!(schedule);
    plan["frequency"] = selected["frequency"].clone();
    plan["installment_count"] = selected["count"].clone();
    plan["interest_rate_bps"] = selected["rate_bps"].clone();
    plan["down_payment_cents"] = selected["down_cents"].clone();
    plan["financing"] = json!({"offer_id":offer["id"],"decision_id":d["id"],"signer_name":d["signer_name"],"choice":d["choice"],
        "label":selected["label"],"grace":selected["grace"],"periods_per_year":selected["periods_per_year"],
        "interest_cents":selected["interest_cents"],"total_cents":selected["total_cents"],"activated_on":today});
    let digest = sha256_hex(&plan.to_string());
    Ok(Activation {
        offer,
        plan,
        digest,
    })
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "offer_id", "decision_id", "revision"])?;
    let c = lock(&db)?;
    let a = prepare(&c, &v)?;
    auth::permissions::guard(&c, "payment_plans", None, &a.plan)?;
    audit(&c, "review_activation", OFFER, integer(&a.offer, "id")?)?;
    Ok(Json(json!({"plan":a.plan,"digest":a.digest})))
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
            "offer_id",
            "decision_id",
            "revision",
            "confirm",
            "request_id",
            "digest",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, "payment_plans", &v)?;
    if let Some(result) = replay {
        return Ok(Json(result));
    }
    let Activation {
        mut offer,
        mut plan,
        digest,
    } = prepare(&tx, &v)?;
    if digest != text(&v, "digest")? {
        return Err(conflict("Account or review changed. Review terms again."));
    }
    plan["request_id"] = v["request_id"].clone();
    plan["fingerprint"] = json!(fp);
    let contract = insert(&tx, "payment_plans", plan)?;
    offer["plan_id"] = contract["id"].clone();
    transition(
        &tx,
        OFFER,
        &mut offer,
        json!({"status":"active","plan_id":contract["id"],"note":"Applied the signed terms to existing charges."}),
    )?;
    tx.commit()?;
    Ok(Json(contract))
}
