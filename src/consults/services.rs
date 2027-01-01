//! A request is an independent, non-billable item. The performing practice's
//! history and any local completed procedure remain untouched by corrections.
use super::*;
use std::collections::BTreeSet;
use workflow::optional;
pub(super) fn orders(r: &Value) -> impl Iterator<Item = &Value> {
    r["followup"]["services"].as_array().into_iter().flatten()
}
fn opening(c: &Connection, r: &Value, data: &Value) -> ApiResult<Value> {
    object(
        data,
        &[
            "code",
            "description",
            "tooth",
            "surfaces",
            "requested_on",
            "target_date",
            "catalog_version_id",
        ],
    )?;
    let mut value = data.clone();
    if !value["catalog_version_id"].is_null() {
        let mut selected = json!({"catalog_version_id":value["catalog_version_id"]});
        procedure_catalog::prepare(c, &mut selected)?;
        for key in ["code", "description"] {
            if !value[key].is_null() && value[key] != selected[key] {
                return Err(conflict(
                    "Check the current code and description in the directory.",
                ));
            }
            value[key] = selected[key].clone();
        }
    }
    let code = procedure_catalog::canonical(optional(&value, "code")?, true)?;
    let description = text(&value, "description")?;
    if description.len() > 300 || description.chars().any(char::is_control) {
        return Err(bad("Use a single-line description of at most 300 bytes."));
    }
    let tooth = optional(&value, "tooth")?.to_ascii_uppercase();
    let surfaces = optional(&value, "surfaces")?.to_ascii_uppercase();
    if !tooth.is_empty() && !teeth::universal(&tooth) {
        return Err(bad("Use a Universal tooth identifier."));
    }
    if !surfaces.is_empty()
        && (tooth.is_empty()
            || !surfaces.chars().all(|s| "MODBLFI".contains(s))
            || surfaces.chars().collect::<BTreeSet<_>>().len() != surfaces.len())
    {
        return Err(bad("Use one tooth and unique surface letters."));
    }
    let requested = past_day(data, "requested_on")?;
    let target = canonical_day(text(data, "target_date")?)?;
    let p = record(c, "patients", integer(r, "patient_id")?)?;
    if target < requested
        || p["dob"].as_str().is_some_and(|s| !s.is_empty()) && requested < date(&p, "dob")?
    {
        return Err(bad(
            "Check the requested date, target date and patient birth date.",
        ));
    }
    Ok(
        json!({"code":code,"description":description,"tooth":tooth,"surfaces":surfaces,"requested_on":requested,"target_date":target,"catalog_version_id":value["catalog_version_id"]}),
    )
}

fn actual(c: &Connection, r: &Value, order: &Value, data: &Value) -> ApiResult<Value> {
    let service_id = integer(data, "service_id")?;
    let id = integer(data, "procedure_id")?;
    let p = on_patient(c, integer(r, "patient_id")?, "procedures", id)?;
    if p["status"] != "completed" {
        return Err(conflict("Link an already completed procedure."));
    }
    if list(c, "referrals")?
        .iter()
        .any(|x| orders(x).any(|s| s["procedure_id"] == id))
    {
        return Err(conflict(
            "This completed procedure is already linked to another request.",
        ));
    }
    let day = clinical_history::clinical_day(text(&p, "completed_at")?)
        .ok_or_else(|| bad("Check the completion date."))?;
    let code = text(&p, "code")?.to_ascii_uppercase();
    let tooth = optional(&p, "tooth")?.to_ascii_uppercase();
    let surfaces = optional(&p, "surfaces")?.to_ascii_uppercase();
    if day < date(order, "requested_on")?
        || !optional(order, "code")?.is_empty() && order["code"] != code
        || !optional(order, "tooth")?.is_empty() && order["tooth"] != tooth
        || !optional(order, "surfaces")?
            .chars()
            .all(|s| surfaces.contains(s))
    {
        return Err(conflict(
            "Review the service date, code, tooth and surfaces against the requested care.",
        ));
    }
    Ok(
        json!({"service_id":service_id,"result":"completed","procedure_id":id,"performed_on":day,"code":code,"description":p["description"],
 "provider":p["provider"],"tooth":tooth,"surfaces":surfaces}),
    )
}
fn reported(c: &Connection, r: &Value, order: &Value, data: &Value) -> ApiResult<Value> {
    object(
        data,
        &[
            "service_id",
            "result",
            "provider",
            "performed_on",
            "source",
            "report_id",
        ],
    )?;
    let day = past_day(data, "performed_on")?;
    if day < date(order, "requested_on")? {
        return Err(bad(
            "An outside completion cannot precede the service request.",
        ));
    }
    if !data["report_id"].is_null() {
        let report_id = integer(data, "report_id")?;
        if !r["followup"]["reports"].as_array().is_some_and(|reports| {
            reports.iter().any(|s| {
                s["report_id"] == report_id
                    && s["review_id"].is_i64()
                    && s["withdrawal_id"].is_null()
            })
        }) {
            return Err(conflict("Choose a signed report from this referral."));
        }
        let report = on_patient(c, integer(r, "patient_id")?, REVIEW, report_id)?;
        if day > date(&report["detail"], "report_date")? {
            return Err(bad("The report predates the recorded completion."));
        }
    }
    Ok(
        json!({"service_id":data["service_id"],"result":"completed","provider":text(data,"provider")?,"performed_on":day,
 "source":text(data,"source")?,"report_id":data["report_id"]}),
    )
}

pub(super) fn details(c: &Connection, r: &Value, action: &str, data: &Value) -> ApiResult<Value> {
    if action == "request_service" {
        return opening(c, r, data);
    }
    let id = integer(data, "service_id")?;
    let row = orders(r)
        .find(|s| s["service_id"] == id)
        .ok_or_else(|| bad("Choose a service on this referral."))?;
    if action == "reopen_service" {
        object(data, &["service_id", "result_id"])?;
        if !row["result_id"].is_i64() || row["result_id"] != data["result_id"] {
            return Err(conflict(
                "Recheck the current result before reopening a request.",
            ));
        }
        return Ok(data.clone());
    }
    if !row["result_id"].is_null() {
        return Err(conflict("Reopen this request before correcting a result."));
    }
    choice(data, "result", &["completed", "declined", "withdrawn"])?;
    if data["result"] != "completed" {
        object(data, &["service_id", "result"])?;
        return Ok(data.clone());
    }
    let request = on_patient(c, integer(r, "patient_id")?, REVIEW, id)?;
    let order = &request["detail"];
    if r["direction"] == "incoming" {
        object(data, &["service_id", "result", "procedure_id"])?;
        actual(c, r, order, data)
    } else {
        reported(c, r, order, data)
    }
}

pub(super) fn apply(f: &mut Value, action: &str, review: &Value) -> ApiResult<()> {
    if f["services"].is_null() {
        f["services"] = json!([]);
    }
    let items = f["services"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid referral services."))?;
    if action == "request_service" {
        items.push(json!({"service_id":review["id"]}));
    } else {
        let d = &review["detail"];
        let card = items
            .iter_mut()
            .find(|s| s["service_id"] == d["service_id"])
            .ok_or_else(|| bad("Unknown referral service."))?;
        *card = if action == "reopen_service" {
            json!({"service_id":d["service_id"]})
        } else {
            json!({"service_id":d["service_id"],"result_id":review["id"],"procedure_id":d["procedure_id"],"report_id":d["report_id"]})
        };
    }
    Ok(())
}
