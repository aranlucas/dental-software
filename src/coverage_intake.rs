//! A personal kiosk may submit primary and secondary dental coverage for
//! review. It never receives existing enrollees, plans or subscriber details.
use super::*;
use crate::workflow::{create, object, on_patient, optional, signed_attempt};
mod review;

pub(crate) const INTAKE: &str = "coverage_submissions";
pub(crate) const REVIEW: &str = "coverage_reviews";
pub(crate) const RECORDS: &[&str] = &[INTAKE, REVIEW];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/portal-insurance.js",
            asset(
                "text/javascript",
                include_str!("../static/portal-insurance.js"),
            ),
        )
        .route(
            "/coverage_intake.js",
            asset(
                "text/javascript",
                include_str!("../static/coverage_intake.js"),
            ),
        )
        .route(
            "/coverage_intake.css",
            asset("text/css", include_str!("../static/coverage_intake.css")),
        )
        .route("/api/coverage-intake/open", post(review::open))
        .route("/api/coverage-intake/preview", post(review::preview))
        .route("/api/coverage-intake/save", post(review::save))
}

fn identity(p: &Value) -> Value {
    json!({"id":p["id"],"name":p["name"],"dob":p["dob"],"status":p["status"],"guarantor_id":p["guarantor_id"]})
}
fn stamp(p: &Value) -> String {
    sha256_hex(&identity(p).to_string())
}
fn active(c: &Connection, pid: i64) -> ApiResult<Vec<Value>> {
    let reviews = patient_records(c, REVIEW, pid)?;
    Ok(patient_records(c, INTAKE, pid)?
        .into_iter()
        .filter(|u| !reviews.iter().any(|r| r["submission_id"] == u["id"]))
        .collect())
}
pub(crate) fn grant(c: &Connection, p: &Value, v: &Value) -> ApiResult<Value> {
    match v.get("collect_insurance") {
        None | Some(Value::Bool(false)) => return Ok(Value::Null),
        Some(Value::Bool(true)) => {}
        _ => {
            return Err(bad(
                "Choose whether to request new dental coverage information.",
            ));
        }
    }
    let rows = active(c, integer(p, "id")?)?;
    let available: Vec<_> = [1, 2]
        .into_iter()
        .filter(|level| !rows.iter().any(|s| s["priority"] == *level))
        .collect();
    if available.is_empty() {
        return Err(conflict(
            "Review the pending coverage submissions before requesting more.",
        ));
    }
    Ok(json!({"identity":stamp(p),"requested":available,"sent":{}}))
}
pub(crate) fn view(p: &Value, scope: &Value) -> Value {
    if scope.is_null() {
        return Value::Null;
    }
    if scope["identity"] != stamp(p) {
        return json!({"stale":true});
    }
    let slots: Vec<Value> = (1..=2)
        .filter(|n| {
            scope["requested"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(n)))
        })
        .map(|n| json!({"priority":n,"sent":scope["sent"][n.to_string()].is_number()}))
        .collect();
    json!({"slots":slots})
}
fn printable(v: &Value, k: &str, limit: usize, required: bool) -> ApiResult<String> {
    let value = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if value.chars().count() > limit || value.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use at most {limit} printable characters for {}.",
            k.replace('_', " ")
        )));
    }
    Ok(value.to_string())
}
fn card(c: &Connection, pid: i64, grant: &Value, v: &Value, key: &str) -> ApiResult<Value> {
    if v[key].is_null() {
        return Ok(Value::Null);
    }
    let slot = integer(v, key)?;
    if !(1..=5).contains(&slot) {
        return Err(bad("Choose an insurance card uploaded on this pass."));
    }
    let id = grant["items"][(slot - 1) as usize]
        .as_i64()
        .ok_or_else(|| bad("Choose an insurance card uploaded on this pass."))?;
    let item = on_patient(c, pid, uploads::UPLOAD, id)?;
    if item["kind"] != "insurance"
        || patient_records(c, uploads::REVIEW, pid)?
            .iter()
            .any(|r| r["upload_id"] == id && r["decision"] == "declined")
    {
        return Err(bad("That file is unavailable as an insurance card."));
    }
    Ok(json!({"upload_id":id,"digest":item["digest"]}))
}
fn details(p: &Value, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "carrier",
            "group_number",
            "plan_name",
            "member_id",
            "relationship",
            "subscriber_name",
            "subscriber_dob",
            "effective_date",
            "end_date",
            "employer",
        ],
    )?;
    let carrier = printable(v, "carrier", 140, true)?;
    let group = printable(v, "group_number", 60, false)?;
    let plan = printable(v, "plan_name", 140, false)?;
    let member = printable(v, "member_id", 100, true)?;
    if !carrier.chars().any(char::is_alphanumeric) || !member.chars().any(char::is_alphanumeric) {
        return Err(bad(
            "Enter the carrier and a subscriber ID with letters or numbers.",
        ));
    }
    let employer = printable(v, "employer", 140, false)?;
    let start = optional(v, "effective_date")?;
    let end = optional(v, "end_date")?;
    if !start.is_empty() {
        canonical_day(start)?;
    }
    if !end.is_empty() {
        canonical_day(end)?;
        if !start.is_empty() && start > end {
            return Err(bad(
                "The last day of coverage must be on or after the start date.",
            ));
        }
    }
    choice(v, "relationship", &["self", "spouse", "child", "other"])?;
    let relationship = text(v, "relationship")?;
    let (name, dob) = if relationship == "self" {
        if !optional(v, "subscriber_name")?.is_empty() || !optional(v, "subscriber_dob")?.is_empty()
        {
            return Err(bad(
                "Use the patient's own details when the patient is the subscriber.",
            ));
        }
        (p["name"].clone(), p["dob"].clone())
    } else {
        let name = printable(v, "subscriber_name", 150, true)?;
        let dob = optional(v, "subscriber_dob")?;
        if !dob.is_empty() {
            workflow::past_day(v, "subscriber_dob")?;
        }
        (json!(name), json!(dob))
    };
    Ok(
        json!({"carrier":carrier,"group_number":group,"plan_name":plan,"employer":employer,"subscriber_id":member,"relationship":relationship,"subscriber_name":name,"subscriber_dob":dob,"effective_date":start,"end_date":end}),
    )
}
pub(crate) fn receive(c: &Connection, p: &Value, scope: &mut Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &[
            "action",
            "priority",
            "values",
            "front_slot",
            "back_slot",
            "signer",
            "signer_role",
            "relationship",
            "attest",
            "request_id",
        ],
    )?;
    let pid = integer(p, "id")?;
    let rank = integer(v, "priority")?;
    let grant = &scope["insurance"];
    if grant["identity"] != stamp(p)
        || !grant["requested"]
            .as_array()
            .is_some_and(|items| items.contains(&v["priority"]))
    {
        return Err(conflict(
            "Coverage intake is unavailable. Check with the office about a new pass.",
        ));
    }
    let signer = intake::signer(v)?;
    let values = details(p, &v["values"])?;
    let (fingerprint, prior) = signed_attempt(
        c,
        INTAKE,
        &json!({"patient_id":pid,"confirm":true,"request_id":v["request_id"],"input":v}),
    )?;
    if let Some(old) = prior {
        if old["id"] == grant["sent"][rank.to_string()] {
            return Ok(());
        }
        return Err(conflict("Review the insurance request on this pass."));
    }
    if !grant["sent"][rank.to_string()].is_null()
        || active(c, pid)?.iter().any(|r| r["priority"] == rank)
    {
        return Err(conflict(
            "This coverage request has already been submitted.",
        ));
    }
    let front = card(c, pid, &scope["upload"], v, "front_slot")?;
    let back = card(c, pid, &scope["upload"], v, "back_slot")?;
    if !back.is_null() && (front.is_null() || front == back) {
        return Err(bad(
            "Choose the front or complete card first. Use a separate file for the back.",
        ));
    }
    let item = create(
        c,
        INTAKE,
        json!({"patient_id":pid,"identity":identity(p),"priority":rank,"values":values,"signer":signer,"front":front,"back":back,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    scope["insurance"]["sent"][rank.to_string()] = item["id"].clone();
    Ok(())
}
