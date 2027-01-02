//! Incoming clinical summaries are a projection for human reconciliation.
//! Never display author-supplied markup, fetch URLs, or apply clinical facts
//! on receipt. Only a verified chart can retain the selected fields.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
mod ccd;
mod fhir;
pub(crate) mod reconcile;
pub(crate) const RECEIVED: &str = "incoming_summaries";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(reconcile::routes())
        .route("/api/summaries/incoming/preview", post(preview))
        .route("/api/summaries/incoming/receive", post(receive))
        .route(
            "/incoming-summary.js",
            asset(
                "text/javascript",
                include_str!("../../static/incoming-summary.js"),
            ),
        )
        .route(
            "/incoming-summary.css",
            asset(
                "text/css",
                include_str!("../../static/incoming-summary.css"),
            ),
        )
}
fn simple(s: &str, limit: usize) -> ApiResult<&str> {
    let s = s.trim();
    if s.is_empty()||s.len()>limit||s.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')){
        return Err(bad("Check a required name, date or label in the incoming summary. Use short, plain text."));
    }
    Ok(s)
}
fn short<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    simple(text(v, k)?, 200)
}
fn normal(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn verify(c: &Connection, pid: i64, source: &Value) -> ApiResult<Value> {
    let p = record(c, "patients", pid)?;
    let dob = short(&source["patient"], "dob")?;
    let name = normal(short(&source["patient"], "name")?);
    if canonical_day(dob)? > Local::now().date_naive() {
        return Err(bad("Check the date of birth."));
    }
    let matches =
        |row: &Value| row["dob"] == dob && row["name"].as_str().is_some_and(|n| normal(n) == name);
    if p["status"] != "active" || !matches(&p) {
        return Err(conflict(
            "The active chart must match both the full name and date of birth. Verify the person and source before continuing.",
        ));
    }
    if list(c, "patients")?
        .iter()
        .any(|r| r["id"] != pid && r["status"] == "active" && matches(r))
    {
        return Err(conflict(
            "Multiple active charts match this name and date of birth. Resolve the duplicate before continuing.",
        ));
    }
    Ok(json!({"id":pid,"name":p["name"],"dob":p["dob"]}))
}
// Absence and unknown-information assertions belong to a list review.
// Do not turn them into positive allergies, conditions or medications.
fn exclude_absence(item: &mut Value) {
    let title = normal(item["title"].as_str().unwrap_or_default());
    let code = item["code"].as_str().unwrap_or_default();
    let system = item["system"].as_str().unwrap_or_default();
    let words = title
        .split(|c: char| !c.is_alphanumeric())
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    if matches!(
        words,
        "no" | "unknown"
            | "none"
            | "absent"
            | "nka"
            | "nkda"
            | "denies"
            | "denied"
            | "negative"
            | "without"
    ) || system == "http://hl7.org/fhir/uv/ips/CodeSystem/absent-unknown-uv-ips"
        || matches!(
            code,
            "716186003" | "409137002" | "428607008" | "429625007" | "787481004" | "160245001"
        )
    {
        item["blocked"] = json!(
            "Possible absence or unknown information. Check the original during the list review."
        );
    }
}
fn protected() -> ApiError {
    bad(
        "This summary contains unsupported confidentiality or handling information. Keep the original in its approved system. Nothing was imported.",
    )
}
fn parse(v: &Value) -> ApiResult<Value> {
    let input = v["document"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 4 * 1024 * 1024)
        .ok_or_else(|| bad("Choose a UTF-8 summary file up to 4 MiB."))?;
    let raw = input.strip_prefix('\u{feff}').unwrap_or(input).trim();
    let mut source = if raw.starts_with('<') {
        ccd::extract(raw)?
    } else {
        fhir::extract(raw)?
    };
    source["checksum"] = json!(sha256_hex(input));
    let count = source["items"].as_array().map_or(0, Vec::len);
    if count == 0 || count > 100 || source.to_string().len() > 250_000 {
        return Err(bad(
            "Select a document containing 1–100 structured allergy, condition or medication entries. No lists have changed.",
        ));
    }
    for item in source["items"].as_array_mut().into_iter().flatten() {
        exclude_absence(item)
    }
    Ok(source)
}
fn proposed(c: &Connection, pid: i64, source: &Value) -> ApiResult<Value> {
    let person = verify(c, pid, source)?;
    if list(c, RECEIVED)?.iter().any(|r| {
        r["source"]["document_key"] == source["document_key"]
            || r["source"]["checksum"] == source["checksum"]
    }) {
        return Err(conflict(
            "This document or its identifier is already in the practice. Check the incoming history.",
        ));
    }
    let digest = sha256_hex(&json!([person, source]).to_string());
    Ok(json!({"patient":person,"source":source,"digest":digest}))
}
fn access(c: &Connection) -> ApiResult<()> {
    auth::permissions::guard(c, RECEIVED, None, &json!({}))
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "document"])?;
    let pid = integer(&v, "patient_id")?;
    let source = parse(&v)?;
    let c = lock(&db)?;
    access(&c)?;
    let out = proposed(&c, pid, &source)?;
    audit(&c, "compare_summary", "patients", pid)?;
    Ok(Json(out))
}
async fn receive(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "document",
            "digest",
            "received_from",
            "request_id",
            "confirm",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let from = short(&v, "received_from")?;
    let source = parse(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    access(&tx)?;
    let (fp, retry) = signed_attempt(&tx, RECEIVED, &v)?;
    if let Some(prior) = retry {
        return Ok(Json(prior));
    }
    let out = proposed(&tx, pid, &source)?;
    if v["digest"] != out["digest"] {
        return Err(conflict(
            "Review this file and the current chart before receiving the document.",
        ));
    }
    let saved = create(
        &tx,
        RECEIVED,
        json!({"patient_id":pid,"identity":out["patient"],"source":source,
      "received_from":from,"service_date":Local::now().date_naive(),"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
