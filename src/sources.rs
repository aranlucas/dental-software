//! Versioned sources, patient attribution and acknowledgments. A clinical
//! referral and the source of a new patient are independent facts.
use super::*;
use std::collections::BTreeMap;
use workflow::{create, object, optional, past_day, signed_attempt};
pub(super) const SOURCE: &str = "referral_source_versions";
pub(super) const LINK: &str = "patient_sources";
pub(super) const THANKS: &str = "source_acknowledgments";
pub(super) const RECORDS: &[&str] = &[SOURCE, LINK, THANKS];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/sources.js",
            asset("text/javascript", include_str!("../static/sources.js")),
        )
        .route(
            "/sources.css",
            asset("text/css", include_str!("../static/sources.css")),
        )
        .route("/api/sources/directory", post(directory))
        .route("/api/sources/attribute", post(attribute))
        .route("/api/sources/acknowledge", post(acknowledge))
}
fn changed() -> ApiError {
    conflict("The source or chart changed. Refresh and verify your selection.")
}
fn compact<'a>(v: &'a Value, k: &str, required: bool, max: usize) -> ApiResult<&'a str> {
    let s = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use a single line of up to {max} characters for {k}."
        )));
    }
    Ok(s)
}
fn normalized(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
pub(super) fn root(row: &Value) -> i64 {
    row["source_id"]
        .as_i64()
        .unwrap_or_else(|| row["id"].as_i64().unwrap_or_default())
}
pub(super) fn latest(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    Ok(list(c, SOURCE)?
        .into_iter()
        .map(|x| (root(&x), x))
        .collect())
}
pub(super) fn active(c: &Connection, id: i64) -> ApiResult<Value> {
    let source = latest(c)?
        .into_values()
        .find(|s| s["id"] == id && s["active"] == true)
        .ok_or_else(changed)?;
    if let Some(pid) = source["referrer_id"].as_i64() {
        let p = record(c, "patients", pid)?;
        if p["status"] != "active" || p["name"] != source["name"] {
            return Err(changed());
        }
    }
    if let Some(site) = source["site_id"].as_i64()
        && record(c, "office_sites", site)?["active"] != true
    {
        return Err(changed());
    }
    Ok(source)
}
fn details(c: &Connection, d: &Value, old: Option<&Value>) -> ApiResult<Value> {
    object(
        d,
        &[
            "kind",
            "name",
            "organization",
            "specialty",
            "phone",
            "email",
            "address",
            "referrer_id",
            "site_id",
        ],
    )?;
    if !matches!(
        d["kind"].as_str(),
        Some("doctor" | "patient" | "campaign" | "community" | "other")
    ) {
        return Err(bad("Choose a referral source type."));
    }
    if old.is_some_and(|s| s["kind"] != d["kind"] || s["referrer_id"] != d["referrer_id"]) {
        return Err(bad(
            "Create a separate source for a different type or referring patient.",
        ));
    }
    let name = compact(d, "name", true, 200)?;
    let is_patient = d["kind"] == "patient";
    if !d["site_id"].is_null()
        && record(c, "office_sites", integer(d, "site_id")?)?["active"] != true
    {
        return Err(conflict("Select an active office."));
    }
    if is_patient {
        let p = record(c, "patients", integer(d, "referrer_id")?)?;
        if p["status"] != "active" || p["name"] != name {
            return Err(changed());
        }
    } else if !d["referrer_id"].is_null() {
        return Err(bad("Only a referring patient may link a patient chart."));
    }
    let mut data =
        json!({"kind":d["kind"],"name":name,"referrer_id":d["referrer_id"],"site_id":d["site_id"]});
    for (field, len) in [
        ("organization", 200),
        ("specialty", 100),
        ("phone", 80),
        ("email", 254),
        ("address", 400),
    ] {
        let s = compact(d, field, d["kind"] == "doctor" && field == "specialty", len)?;
        if is_patient && !s.is_empty() {
            return Err(bad(
                "Use the referring patient’s chart for contact details.",
            ));
        }
        if field == "email"
            && !s.is_empty()
            && (s.contains(char::is_whitespace)
                || !s
                    .split_once('@')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !b.contains('@')))
        {
            return Err(bad("Check the email address."));
        }
        data[field] = json!(s);
    }
    Ok(data)
}
fn duplicate(a: &Value, b: &Value) -> bool {
    if a["kind"] != b["kind"] {
        return false;
    }
    if a["kind"] == "patient" {
        return a["referrer_id"] == b["referrer_id"];
    }
    ["name", "organization", "specialty"].iter().all(|k| {
        normalized(a[*k].as_str().unwrap_or_default())
            == normalized(b[*k].as_str().unwrap_or_default())
    }) && a["site_id"] == b["site_id"]
}
async fn directory(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "last_id",
            "active",
            "details",
            "reason",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = signed_attempt(&tx, SOURCE, &v)?;
    if let Some(old) = replay {
        return Ok(Json(old));
    }
    let rows = latest(&tx)?;
    let last = if v["last_id"].is_null() {
        None
    } else {
        let id = integer(&v, "last_id")?;
        Some(rows.values().find(|x| x["id"] == id).ok_or_else(changed)?)
    };
    let enabled = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose an active or archived source."))?;
    let mut data = if enabled {
        details(&tx, &v["details"], last)?
    } else {
        if !v["details"].is_null() {
            return Err(bad(
                "Archive the last reviewed source version without edits.",
            ));
        }
        let old = last.filter(|x| x["active"] == true).ok_or_else(changed)?;
        let mut copy = old.clone();
        copy.as_object_mut().unwrap().retain(|k, _| {
            matches!(
                k.as_str(),
                "name"
                    | "kind"
                    | "organization"
                    | "specialty"
                    | "phone"
                    | "address"
                    | "email"
                    | "referrer_id"
                    | "site_id"
            )
        });
        copy
    };
    if rows
        .values()
        .any(|r| r["id"] != v["last_id"] && duplicate(r, &data))
    {
        return Err(conflict(
            "This source already exists. Check archived entries and restore the original when needed.",
        ));
    }
    data["source_id"] = json!(last.map(root));
    data["supersedes"] = v["last_id"].clone();
    data["active"] = json!(enabled);
    data["version"] = json!(last.and_then(|x| x["version"].as_i64()).unwrap_or(0) + 1);
    data["reason"] = json!(compact(&v, "reason", last.is_some(), 500)?);
    data["request_id"] = v["request_id"].clone();
    data["fingerprint"] = json!(fingerprint);
    let result = create(&tx, SOURCE, data)?;
    tx.commit()?;
    Ok(Json(result))
}

