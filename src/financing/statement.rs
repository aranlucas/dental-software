//! Only patient-facing amounts reach the print template. Always recheck
//! the household and statement holds, even for a closed plan.
use super::*;

pub(super) async fn print(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let p = record(&c, "payment_plans", id)?;
    auth::permissions::guard(&c, "payment_plans", Some(id), &p)?;
    let statement = personal(&c, id)?;
    audit(&c, "print_plan", "payment_plans", id)?;
    Ok(Json(statement))
}

/// Minimal copy used by both the staff printout and a separately scoped pass.
pub(crate) fn personal(c: &Connection, id: i64) -> ApiResult<Value> {
    let d = payment_plans::details(c, id)?;
    let p = &d["plan"];
    let pid = integer(p, "patient_id")?;
    let patient = record(c, "patients", pid)?;
    if p["patient_snapshot"]["name"] != patient["name"]
        || matches!(
            patient["status"].as_str(),
            Some("inactive" | "archived" | "deceased")
        )
    {
        return Err(conflict(
            "Check the patient's current name and chart before printing.",
        ));
    }
    if let Some(offer) = p["financing"]["offer_id"].as_i64() {
        let x = on_patient(c, pid, OFFER, offer)?;
        if x["plan_id"] != p["id"] || x["decision_id"] != p["financing"]["decision_id"] {
            return Err(conflict("Review the signed payment agreement."));
        }
        check_release(c, &x)?;
        agreements::require_signer(c, &x, &agreements::linked(c, &x)?)?;
    }
    let guarantor = patient["guarantor_id"].as_i64().unwrap_or(pid);
    if p["guarantor_at_start"]
        .as_i64()
        .is_some_and(|old| old != guarantor)
    {
        return Err(conflict(
            "Review the guarantor change before sharing this payment plan.",
        ));
    }
    let holds = list(c, "collection_events")?;
    if [pid, guarantor].iter().any(|&who| {
        holds
            .iter()
            .rev()
            .find(|event| event["patient_id"] == who)
            .is_some_and(|event| event["hold"] == true)
    }) {
        return Err(conflict(
            "Review the statement hold in Collections before printing.",
        ));
    }
    let schedule=d["schedule"].as_array().ok_or_else(||bad("Missing plan schedule."))?.iter().map(|row|json!({
        "number":row["number"],"due_date":row["due_date"],"principal_cents":row.get("principal_cents").unwrap_or(&row["amount_cents"]),
        "interest_cents":row["interest_cents"].as_i64().unwrap_or(0),"applied_cents":row["paid_cents"],"remaining_cents":row["remaining_cents"]
    })).collect::<Vec<_>>();
    let mut statement = json!({"name":patient["name"],"id":id,"closed":p["status"]=="closed","frequency":p["frequency"],
      "as_of":d["detail_as_of"],"schedule":schedule,"rate_bps":p["interest_rate_bps"],"interest_cents":d["interest_cents"].as_i64().unwrap_or(0)});
    for key in [
        "principal_cents",
        "paid_cents",
        "remaining_cents",
        "overdue_cents",
        "due_cents",
        "future_cents",
    ] {
        statement[key] = d[key].clone();
    }
    statement["pending_interest"] = json!(d["interest_for_review_cents"].as_i64().unwrap_or(0) > 0);
    Ok(statement)
}
