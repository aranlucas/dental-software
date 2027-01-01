//! Front-desk inquiries can be followed without opening a chart. Registration
//! has its own duplicate review, and a callback request never grants broader
//! permission to contact a patient.
use super::*;
use workflow::{check_revision, create, object, optional, past_day, signed_attempt, transition};
mod followup;
pub(crate) mod holds;
pub(crate) mod welcome;
pub(super) const HOLD: &str = "first_visit_holds";
mod registration;
pub(crate) mod routing;
pub(crate) mod tracking;
pub(super) const INQUIRY: &str = "prospect_inquiries";
pub(super) const MATCH: &str = "prospect_registrations";
pub(super) const RECORDS: &[&str] = &[INQUIRY, MATCH, HOLD, routing::POLICY, tracking::EVENT];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(welcome::routes())
        .merge(routing::routes())
        .merge(tracking::routes())
        .route(
            "/prospects.js",
            asset("text/javascript", include_str!("../static/prospects.js")),
        )
        .route(
            "/prospects.css",
            asset("text/css", include_str!("../static/prospects.css")),
        )
        .route("/api/prospects/new", post(new))
        .route("/api/prospects/update", post(followup::update))
        .route("/api/prospects/review", post(registration::review))
        .route("/api/prospects/register", post(registration::register))
}
fn compact<'a>(v: &'a Value, k: &str, required: bool, limit: usize) -> ApiResult<&'a str> {
    let s = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if s.chars().count() > limit || s.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use a single line of up to {limit} characters for {k}."
        )));
    }
    Ok(s)
}
fn owner(c: &Connection, v: &Value) -> ApiResult<Value> {
    if v["assignee_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "assignee_id")?;
    team::directory(c)?
        .into_iter()
        .find(|p| p["id"] == id && matches!(p["role"].as_str(), Some("admin" | "receptionist")))
        .ok_or_else(|| bad("Choose an active administrator or receptionist."))
}
fn contact(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &["name", "dob", "phone", "email", "callback", "permission"],
    )?;
    let name = compact(v, "name", true, 200)?;
    let dob = optional(v, "dob")?;
    if !dob.is_empty() {
        past_day(v, "dob")?;
    }
    let phone = compact(v, "phone", false, 60)?;
    if !phone.is_empty() && patient_matches::phone_key(phone).is_none() {
        return Err(bad(
            "Check the phone number, including area code. Enter 10–15 digits.",
        ));
    }
    let email = compact(v, "email", false, 254)?;
    if !email.is_empty()
        && (email.contains(char::is_whitespace)
            || !email
                .split_once('@')
                .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !b.contains('@')))
    {
        return Err(bad("Check the email address."));
    }
    let ch = match v["callback"].as_str() {
        Some("phone") if !phone.is_empty() => "phone",
        Some("email") if !email.is_empty() => "email",
        Some("none") => "none",
        _ => {
            return Err(bad(
                "Choose a callback channel with matching contact details, or no outbound contact.",
            ));
        }
    };
    if ch != "none" && v["permission"] != true {
        return Err(bad("Verify permission to follow up on this inquiry."));
    }
    Ok(
        json!({"name":name,"phone":phone,"email":email,"dob":dob,"callback":ch,"permission":ch!="none"}),
    )
}
fn details(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "contact",
            "site_id",
            "source_version_id",
            "interest",
            "preference",
        ],
    )?;
    let site = if v["site_id"].is_null() {
        Value::Null
    } else {
        let site = record(c, "office_sites", integer(v, "site_id")?)?;
        if site["active"] != true {
            return Err(conflict("Choose an active office."));
        }
        json!({"id":site["id"],"name":site["name"]})
    };
    let source = if v["source_version_id"].is_null() {
        Value::Null
    } else {
        let s = sources::active(c, integer(v, "source_version_id")?)?;
        json!({"version_id":s["id"],"id":sources::root(&s),"name":s["name"],"kind":s["kind"]})
    };
    Ok(
        json!({"site":site,"source":source,"contact":contact(&v["contact"])?,"interest":compact(v,"interest",true,200)?,"preference":compact(v,"preference",false,250)?}),
    )
}
fn due(v: &Value) -> ApiResult<NaiveDate> {
    let day = canonical_day(text(v, "next_on")?)?;
    if day < Local::now().date_naive() {
        return Err(bad("Choose today or a future review date."));
    }
    Ok(day)
}
fn current(c: &Connection, v: &Value) -> ApiResult<Value> {
    let item = record(c, INQUIRY, integer(v, "id")?)?;
    check_revision(&item, v)?;
    if item["status"] == "registered" {
        return Err(conflict("This inquiry already has a chart."));
    }
    Ok(item)
}
async fn new(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "details",
            "received_on",
            "channel",
            "route",
            "policy_id",
            "assignee_id",
            "next_on",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = signed_attempt(&tx, INQUIRY, &v)?;
    if let Some(old) = replay {
        return Ok(Json(old));
    }
    if !matches!(
        v["channel"].as_str(),
        Some("phone" | "email" | "walk_in" | "referral" | "website" | "social" | "other")
    ) {
        return Err(bad("Choose how the inquiry arrived."));
    }
    let received = past_day(&v, "received_on")?;
    let info = details(&tx, &v["details"])?;
    if info["contact"]["dob"]
        .as_str()
        .is_some_and(|s| s > received.to_string().as_str())
    {
        return Err(bad("A birth date must be on or before the inquiry date."));
    }
    let arranged = routing::assign(&tx, &v, &v["channel"], &info, false, None)?;
    let saved = create(
        &tx,
        INQUIRY,
        json!({"details":info,"received_on":received,"channel":v["channel"],"status":"new",
         "routing":arranged,"assignee":arranged["assignee"],"next_on":arranged["next_on"],"note":compact(&v,"note",false,500)?,"events":[],
         "request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
