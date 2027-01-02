//! Build a patient handout from the presentation snapshot. Never serialize the
//! staff case, private notes, decision history or coverage identifiers.
use super::*;

pub(crate) fn options(case: &Value) -> ApiResult<Vec<Value>> {
    case["options"].as_array().ok_or_else(||bad("Missing treatment options."))?.iter().map(|o|{
        let lines=o["lines"].as_array().ok_or_else(||bad("Missing treatments."))?.iter().map(|l|json!({"phase":l["phase"],"tooth":l["tooth"],"description":l["description"],"fee_cents":l["fee_cents"]})).collect::<Vec<_>>();
        let mut option=json!({"name":o["name"],"total_cents":o["total_cents"],"insurance_cents":o["insurance_cents"],"lines":lines});
        if let Some(q)=o.get("discount"){option["discount"]=discounts::patient_copy(q);}
        if let Some(q)=o.get("membership"){option["membership"]=memberships::estimates::portal(q);}
        if let Some(q)=o.get("estimate"){
            option["estimate"]=json!({"received_on":q["received_on"],"expires":q["expires"],"patient_cents":q["patient_cents"],"reduction_cents":q["reduction_cents"],"deductible_cents":q["deductible_cents"]});
            if q["source"]=="office"{
              for key in ["source","service_date","include_pending"]{option["estimate"][key]=q[key].clone();}
              if let Some(plans)=q["plans"].as_array(){
                  option["estimate"]["plans"]=json!(plans.iter().map(|x|json!({"benefit_cents":x["benefit_cents"],"deductible_cents":x["deductible_cents"]})).collect::<Vec<_>>());
              }
            }
        }
        Ok(option)
    }).collect()
}

fn detailed(case: &Value) -> ApiResult<Vec<Value>> {
    let mut patient = options(case)?;
    for (i, option) in patient.iter_mut().enumerate() {
        let staff = &case["options"][i];
        let items = option["lines"]
            .as_array_mut()
            .ok_or_else(|| bad("Missing treatment rows."))?;
        for (n, row) in items.iter_mut().enumerate() {
            let service = &staff["lines"][n];
            row["code"] = service["code"].clone();
            row["surfaces"] = service["surfaces"].clone();
            if let Some(estimate) = staff.get("estimate") {
                let priced = estimate["lines"]
                    .as_array()
                    .and_then(|lines| {
                        lines
                            .iter()
                            .find(|x| x["procedure_id"] == service["procedure_id"])
                    })
                    .ok_or_else(|| conflict("Review the current quote before printing."))?;
                row["savings_cents"] = priced["reduction_cents"].clone();
                row["insurance_cents"] = priced["benefit_cents"].clone();
                row["patient_cents"] = priced["patient_cents"].clone();
            }
            if let Some(d) = staff.get("discount") {
                let entry = &d["lines"][n];
                if entry["procedure_id"] != service["procedure_id"] {
                    return Err(conflict("Review the selected discounts."));
                }
                row["savings_cents"] = entry["discount_cents"].clone();
                row["patient_cents"] = entry["net_cents"].clone();
            }
            if let Some(m) = staff.get("membership") {
                let priced = m["lines"]
                    .as_array()
                    .and_then(|lines| {
                        lines
                            .iter()
                            .find(|x| x["procedure_id"] == service["procedure_id"])
                    })
                    .ok_or_else(|| conflict("Review the member estimate before printing."))?;
                row["savings_cents"] = priced["line"]["discount_cents"].clone();
                row["patient_cents"] = priced["line"]["net_cents"].clone();
            }
        }
        let total = integer(staff, "total_cents")?;
        let patient_amount = if let Some(q) = staff.get("estimate") {
            Some(integer(q, "patient_cents")?)
        } else if let Some(q) = staff.get("membership").or_else(|| staff.get("discount")) {
            Some(integer(q, "patient_cents")?)
        } else {
            staff["insurance_cents"].as_i64().map(|n| total - n)
        };
        option["patient_cents"] = json!(patient_amount);
    }
    Ok(patient)
}
pub(crate) fn document(c: &Connection, case: &Value) -> ApiResult<Value> {
    let pid = integer(case, "patient_id")?;
    let patient = record(c, "patients", pid)?;
    let final_choice = matches!(case["status"].as_str(), Some("accepted" | "declined"));
    if !final_choice {
        if !matches!(case["status"].as_str(), Some("presented" | "deferred")) {
            return Err(conflict(
                "This case is no longer available for presentation.",
            ));
        }
        case_estimates::ensure_current(c, case)?;
    }
    let decision = if final_choice {
        let event = case["events"]
            .as_array()
            .and_then(|events| {
                events
                    .iter()
                    .rev()
                    .find(|e| e["attested"] == true && e["status"] == case["status"])
            })
            .ok_or_else(|| bad("Check the recorded decision."))?;
        json!({"signer":event["signer"],"recorded_at":event["recorded_at"],"status":event["status"],"selected_option":event["option_index"]})
    } else {
        Value::Null
    };
    Ok(
        json!({"id":case["id"],"revision":case["revision"],"patient":{"name":patient["name"],"dob":patient["dob"]},"name":case["name"],"presented":case["created_at"],"options":detailed(case)?,"decision":decision}),
    )
}
pub(crate) async fn handout(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "revision"])?;
    let c = lock(&db)?;
    let case = on_patient(&c, integer(&v, "patient_id")?, "treatment_cases", id)?;
    check_revision(&case, &v)?;
    let out = match decisions::archived(&c, &case)? {
        Some(doc) => doc,
        None => document(&c, &case)?,
    };
    audit(&c, "prepare_case_handout", "treatment_cases", id)?;
    Ok(Json(out))
}