/// An optional link freezes exactly the reviewed doctor, name and phone.
/// The clinician still specifies specialty, clinical indication and due date.
pub(super) fn clinical(c: &Connection, v: &Value) -> ApiResult<Value> {
    if v["source_version_id"].is_null() {
        return Ok(Value::Null);
    }
    let r = active(c, integer(v, "source_version_id")?)?;
    if r["kind"] != "doctor" {
        return Err(bad("Choose a professional referral contact."));
    }
    if r["name"] != text(v, "contact")? || r["phone"] != optional(v, "phone")? {
        return Err(changed());
    }
    Ok(
        json!({"source_id":root(&r),"version_id":r["id"],"organization":r["organization"],"address":r["address"]}),
    )
}
pub(super) fn assignments(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, LINK)?
        .into_iter()
        .map(|r| Ok((integer(&r, "patient_id")?, r)))
        .collect()
}
pub(super) fn link(c: &Connection, pid: i64, v: &Value, fingerprint: &str) -> ApiResult<Value> {
    let p = record(c, "patients", pid)?;
    if v["patient_name"] != p["name"] {
        return Err(changed());
    }
    let last = assignments(c)?.remove(&pid);
    if last.as_ref().map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(changed());
    }
    let mut data = json!({"patient_id":pid,"patient_name":p["name"],"supersedes":v["last_id"],
        "note":compact(v,"note",last.is_some(),500)?,"request_id":v["request_id"],"fingerprint":fingerprint});
    if v["source_version_id"].is_null() {
        if !v["referred_on"].is_null() || last.as_ref().is_none_or(|r| r["status"] != "active") {
            return Err(bad("Choose the current source to remove."));
        }
        data["status"] = json!("removed");
    } else {
        if !matches!(p["status"].as_str(), Some("active" | "prospective")) {
            return Err(conflict("Choose an active or prospective patient."));
        }
        let source = active(c, integer(v, "source_version_id")?)?;
        if source["referrer_id"] == pid {
            return Err(bad("A patient cannot be their own referral source."));
        }
        let day = past_day(v, "referred_on")?;
        if last.as_ref().is_some_and(|r| {
            r["source_id"] == root(&source) && r["referred_on"] == v["referred_on"]
        }) {
            return Err(conflict(
                "This source and referral date are already on file.",
            ));
        }
        data["status"] = json!("active");
        data["source_id"] = json!(root(&source));
        data["source_version_id"] = source["id"].clone();
        data["referred_on"] = json!(day);
    }
    create(c, LINK, data)
}
async fn attribute(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "patient_name",
            "source_version_id",
            "last_id",
            "referred_on",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, old) = signed_attempt(&tx, LINK, &v)?;
    if let Some(row) = old {
        return Ok(Json(row));
    }
    let row = link(&tx, integer(&v, "patient_id")?, &v, &fingerprint)?;
    tx.commit()?;
    Ok(Json(row))
}
async fn acknowledge(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "link_id",
            "last_id",
            "outcome",
            "day",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    if !matches!(
        v["outcome"].as_str(),
        Some("call" | "card" | "email" | "in_person" | "declined" | "reopen")
    ) {
        return Err(bad("Choose an acknowledgment outcome."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, old) = signed_attempt(&tx, THANKS, &v)?;
    if let Some(row) = old {
        return Ok(Json(row));
    }
    let pid = integer(&v, "patient_id")?;
    let link = assignments(&tx)?
        .remove(&pid)
        .filter(|l| l["id"] == v["link_id"] && l["status"] == "active")
        .ok_or_else(changed)?;
    let prev = list(&tx, THANKS)?
        .into_iter()
        .rev()
        .find(|x| x["link_id"] == link["id"]);
    let reopening = v["outcome"] == "reopen";
    if prev.as_ref().map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["last_id"]
        || prev.as_ref().is_some_and(|x| x["outcome"] != "reopen") != reopening
    {
        return Err(conflict(
            "Review the latest acknowledgment before continuing.",
        ));
    }
    let day = past_day(&v, "day")?;
    if day < date(&link, "referred_on")? {
        return Err(bad("The acknowledgment predates the referral."));
    }
    let r = create(
        &tx,
        THANKS,
        json!({"patient_id":pid,"link_id":link["id"],"source_id":link["source_id"],"supersedes":v["last_id"],
     "day":day,"outcome":v["outcome"],"note":compact(&v,"note",true,500)?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(r))
}
