//! A case may show one plan's response for the selected services. Give the
//! clinician only display amounts and validity dates. Recheck the source before
//! presentation, portal release or acceptance. Final decisions stay frozen.
use super::*;
use workflow::{check_revision, object, on_patient};

fn applicable(c: &Connection, r: &Value) -> ApiResult<bool> {
    let today = Local::now().date_naive();
    if r["status"] != "quoted"
        || date(&r["estimate"], "effective")? > today
        || date(&r["estimate"], "expires")? < today
    {
        return Ok(false);
    }
    match predet::current_coverage(c, r) {
        Ok(enrollment) => {
            let target = today.max(date(r, "service_date")?);
            Ok(date(&r["estimate"], "expires")? >= target
                && finance::coverage_contains(&enrollment, target)?)
        }
        Err(e) if e.0 == StatusCode::CONFLICT => Ok(false),
        Err(e) => Err(e),
    }
}
fn clean(r: &Value, indices: &[usize]) -> ApiResult<Value> {
    let q = &r["estimate"];
    let mut lines = Vec::new();
    let (mut benefit, mut reduction, mut patient, mut deductible) = (0, 0, 0, 0);
    for i in indices {
        let l = &r["lines"][*i];
        let v = &q["lines"][*i];
        if v["procedure_id"] != l["procedure_id"] {
            return Err(conflict("Review the estimate lines."));
        }
        benefit += integer(v, "benefit_cents")?;
        reduction += integer(v, "reduction_cents")?;
        patient += integer(v, "patient_cents")?;
        deductible += integer(v, "deductible_cents")?;
        lines.push(json!({"procedure_id":l["procedure_id"],"fee_cents":l["fee_cents"],"code":l["code"],"description":l["description"],
        "tooth":l["tooth"],"surfaces":l["surfaces"],"benefit_cents":v["benefit_cents"],"reduction_cents":v["reduction_cents"],
        "patient_cents":v["patient_cents"],"deductible_cents":v["deductible_cents"],"decision":v["decision"]}));
    }
    Ok(
        json!({"id":r["id"],"revision":r["revision"],"patient_id":r["patient_id"],"carrier":r["carrier"],"plan_name":r["plan_name"],
       "received_on":q["received_on"],"expires":q["expires"],"lines":lines,"benefit_cents":benefit,"reduction_cents":reduction,"patient_cents":patient,"deductible_cents":deductible}),
    )
}
pub(super) fn offers(c: &Connection) -> ApiResult<Value> {
    let mut output = Vec::new();
    for r in list(c, predet::REQUEST)? {
        if applicable(c, &r)? {
            let lines = r["lines"]
                .as_array()
                .ok_or_else(|| bad("Missing requested services"))?;
            let indices = (0..lines.len()).collect::<Vec<_>>();
            output.push(clean(&r, &indices)?);
        }
    }
    benefits::projections::offers(c, &mut output)?;
    Ok(json!(output))
}
fn resolve(c: &Connection, pid: i64, choice: &Value, option: &Value) -> ApiResult<Value> {
    if choice["source"] == "office" {
        return benefits::projections::resolve(c, pid, choice, option);
    }
    if !choice["source"].is_null() {
        return Err(bad("Unknown projection source."));
    }
    let r = on_patient(c, pid, predet::REQUEST, integer(choice, "id")?)?;
    check_revision(&r, choice)?;
    if !applicable(c, &r)? {
        return Err(conflict(
            "This estimate is no longer current. Review the case with the billing team.",
        ));
    }
    let requested = r["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing requested services"))?;
    let mut indices = Vec::new();
    for l in option["lines"]
        .as_array()
        .ok_or_else(|| bad("Missing option services"))?
    {
        let p = on_patient(c, pid, "procedures", integer(l, "procedure_id")?)?;
        let i = requested.iter().position(|old| {
            old["procedure_id"] == l["procedure_id"]
                && ["code", "description", "fee_cents", "tooth", "surfaces"]
                    .iter()
                    .all(|key| old[*key] == l[*key] && p[*key] == l[*key])
        });
        indices.push(i.ok_or_else(|| {
            conflict("The estimate must match all selected services, teeth and fees.")
        })?);
    }
    clean(&r, &indices)
}
pub(super) fn apply(c: &Connection, pid: i64, input: &Value, o: &mut Value) -> ApiResult<()> {
    o.as_object_mut().unwrap().remove("membership");
    o.as_object_mut().unwrap().remove("discount");
    if !input["discount"].is_null() {
        if ["membership", "estimate", "insurance_cents"]
            .iter()
            .any(|k| !input[*k].is_null())
        {
            return Err(bad(
                "Use self-pay discounts without membership or insurance estimates.",
            ));
        }
        let pricing = discounts::resolve(c, pid, &input["discount"], o)?;
        o.as_object_mut().unwrap().remove("estimate");
        o["insurance_cents"] = Value::Null;
        o["discount"] = pricing;
        return Ok(());
    }
    if !input["membership"].is_null() {
        if !input["estimate"].is_null() || !input["insurance_cents"].is_null() {
            return Err(bad(
                "Choose membership savings or an insurance estimate for this option.",
            ));
        }
        let linked = memberships::estimates::resolve(c, pid, &input["membership"], o)?;
        o.as_object_mut().unwrap().remove("estimate");
        o["insurance_cents"] = Value::Null;
        o["membership"] = linked;
        return Ok(());
    }
    let choice = &input["estimate"];
    if choice.is_null() {
        if !input["insurance_cents"].is_null()
            && !(0..=integer(o, "total_cents")?).contains(&integer(input, "insurance_cents")?)
        {
            return Err(bad(
                "Estimated insurance must be between zero and the option total",
            ));
        }
        o["insurance_cents"] = input["insurance_cents"].clone();
        o.as_object_mut().unwrap().remove("estimate");
    } else {
        object(choice, &["id", "revision", "source"])?;
        if !input["insurance_cents"].is_null() {
            return Err(bad(
                "Choose a payer estimate or enter a manual insurance amount.",
            ));
        }
        let linked = resolve(c, pid, choice, o)?;
        o["insurance_cents"] = linked["benefit_cents"].clone();
        o["estimate"] = linked;
    }
    Ok(())
}
pub(super) fn current(c: &Connection, case: &Value) -> ApiResult<bool> {
    for option in case["options"]
        .as_array()
        .ok_or_else(|| bad("Missing treatment options"))?
    {
        if !discounts::fresh(c, integer(case, "patient_id")?, option)?
            || !memberships::estimates::fresh(c, integer(case, "patient_id")?, option)?
        {
            return Ok(false);
        }
        if let Some(linked) = option.get("estimate") {
            match resolve(c, integer(case, "patient_id")?, linked, option) {
                Ok(snapshot) if &snapshot == linked => (),
                Ok(_) => return Ok(false),
                Err(e) if e.0 == StatusCode::CONFLICT => return Ok(false),
                Err(e) => return Err(e),
            }
        }
    }
    Ok(true)
}
pub(super) fn ensure_current(c: &Connection, case: &Value) -> ApiResult<()> {
    if current(c, case)? {
        Ok(())
    } else {
        Err(conflict(
            "An estimate has changed or expired. Review all options again before sharing or accepting this case.",
        ))
    }
}

