//! External dental lab work orders for the local practice. Pricing represents
//! an expected cost to the practice. No patient charge or transmission is made.
use super::*;
use chrono::{Datelike, Duration};
use std::collections::BTreeSet;
use workflow::{
    check_revision, create, linked, object, on_patient, optional, signed_attempt, transition,
};
mod slips;
mod tracking;
const TRACK: &str = "lab_tracking";
const SERVICE: &str = "lab_services";
const SLIP: &str = "lab_slips";
pub(super) const GLOBAL: &[&str] = &[SERVICE];
pub(super) const RECORDS: &[&str] = &[SERVICE, SLIP, TRACK];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/labwork.js",
            asset("text/javascript", include_str!("../static/labwork.js")),
        )
        .route(
            "/labwork.css",
            asset("text/css", include_str!("../static/labwork.css")),
        )
        .route(
            "/lab-track-model.js",
            asset(
                "text/javascript",
                include_str!("../static/lab-track-model.js"),
            ),
        )
        .route(
            "/lab-tracking.js",
            asset("text/javascript", include_str!("../static/lab-tracking.js")),
        )
        .route(
            "/lab-tracking.css",
            asset("text/css", include_str!("../static/lab-tracking.css")),
        )
        .route("/api/labwork/track", post(tracking::track))
        .route("/api/labwork/services", post(service))
        .route("/api/labwork/preview", post(slips::preview))
        .route("/api/labwork/create", post(slips::order))
}
fn line<'a>(v: &'a Value, k: &str, required: bool) -> ApiResult<&'a str> {
    let s = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if s.len() > 200 || s.chars().any(char::is_control) {
        return Err(bad(&format!("Keep {k} to one short line")));
    }
    Ok(s)
}
fn range(v: &Value, k: &str, min: i64, max: i64) -> ApiResult<i64> {
    let n = integer(v, k)?;
    if !(min..=max).contains(&n) {
        return Err(bad(&format!("Enter {k} between {min} and {max}")));
    }
    Ok(n)
}
fn dates(v: &Value) -> ApiResult<BTreeSet<NaiveDate>> {
    let mut out = BTreeSet::new();
    let days = v["closures"]
        .as_array()
        .filter(|r| r.len() <= 180)
        .ok_or_else(|| bad("Choose up to 180 closure dates"))?;
    for d in days {
        let date = canonical_day(d.as_str().ok_or_else(|| bad("Invalid closure day"))?)?;
        if !out.insert(date) {
            return Err(bad("Remove duplicate closure dates"));
        }
    }
    Ok(out)
}
fn weekdays(v: &Value) -> ApiResult<BTreeSet<u32>> {
    let mut out = BTreeSet::new();
    let days = v["weekdays"]
        .as_array()
        .filter(|days| !days.is_empty() && days.len() <= 7)
        .ok_or_else(|| bad("Choose at least one working weekday"))?;
    for n in days {
        let number = n
            .as_u64()
            .filter(|i| (1..=7).contains(i))
            .ok_or_else(|| bad("Unknown weekday"))?;
        if !out.insert(number as u32) {
            return Err(bad("Repeated working day"));
        }
    }
    Ok(out)
}
fn due_date(service: &Value, dispatch: NaiveDate) -> ApiResult<NaiveDate> {
    let closures = dates(service)?;
    let calendar = weekdays(service)?;
    let mut remaining =
        range(service, "work_days", 1, 180)? + range(service, "travel_days", 0, 60)?;
    let mut date = dispatch;
    while remaining > 0 {
        date = date
            .checked_add_signed(Duration::days(1))
            .ok_or_else(|| bad("Choose an earlier dispatch date"))?;
        if date.year() > 9999 {
            return Err(bad("Choose an earlier dispatch date"));
        }
        if calendar.contains(&date.weekday().number_from_monday()) && !closures.contains(&date) {
            remaining -= 1;
        }
    }
    Ok(date)
}
async fn service(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "laboratory_id",
            "code",
            "name",
            "material",
            "shade_guide",
            "unit_cents",
            "work_days",
            "travel_days",
            "weekdays",
            "closures",
            "instructions",
            "status",
            "reason",
            "id",
            "revision",
        ],
    )?;
    choice(&v, "status", &["active", "archived"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let lab = record(&tx, "laboratories", integer(&v, "laboratory_id")?)?;
    if lab["active"] != true && v["status"] == "active" {
        return Err(bad("Choose an active dental laboratory"));
    }
    let code = line(&v, "code", true)?.to_ascii_uppercase();
    if list(&tx, SERVICE)?
        .iter()
        .any(|s| s["id"] != v["id"] && s["laboratory_id"] == lab["id"] && s["code"] == code)
    {
        return Err(conflict(
            "A service already uses this code at the selected laboratory",
        ));
    }
    let mut fields = json!({"laboratory_id":lab["id"],"code":code,"name":line(&v,"name",true)?,"status":text(&v,"status")?,
        "material":line(&v,"material",false)?,"shade_guide":line(&v,"shade_guide",false)?,"instructions":optional(&v,"instructions")?,
        "unit_cents":range(&v,"unit_cents",0,100_000_000)?,"work_days":range(&v,"work_days",1,180)?,
        "travel_days":range(&v,"travel_days",0,60)?,"weekdays":weekdays(&v)?,"closures":dates(&v)?});
    let saved = if v["id"].is_null() {
        if fields["status"] != "active" || !v["revision"].is_null() {
            return Err(bad("Create an active service"));
        }
        fields["events"] = json!([]);
        create(&tx, SERVICE, fields)?
    } else {
        let mut r = record(&tx, SERVICE, integer(&v, "id")?)?;
        check_revision(&r, &v)?;
        if r["laboratory_id"] != lab["id"] {
            return Err(conflict("Create a separate service for another lab"));
        }
        let mut before = json!({});
        for (key, value) in fields.as_object().unwrap() {
            if r[key] != *value {
                before[key] = r[key].clone();
                r[key] = value.clone();
            }
        }
        if before == json!({}) {
            return Err(bad("No changes to save"));
        }
        transition(
            &tx,
            SERVICE,
            &mut r,
            json!({"status":fields["status"],"note":text(&v,"reason")?,"before":before}),
        )?;
        r
    };
    tx.commit()?;
    Ok(Json(saved))
}
