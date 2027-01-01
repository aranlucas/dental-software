//! Billing projection. Clinical notes, instructions and appliances stay on the chart.
use super::*;
use std::collections::BTreeMap;

pub(super) fn summary(case: &Value) -> Value {
    json!({"id":case["id"],"patient_id":case["patient_id"],"plan_id":case["plan_id"],"status":case["status"],"provider":case["provider"],
        "opened_on":case["opened_on"],"start_date":case["start_date"],"expected_end":case["expected_end"],"target_visits":case["target_visits"],
        "procedure_id":case["procedure_id"],"is_transfer":case["transfer_from"].as_str().is_some_and(|s|!s.is_empty())})
}

pub(super) fn services(c: &Connection, pid: i64) -> ApiResult<BTreeMap<i64, Value>> {
    let mut items = BTreeMap::new();
    for p in list(c, "procedures")?
        .into_iter()
        .filter(|p| p["patient_id"] == pid)
    {
        let mut item = json!({});
        for k in [
            "id",
            "code",
            "status",
            "provider",
            "completed_at",
            "fee_cents",
        ] {
            item[k] = p[k].clone();
        }
        items.insert(integer(&p, "id")?, item);
    }
    let mut charges = BTreeMap::new();
    let mut credits = BTreeMap::new();
    for line in list(c, "ledger")?
        .into_iter()
        .filter(|l| l["patient_id"] == pid)
    {
        let charge_id = integer(&line, "id")?;
        if line["kind"] == "charge" {
            if let Some(id) = line["procedure_id"].as_i64()
                && let Some(service) = items.get_mut(&id)
            {
                if service["charge"].is_object() {
                    return Err(conflict(
                        "The same service appears on two charges. Review the ledger.",
                    ));
                }
                let amount = integer(&line, "amount_cents")?;
                service["charge"] = json!({"id":charge_id,"amount_cents":amount,"outstanding_cents":amount,"patient_cents":0,"insurance_cents":0,"other_cents":0});
                charges.insert(charge_id, id);
            }
        } else if line["kind"] == "payment" {
            credits.insert(
                charge_id,
                if line["claim_id"].is_i64() {
                    "insurance_cents"
                } else {
                    "patient_cents"
                },
            );
        }
    }
    let today = Local::now().date_naive();
    for a in list(c, "allocations")?
        .into_iter()
        .filter(|a| a["patient_id"] == pid)
    {
        if let Some(id) = charges.get(&integer(&a, "charge_id")?)
            && accounts::allocation_active(&a, today)?
        {
            let amount = integer(&a, "amount_cents")?;
            let key = credits
                .get(&integer(&a, "credit_id")?)
                .copied()
                .unwrap_or("other_cents");
            let charge = &mut items
                .get_mut(id)
                .ok_or_else(|| bad("Unknown case charge"))?["charge"];
            charge[key] = json!(integer(charge, key)? + amount);
            charge["outstanding_cents"] = json!(integer(charge, "outstanding_cents")? - amount);
        }
    }
    for plan in list(c, "payment_plans")?
        .into_iter()
        .filter(|p| p["patient_id"] == pid && p["status"] == "active")
    {
        for snap in plan["charge_snapshots"].as_array().into_iter().flatten() {
            if let Some(id) = charges.get(&integer(snap, "id")?)
                && let Some(service) = items.get_mut(id)
            {
                service["charge"]["payment_plan_id"] = plan["id"].clone();
                service["charge"]["payment_case_id"] = plan["ortho_case_id"].clone();
            }
        }
    }
    Ok(items)
}
pub(super) fn project(
    schedule: &Value,
    links: &BTreeMap<String, i64>,
    services: &BTreeMap<i64, Value>,
) -> ApiResult<Value> {
    let mut lines = Vec::new();
    let mut totals = json!({"amount_cents":0,"outstanding_cents":0,"insurance_cents":0,"patient_cents":0,"other_cents":0,"linked_cents":0,"linked":0,"completed":0});
    for mut line in schedule["stages"].as_array().into_iter().flatten().cloned() {
        if let Some(id) = links.get(text(&line, "key")?) {
            let service = services
                .get(id)
                .ok_or_else(|| bad("A linked service is missing"))?;
            line["service"] = service.clone();
            line["variance_cents"] =
                json!(integer(service, "fee_cents")? - integer(&line, "amount_cents")?);
            totals["linked_cents"] =
                json!(integer(&totals, "linked_cents")? + integer(service, "fee_cents")?);
            totals["linked"] = json!(integer(&totals, "linked")? + 1);
            if service["status"] == "completed" {
                totals["completed"] = json!(integer(&totals, "completed")? + 1);
            }
            if service["charge"].is_object() {
                for key in [
                    "amount_cents",
                    "outstanding_cents",
                    "patient_cents",
                    "insurance_cents",
                    "other_cents",
                ] {
                    totals[key] = json!(integer(&totals, key)? + integer(&service["charge"], key)?);
                }
            }
        }
        lines.push(line);
    }
    Ok(json!({"lines":lines,"totals":totals}))
}