pub(super) async fn change(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "revision",
            "option_index",
            "estimate",
            "insurance_cents",
            "membership",
            "discount",
            "note",
            "confirm",
        ],
    )?;
    if v["confirm"] != true
        || v.get("estimate").is_none()
            && v.get("insurance_cents").is_none()
            && v.get("membership").is_none()
            && v.get("discount").is_none()
    {
        return Err(bad("Confirm the revised estimate or clear it explicitly."));
    }
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = on_patient(&tx, pid, "treatment_cases", id)?;
    check_revision(&item, &v)?;
    if !matches!(item["status"].as_str(), Some("presented" | "deferred")) {
        return Err(conflict(
            "Only an undecided case can receive a new estimate.",
        ));
    }
    let i = integer(&v, "option_index")?;
    let option = item["options"]
        .as_array_mut()
        .and_then(|a| a.get_mut(i as usize))
        .ok_or_else(|| bad("Choose one option in this case."))?;
    let details = |o: &Value| json!({"estimate":o["estimate"],"insurance_cents":o["insurance_cents"],"membership":o["membership"],"discount":o["discount"]});
    let before = details(option);
    apply(&tx, pid, &v, option)?;
    let after = details(option);
    if before == after {
        return Err(bad("Choose a different estimate or amount."));
    }
    let event = json!({"status":item["status"],"kind":"estimate","option_index":i,"note":text(&v,"note")?,"before":before,"after":after});
    workflow::transition(&tx, "treatment_cases", &mut item, event)?;
    tx.commit()?;
    Ok(Json(item))
}
