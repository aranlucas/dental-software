//! Local prescription-history documentation in a fictional practice. Records
//! cannot authorize treatment, create a prescription or contact a pharmacy.
use super::*;
use workflow::{
    check_revision, create, linked, object, on_patient, optional, past_day, signed_attempt,
    transition,
};
mod directory;
mod drafts;
mod review;
const PHARMACY: &str = "rx_pharmacies";
const LIBRARY: &str = "rx_templates";
const PREF: &str = "rx_preferences";
const DRAFT: &str = "rx_drafts";
const HISTORY: &str = "rx_history";
pub(super) const GLOBAL: &[&str] = &[PHARMACY, LIBRARY];
pub(super) const RECORDS: &[&str] = &[PHARMACY, LIBRARY, PREF, DRAFT, HISTORY];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/rx.js",
            asset("text/javascript", include_str!("../static/rx.js")),
        )
        .route(
            "/rx.css",
            asset("text/css", include_str!("../static/rx.css")),
        )
        .route("/api/rx/directory", post(directory::directory))
        .route("/api/rx/preference", post(directory::preference))
        .route("/api/rx/draft", post(drafts::draft))
        .route("/api/rx/discard", post(drafts::discard))
        .route("/api/rx/preview", post(review::preview))
        .route("/api/rx/sign", post(review::sign))
        .route("/api/rx/close", post(review::close))
}
fn line<'a>(v: &'a Value, key: &str, required: bool) -> ApiResult<&'a str> {
    let s = if required {
        text(v, key)?
    } else {
        optional(v, key)?
    };
    if s.len() > 240 || s.chars().any(char::is_control) {
        return Err(bad(&format!("Enter a short single line for {key}")));
    }
    Ok(s)
}
fn same(x: &Value, y: &Value) -> bool {
    x.as_str().is_some_and(|s| {
        y.as_str()
            .is_some_and(|t| s.trim().to_lowercase() == t.trim().to_lowercase())
    })
}
fn medication(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "name",
            "strength",
            "form",
            "directions",
            "quantity",
            "days",
            "refills",
            "substitution",
        ],
    )?;
    let days = line(v, "days", false)?;
    if !days.is_empty() {
        let (a, b) = days.split_once('.').unwrap_or((days, ""));
        if a.is_empty()
            || a.len() > 4
            || b.len() > 2
            || days.ends_with('.')
            || !a.bytes().chain(b.bytes()).all(|x| x.is_ascii_digit())
            || !days.bytes().any(|x| matches!(x, b'1'..=b'9'))
        {
            return Err(bad("Enter a positive number of days or leave it blank"));
        }
    }
    if !v["refills"].is_null() && !(0..=999).contains(&integer(v, "refills")?) {
        return Err(bad("Use a whole refill count or leave it blank"));
    }
    choice(v, "substitution", &["Unspecified", "Allowed", "As written"])?;
    Ok(
        json!({"name":line(v,"name",true)?,"strength":line(v,"strength",false)?,"form":line(v,"form",false)?,
        "directions":optional(v,"directions")?,"quantity":line(v,"quantity",false)?,"days":days,"refills":v["refills"],
        "substitution":text(v,"substitution")?}),
    )
}
fn current(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let r = on_patient(c, pid, HISTORY, id)?;
    if r["status"] != "recorded" || list(c, HISTORY)?.iter().any(|x| x["previous_id"] == id) {
        return Err(conflict("Only the latest recorded entry can be selected"));
    }
    Ok(r)
}
pub(super) fn check_report(c: &Connection, v: &Value) -> ApiResult<()> {
    if v["rx_history_id"].is_null() {
        return Ok(());
    }
    let entry = current(c, integer(v, "patient_id")?, integer(v, "rx_history_id")?)?;
    if v["category"] != "medication"
        || v["source"] != "Prior chart"
        || !v["previous_id"].is_null()
        || !same(&entry["medication"]["name"], &v["title"])
    {
        return Err(bad(
            "Link this prescription history to a matching new medication report",
        ));
    }
    Ok(())
}
