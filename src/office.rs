//! Shared office directory, room assignments and practice identity.
//! Operating locations are distinct from pricing clinics. The latter continue
//! to be managed in the fee schedule workflow and are never silently changed.
use super::*;
use workflow::{check_revision, object, optional};
mod homes;
mod links;
pub(crate) mod picker;
pub(crate) use homes::MOVE;
mod setup;
pub(super) const SETUP: &str = "practice_setups";
pub(super) use links::{home_tag, placement, public_site, tag, tag_ledger, visit_site};

pub(super) const GLOBAL: &[&str] = &[
    scheduling::closures::CLOSURES,
    scheduling::closures::RELEASES,
    scheduling::travel::RULE,
    MOVE,
    "office_profiles",
    "office_sites",
    "room_placements",
    "visit_types",
];
pub(super) const RECORDS: &[&str] = &[
    scheduling::closures::CLOSURES,
    scheduling::closures::RELEASES,
    scheduling::travel::RULE,
    MOVE,
    "office_profiles",
    "office_sites",
    "room_placements",
    "visit_types",
    "patient_sites",
];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(setup::routes())
        .merge(homes::routes())
        .merge(picker::routes())
        .route(
            "/office.js",
            asset("text/javascript", include_str!("../static/office.js")),
        )
        .route(
            "/office.css",
            asset("text/css", include_str!("../static/office.css")),
        )
        .route("/api/office/profile", post(profile))
        .route("/api/office/sites", post(site))
        .route("/api/office/rooms", post(links::room))
        .route("/api/office/home", post(links::home))
        .route("/api/office/types", post(visit_type))
        .route("/api/office/catalog", post(adopt_catalog))
}
fn short<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    let s = text(v, k)?;
    if s.len() > 140 || s.chars().any(char::is_control) {
        return Err(bad(&format!("Use a short, single line for {k}")));
    }
    Ok(s)
}
pub(crate) fn contact(v: &Value) -> ApiResult<Value> {
    let mut fields = json!({"name":short(v,"name")?});
    for field in ["phone", "address", "email", "directions", "hours"] {
        let raw = optional(v, field)?;
        if raw.len() > 600 {
            return Err(bad("Office contact fields must be at most 600 bytes"));
        }
        fields[field] = json!(raw);
    }
    Ok(fields)
}
fn latest(last: Option<&Value>, v: &Value) -> ApiResult<()> {
    if last.map(|r| &r["id"]).unwrap_or(&Value::Null) != &v["last_id"] {
        return Err(conflict(
            "These settings changed. Refresh and check the current selection.",
        ));
    }
    Ok(())
}
async fn profile(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let out = save_profile(&tx, v)?;
    tx.commit()?;
    Ok(out)
}
pub(super) fn save_profile(tx: &Connection, v: Value) -> Created {
    object(
        &v,
        &[
            "last_id",
            "name",
            "phone",
            "email",
            "address",
            "directions",
            "hours",
            "footer",
            "show_letterhead",
            "primary_site_id",
        ],
    )?;
    let mut data = contact(&v)?;
    let footer = optional(&v, "footer")?;
    if footer.len() > 600 || !v["show_letterhead"].is_boolean() {
        return Err(bad(
            "Review print preferences and keep the footer under 600 bytes",
        ));
    }
    let prior = list(tx, "office_profiles")?;
    latest(prior.last(), &v)?;
    if !v["primary_site_id"].is_null() {
        active_site(tx, integer(&v, "primary_site_id")?)?;
    }
    data["footer"] = json!(footer);
    data["show_letterhead"] = v["show_letterhead"].clone();
    data["primary_site_id"] = v["primary_site_id"].clone();
    data["previous_id"] = v["last_id"].clone();
    let out = workflow::create(tx, "office_profiles", data)?;
    Ok((StatusCode::CREATED, Json(out)))
}
pub(super) fn portal_contact(c: &Connection) -> ApiResult<Value> {
    let Some(v) = list(c, "office_profiles")?.pop() else {
        return Ok(Value::Null);
    };
    contact(&v)
}
fn active_site(c: &Connection, id: i64) -> ApiResult<Value> {
    let s = record(c, "office_sites", id)?;
    if s["active"] != true {
        return Err(conflict("Choose an active practice location"));
    }
    Ok(s)
}
fn catalog(c: &Connection, k: &str, v: &Value, mut changes: Value) -> Created {
    let name = short(v, "name")?;
    let enabled = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose active or inactive"))?;
    if list(c, k)?.iter().any(|s| {
        s["id"] != v["id"]
            && s["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
    }) {
        return Err(conflict("This name is already in use"));
    }
    changes["name"] = json!(name);
    changes["active"] = json!(enabled);
    if v.get("id").is_none() {
        if !enabled || v.get("revision").is_some() {
            return Err(bad("Create a new active record"));
        }
        changes["events"] = json!([]);
        return Ok((StatusCode::CREATED, Json(workflow::create(c, k, changes)?)));
    }
    let id = integer(v, "id")?;
    let mut existing = record(c, k, id)?;
    check_revision(&existing, v)?;
    let mut prior = json!({});
    for (key, value) in changes.as_object().unwrap() {
        if existing[key] != *value {
            prior[key] = existing[key].clone();
            existing[key] = value.clone();
        }
    }
    if prior == json!({}) {
        return Err(bad("No changes to save"));
    }
    workflow::transition(
        c,
        k,
        &mut existing,
        json!({"status":if enabled{"active"}else{"inactive"},"prior":prior}),
    )?;
    Ok((StatusCode::OK, Json(existing)))
}
async fn site(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let out = save_site(&tx, v)?;
    tx.commit()?;
    Ok(out)
}
pub(super) fn save_site(tx: &Connection, v: Value) -> Created {
    object(
        &v,
        &[
            "id",
            "revision",
            "name",
            "phone",
            "email",
            "address",
            "hours",
            "directions",
            "active",
            "code",
        ],
    )?;
    let mut data = contact(&v)?;
    let code = short(&v, "code")?.to_ascii_uppercase();
    if code.len() > 16 || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(bad(
            "Use a short location code with letters, digits and dashes",
        ));
    }
    if list(tx, "office_sites")?
        .iter()
        .any(|s| s["id"] != v["id"] && s["code"] == code)
    {
        return Err(conflict("This location code is in use"));
    }
    if let Some(site_id) = v["id"].as_i64() {
        if record(tx, "office_sites", site_id)?["code"] != code {
            return Err(bad("Location codes cannot change"));
        }
        if v["active"] == false {
            links::can_close(tx, site_id)?;
        }
    }
    data["code"] = json!(code);
    let out = catalog(tx, "office_sites", &v, data)?;
    Ok(out)
}
async fn visit_type(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let out = save_visit_type(&tx, v)?;
    tx.commit()?;
    Ok(out)
}
pub(super) fn save_visit_type(tx: &Connection, v: Value) -> Created {
    object(
        &v,
        &[
            "id", "revision", "name", "reason", "minutes", "color", "provider", "room", "priority",
            "active",
        ],
    )?;
    let minutes = integer(&v, "minutes")?;
    if !(5..=720).contains(&minutes) || minutes % 5 != 0 {
        return Err(bad("Use 5-minute increments between 5 and 720 minutes"));
    }
    choice(&v, "priority", &["normal", "asap"])?;
    choice(
        &v,
        "color",
        &["teal", "blue", "gold", "rose", "violet", "slate"],
    )?;
    for (field, kind) in [("provider", "providers"), ("room", "operatories")] {
        let label = optional(&v, field)?;
        let choices = list(tx, kind)?;
        if v["active"] == true
            && !label.is_empty()
            && !choices.is_empty()
            && !choices
                .iter()
                .any(|s| s["active"] == true && s["name"] == label)
        {
            return Err(bad("Select a current room or provider from the catalog"));
        }
    }
    let out = catalog(
        tx,
        "visit_types",
        &v,
        json!({"minutes":minutes,"reason":short(&v,"reason")?,"priority":text(&v,"priority")?,
        "color":text(&v,"color")?,"provider":optional(&v,"provider")?,"room":optional(&v,"room")?}),
    )?;
    Ok(out)
}
/// Preserve existing names, including providers on planned work. Once a
/// directory has entries, bookings are limited to valid active resources.
async fn adopt_catalog(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(&v, &["providers", "rooms", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Review the current rooms and provider names"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut visits = vec![];
    for kind in [
        "appointments",
        "appointment_queue",
        "procedures",
        "ledger",
        "schedules",
        "recurring_schedules",
        "visit_types",
    ] {
        visits.extend(list(&tx, kind)?);
    }
    let mut rows = json!({});
    for (kind, key, fields) in [
        (
            "providers",
            "providers",
            vec!["provider", "secondary_provider"],
        ),
        ("operatories", "rooms", vec!["operatory", "room"]),
    ] {
        let current = list(&tx, kind)?;
        let mut expected = std::collections::BTreeSet::new();
        for a in &visits {
            for field in &fields {
                if let Some(name) = a[*field].as_str().filter(|s| !s.is_empty())
                    && !current.iter().any(|r| r["name"] == name)
                {
                    expected.insert(name);
                }
            }
        }
        let chosen = v[key]
            .as_array()
            .ok_or_else(|| bad("Select the catalog labels to import"))?;
        if chosen.len() != expected.len()
            || chosen
                .iter()
                .any(|s| s.as_str().is_none_or(|s| !expected.remove(s)))
        {
            return Err(conflict(
                "The schedule changed. Reload before adding the catalog.",
            ));
        }
        let mut added = vec![];
        for label in chosen {
            let name = label.as_str().unwrap();
            let mut item = json!({"name":name,"active":true});
            if kind == "providers" {
                item["abbreviation"] = json!(
                    name.split_whitespace()
                        .filter_map(|s| s.chars().next())
                        .take(5)
                        .collect::<String>()
                )
            }
            added.push(insert(&tx, kind, item)?);
        }
        rows[key] = json!(added);
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(rows)))
}
/// Copy the catalog label and palette at selection time. A later rename cannot
/// rewrite the way an existing visit was categorized when booked.
pub(super) fn apply_visit_type(
    c: &Connection,
    v: &mut Value,
    prior: Option<&Value>,
) -> ApiResult<()> {
    let old = prior.unwrap_or(&Value::Null);
    let revision = v
        .as_object_mut()
        .ok_or_else(|| bad("Expected an appointment"))?
        .remove("expected_visit_type_revision");
    if v.get("visit_type").is_some() && v["visit_type"] != old["visit_type"] {
        return Err(bad("Choose a visit type from the catalog"));
    }
    if v["visit_type_id"] == old["visit_type_id"] {
        return Ok(());
    }
    if v["visit_type_id"].is_null() {
        v.as_object_mut().unwrap().remove("visit_type");
        return Ok(());
    }
    let selected = record(c, "visit_types", integer(v, "visit_type_id")?)?;
    if revision
        .as_ref()
        .is_some_and(|expected| selected["revision"] != *expected)
    {
        return Err(conflict(
            "The selected visit type changed. Refresh the schedule and review the defaults.",
        ));
    }
    if selected["active"] != true {
        return Err(conflict("This appointment type has been archived"));
    }
    v["visit_type"] = json!({"id":selected["id"],"name":selected["name"],"revision":selected["revision"],"color":selected["color"]});
    Ok(())
}
