//! Administrative tracking of fictional instrument packs. These records
//! transcribe staff observations and never operate or evaluate a device.
use super::*;
use chrono::TimeZone;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, optional, signed_attempt};
mod directory;
mod labels;
pub(crate) mod trace;
pub(crate) mod visits;
use directory::Directory;
const LOAD: &str = "instrument_loads";
const DECISION: &str = "instrument_decisions";
pub(super) const GLOBAL: &[&str] = &[
    directory::ENTRY,
    LOAD,
    DECISION,
    labels::SHEET,
    trace::STEP,
    trace::CLOSE,
];
pub(super) const RECORDS: &[&str] = &[
    directory::ENTRY,
    LOAD,
    DECISION,
    labels::SHEET,
    visits::ACTION,
    visits::EVENT,
    trace::STEP,
    trace::CLOSE,
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(directory::routes())
        .merge(labels::routes())
        .merge(visits::routes())
        .merge(trace::routes())
        .route(
            "/instruments.js",
            asset("text/javascript", include_str!("../static/instruments.js")),
        )
        .route(
            "/instruments.css",
            asset("text/css", include_str!("../static/instruments.css")),
        )
        .route("/api/instruments/load", post(save_load))
        .route("/api/instruments/decision", post(decide))
}
fn identifier(s: &str) -> ApiResult<String> {
    let s = s.trim();
    if !(1..=32).contains(&s.len())
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        || !s.as_bytes()[0].is_ascii_alphanumeric()
    {
        return Err(bad(
            "Use 1–32 letters, digits, dots, dashes or underscores, starting with a letter or digit.",
        ));
    }
    Ok(s.to_ascii_uppercase())
}
fn line<'a>(v: &'a Value, k: &str, max: usize) -> ApiResult<&'a str> {
    let s = text(v, k)?;
    if s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(bad("Use a short single-line entry."));
    }
    Ok(s)
}
fn when(v: &Value, k: &str) -> ApiResult<chrono::DateTime<Local>> {
    let dt = timestamp(v, k)?;
    let at = Local
        .from_local_datetime(&dt)
        .single()
        .ok_or_else(|| bad("Choose an unambiguous local time."))?;
    if v[k] != dt.format("%Y-%m-%dT%H:%M").to_string() || at > Local::now() {
        return Err(bad("Enter a past local time to the minute."));
    }
    Ok(at)
}
fn unit_codes(r: &Value, qty: usize) -> ApiResult<Vec<String>> {
    let codes = r["codes"]
        .as_array()
        .ok_or_else(|| bad("List the external codes or leave the list empty."))?;
    if codes.is_empty() {
        return Ok((0..qty)
            .map(|_| format!("PK-{:016X}", rand::random::<u64>()))
            .collect());
    }
    if codes.len() != qty {
        return Err(bad(
            "Supply one distinct label code per pack or let Enamel assign every code in this row.",
        ));
    }
    codes
        .iter()
        .map(|v| identifier(v.as_str().unwrap_or_default()))
        .collect()
}
fn contents(
    catalog: &Directory,
    existing: &[Value],
    v: &Value,
    day: NaiveDate,
    test: bool,
) -> ApiResult<Vec<Value>> {
    let mut seen = existing
        .iter()
        .flat_map(|r| r["packs"].as_array().into_iter().flatten())
        .filter_map(|p| p["code"].as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>();
    let items = v["packs"]
        .as_array()
        .ok_or_else(|| bad("List the packs belonging to this load."))?;
    if test != items.is_empty() || items.len() > 60 {
        return Err(bad(
            "Record 1–60 packs for an instrument cycle. A test entry has no packs.",
        ));
    }
    let mut packs = vec![];
    for item in items {
        object(item, &["pack_id", "quantity", "codes", "expires"])?;
        let pack = catalog.pack(integer(item, "pack_id")?)?;
        let qty = integer(item, "quantity")?;
        if !(1..=60).contains(&qty) || packs.len() + qty as usize > 60 {
            return Err(bad(
                "Use whole quantities and no more than 60 packs per load.",
            ));
        }
        let expires = optional(item, "expires")?;
        if !expires.is_empty() && canonical_day(expires)? < day {
            return Err(bad("An expiry cannot be earlier than the recorded load."));
        }
        for code in unit_codes(item, qty as usize)? {
            if !seen.insert(code.clone()) {
                return Err(conflict(
                    "This pack label already appears on a load. Each label can be recorded just once.",
                ));
            }
            packs.push(json!({"code":code,"pack_id":pack["id"],"type_code":pack["details"]["code"],"name":pack["details"]["name"],"expires":expires}));
        }
    }
    Ok(packs)
}
async fn save_load(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "device_id",
            "program_id",
            "reference",
            "ran_at",
            "operator",
            "note",
            "packs",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, LOAD, &v)?;
    if let Some(saved) = old {
        return Ok(Json(saved));
    }
    let directory = Directory::load(&tx)?;
    let device = directory.current(integer(&v, "device_id")?, "device")?;
    let program = directory.current(integer(&v, "program_id")?, "program")?;
    let office = directory::site(&tx, &device["details"])?;
    let reference = identifier(text(&v, "reference")?)?;
    let ran = when(&v, "ran_at")?;
    let machine = directory::key(device);
    let previous = list(&tx, LOAD)?;
    if previous
        .iter()
        .any(|l| l["machine"] == machine && l["reference"] == reference)
    {
        return Err(conflict(
            "This machine already has a load with that reference.",
        ));
    }
    let test = program["details"]["test"] == true;
    let packs = contents(&directory, &previous, &v, ran.date_naive(), test)?;
    let result = create(
        &tx,
        LOAD,
        json!({
            "reference":reference,"device_id":device["id"],"machine":machine,"site":office,
            "program_id":program["id"],"test":test,"ran_at":v["ran_at"],"ran_instant":ran,
            "operator":line(&v,"operator",100)?,"note":optional(&v,"note")?,"packs":packs,
            "request_id":v["request_id"],"fingerprint":fp
        }),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
fn latest(c: &Connection, id: i64) -> ApiResult<Value> {
    Ok(list(c, DECISION)?
        .into_iter()
        .rev()
        .find(|r| r["load_id"] == id)
        .unwrap_or(json!({"status":"pending"})))
}
async fn decide(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "load_id",
            "previous_id",
            "status",
            "reference",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, DECISION, &v)?;
    if let Some(r) = old {
        return Ok(Json(r));
    }
    let id = integer(&v, "load_id")?;
    let load = record(&tx, LOAD, id)?;
    let prev = latest(&tx, id)?;
    if v["previous_id"] != prev["id"] {
        return Err(conflict(
            "This load changed. Refresh and check the latest record.",
        ));
    }
    let status = text(&v, "status")?;
    let allowed = match text(&prev, "status")? {
        "pending" | "held" => {
            matches!(status, "failed" | "voided")
                || (status == "held" && prev["status"] == "pending")
                || status
                    == if load["test"] == true {
                        "passed"
                    } else {
                        "released"
                    }
        }
        "released" | "passed" => matches!(status, "held" | "failed"),
        _ => false,
    };
    if !allowed {
        return Err(conflict("Choose an available outcome for this load."));
    }
    if (status == "voided" || prev["status"] == "held" && matches!(status, "passed" | "released"))
        && auth::current_actor().is_none_or(|a| a.role != "admin")
    {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only an administrator may void a load or remove a hold.".into(),
        ));
    }
    if status == "voided"
        && list(&tx, DECISION)?.iter().any(|d| {
            d["load_id"] == id && matches!(d["status"].as_str(), Some("released" | "passed"))
        })
    {
        return Err(conflict(
            "Keep the history of a previously released load. Use a hold or record a failure.",
        ));
    }
    if prev["status"] == "held" && matches!(status, "released" | "voided") {
        trace::check_release(&tx, &load)?;
    }
    let event = create(
        &tx,
        DECISION,
        json!({
           "load_id":id,"previous_id":v["previous_id"],"status":status,"reference":line(&v,"reference",120)?,"note":text(&v,"note")?,
           "request_id":v["request_id"],"fingerprint":fp
        }),
    )?;
    tx.commit()?;
    Ok(Json(event))
}
