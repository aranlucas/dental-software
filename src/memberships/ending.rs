//! End benefits independently from the agreement's accounting. Only a
//! completely unused, unpaid agreement can be offset in the same transaction.
use super::*;
use workflow::{on_patient, transition};
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/member-end.js",
            asset(
                "text/javascript",
                include_str!("../../static/member-end.js"),
            ),
        )
        .route("/api/memberships/end-review", post(review))
        .route("/api/memberships/end", post(end))
}
pub(super) fn holds(c: &Connection, offer: &Value, pid: i64, from: NaiveDate) -> ApiResult<bool> {
    if !matches!(offer["status"].as_str(), Some("active" | "ended")) {
        return Ok(true);
    }
    let t = list(c, TERM)?
        .into_iter()
        .find(|t| t["offer_id"] == offer["id"] && t["patient_id"] == pid)
        .ok_or_else(|| conflict("Check the original enrollment."))?;
    Ok(t["status"] == "enrolled" || t["status"] == "ended" && date(&t, "ended_on")? >= from)
}
struct Review {
    offer: Value,
    signup: Value,
    terms: Vec<Value>,
    plan: Value,
    charge: Value,
    detail: Value,
}
fn active_mandate(c: &Connection, plan: &Value) -> ApiResult<bool> {
    Ok(list(c, installments::ENROLL)?
        .iter()
        .rev()
        .find(|x| x["plan_id"] == plan["id"])
        .is_some_and(|m| {
            m["status"] != "revoked"
                && m["through"]
                    .as_str()
                    .is_none_or(|v| v >= Local::now().date_naive().to_string().as_str())
        }))
}
fn inspect(c: &Connection, q: &Value) -> ApiResult<Review> {
    object(q, &["patient_id", "term_id", "scope"])?;
    choice(q, "scope", &["member", "household", "void"])?;
    let term = on_patient(c, integer(q, "patient_id")?, TERM, integer(q, "term_id")?)?;
    let today = Local::now().date_naive();
    let offer = record(c, OFFER, integer(&term, "offer_id")?)?;
    let signup = record(c, SIGNUP, integer(&term, "signup_id")?)?;
    if term["status"] != "enrolled"
        || date(&term, "through")? < today
        || offer["status"] != "active"
        || offer["signup_id"] != signup["id"]
        || offer["id"] != signup["offer_id"]
    {
        return Err(conflict("Select a current or future membership."));
    }
    let payer = integer(&signup, "patient_id")?;
    let plan = on_patient(
        c,
        payer,
        "payment_plans",
        integer(&signup, "payment_plan_id")?,
    )?;
    let charge = on_patient(c, payer, "ledger", integer(&signup, "charge_id")?)?;
    if plan["membership_offer_id"] != offer["id"]
        || charge["membership_offer_id"] != offer["id"]
        || charge["amount_cents"] != signup["price_cents"]
    {
        return Err(conflict("Review the original agreement account."));
    }
    let grouped = list(c, TERM)?
        .into_iter()
        .filter(|t| t["signup_id"] == signup["id"])
        .collect::<Vec<_>>();
    let total = grouped.len();
    let all = grouped.iter().filter(|t| t["status"] == "enrolled").count();
    let terms = grouped
        .into_iter()
        .filter(|t| t["status"] == "enrolled" && (q["scope"] != "member" || t["id"] == term["id"]))
        .collect::<Vec<_>>();
    let uses = list(c, USE)?;
    let corrections = list(c, RETURN)?;
    let mut people = vec![];
    let mut count = 0;
    for t in &terms {
        let p = record(c, "patients", integer(t, "patient_id")?)?;
        let rows = uses
            .iter()
            .filter(|u| u["term_id"] == t["id"])
            .collect::<Vec<_>>();
        let undo = corrections
            .iter()
            .filter(|u| u["term_id"] == t["id"])
            .collect::<Vec<_>>();
        let value = rows
            .iter()
            .filter(|u| !undo.iter().any(|x| x["use_id"] == u["id"]))
            .map(|u| integer(u, "discount_cents"))
            .sum::<ApiResult<i64>>()?;
        count += rows.len();
        people.push(json!({"id":p["id"],"name":p["name"],"term_id":t["id"],"revision":t["revision"],"services":rows.len(),"saved_cents":value,"corrections":undo.len()}));
    }
    let affected = terms.len();
    let charge_id = integer(&charge, "id")?;
    let applications = list(c, "allocations")?
        .into_iter()
        .filter(|a| a["charge_id"] == charge_id)
        .collect::<Vec<_>>();
    let allocated = payment_plans::used(c, charge_id)?;
    let mandate = active_mandate(c, &plan)?;
    let price = integer(&signup, "price_cents")?;
    let office_balance = price - allocated;
    let void_block = if all != total || count > 0 {
        Some("An end event or a service is already on file. Review the account separately.")
    } else if plan["status"] != "active" || !applications.is_empty() {
        Some(
            "The fee has an allocation history or the schedule is closed. Review the account separately.",
        )
    } else if mandate {
        Some("Revoke the outside payment authorization first.")
    } else {
        None
    };
    if q["scope"] == "void"
        && let Some(reason) = void_block
    {
        return Err(conflict(reason));
    }
    let head = record(c, "patients", payer)?;
    let mut detail = json!({"offer_id":offer["id"],"offer_revision":offer["revision"],"scope":q["scope"],"signup_id":signup["id"],"plan_id":plan["id"],"plan_revision":plan["revision"],"plan_status":plan["status"],
  "charge_id":charge_id,"guarantor_id":payer,"signer":head["name"],"price_cents":price,"outstanding_cents":office_balance,"allocated_cents":allocated,
  "end_on":today,"start":term["start"],"through":term["through"],"name":offer["snapshot"]["name"],"applications":applications.len(),
  "members":people,"enrolled":all,"remaining":all-affected,"mandate":mandate,"offset_cents":if q["scope"]=="void"{price}else{0}});
    detail["digest"] = json!(sha256_hex(&json!([q, detail]).to_string()));
    Ok(Review {
        offer,
        signup,
        terms,
        plan,
        charge,
        detail,
    })
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(q): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let x = inspect(&c, &q)?;
    auth::permissions::guard(&c, ENDING, None, &x.detail)?;
    audit(&c, "review_membership_end", OFFER, integer(&x.offer, "id")?)?;
    Ok(Json(x.detail))
}
async fn end(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["selection", "digest", "reason", "confirm", "request_id"],
    )?;
    let reason = text(&v, "reason")?;
    if reason.len() > 1000 {
        return Err(bad("Use a short reason."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, ENDING, &v)?;
    if let Some(x) = prior {
        return Ok(Json(x));
    }
    let Review {
        mut offer,
        signup,
        mut terms,
        plan,
        charge,
        detail,
    } = inspect(&tx, &v["selection"])?;
    if text(&v, "digest")? != detail["digest"] {
        return Err(conflict(
            "Membership activity or billing changed. Review these terms again.",
        ));
    }
    let void = detail["scope"] == "void";
    let mut data = json!({"patient_id":v["selection"]["patient_id"],"offer_id":offer["id"],"signup_id":signup["id"],"review":detail,"reason":reason,
   "fingerprint":fp,"request_id":v["request_id"]});
    if void {
        let n = integer(&signup, "price_cents")?;
        let mut credit = json!({"kind":"adjustment","patient_id":signup["patient_id"],"description":format!("Unused membership · reversal of charge #{}",charge["id"]),
     "membership_offer_id":offer["id"],"membership_reversal_id":charge["id"],"amount_cents":-n});
        if let Some(site) = charge.get("service_location") {
            credit["service_location"] = site.clone();
        }
        let offset = insert(&tx, "ledger", credit)?;
        let allocation =
            benefits::apply(&tx, integer(&signup, "patient_id")?, &offset, &charge, n)?;
        payment_plans::close_record(
            &tx,
            integer(&plan, "id")?,
            integer(&plan, "revision")?,
            "Unused membership offset in full",
        )?;
        data["adjustment_id"] = offset["id"].clone();
        data["allocation_id"] = allocation["id"].clone();
    }
    let result = create(&tx, ENDING, data)?;
    let event = json!({"status":if void{"void"}else{"ended"},"ending_id":result["id"]});
    for t in &mut terms {
        t["ended_on"] = detail["end_on"].clone();
        t["ending_id"] = result["id"].clone();
        transition(&tx, TERM, t, event.clone())?;
    }
    let mut change = event;
    if detail["remaining"] != 0 {
        change["status"] = json!("active")
    }
    change["scope"] = detail["scope"].clone();
    transition(&tx, OFFER, &mut offer, change)?;
    tx.commit()?;
    Ok(Json(result))
}
