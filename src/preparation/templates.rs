//! Current versions of additional preparation steps, selected from the
//! appointment's visit type. Earlier reviews keep their exact wording.
use super::*;
use std::collections::BTreeMap;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/preparation/rule", post(publish))
        .route(
            "/visit-checklists.js",
            asset(
                "text/javascript",
                include_str!("../../static/visit-checklists.js"),
            ),
        )
}

fn root(r: &Value) -> ApiResult<i64> {
    r["root_id"].as_i64().map_or_else(|| integer(r, "id"), Ok)
}
pub(super) fn current(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut latest = BTreeMap::new();
    for r in list(c, RULE)? {
        latest.insert(root(&r)?, r);
    }
    Ok(latest)
}
fn line<'a>(v: &'a Value, k: &str, max: usize) -> ApiResult<&'a str> {
    let s = text(v, k)?;
    if s.chars().count() > max || s.contains(['\r', '\n']) {
        return Err(bad("Enter one short line per field."));
    }
    Ok(s)
}
fn previous<'a>(v: &Value, versions: &'a BTreeMap<i64, Value>) -> ApiResult<Option<&'a Value>> {
    if v["root_id"].is_null() && v["previous_id"].is_null() {
        return Ok(None);
    }
    let id = integer(v, "root_id")?;
    let earlier = versions
        .get(&id)
        .filter(|e| e["id"] == v["previous_id"])
        .ok_or_else(|| conflict("The checklist changed. Refresh and review its latest wording."))?;
    Ok(Some(earlier))
}
fn definition(
    c: &Connection,
    v: &Value,
    versions: &BTreeMap<i64, Value>,
    old: Option<&Value>,
) -> ApiResult<Value> {
    let action = text(v, "action")?;
    if action == "retire" {
        object(
            v,
            &[
                "root_id",
                "previous_id",
                "action",
                "reason",
                "request_id",
                "confirm",
            ],
        )?;
        let e = old
            .filter(|e| e["status"] == "active")
            .ok_or_else(|| conflict("Select an active checklist item."))?;
        let _ = line(v, "reason", 240)?;
        let mut copy = e["definition"].clone();
        copy["retired"] = json!(true);
        return Ok(copy);
    }
    if action != "publish" {
        return Err(bad("Choose publish or retire."));
    }
    object(
        v,
        &[
            "root_id",
            "previous_id",
            "action",
            "label",
            "instruction",
            "area",
            "visit_type_id",
            "type_revision",
            "lead_days",
            "request_id",
            "confirm",
        ],
    )?;
    let label = line(v, "label", 72)?;
    let detail = line(v, "instruction", 360)?;
    let lead = integer(v, "lead_days")?;
    if !(0..=90).contains(&lead) {
        return Err(bad("Allow between 0 and 90 calendar days."));
    }
    choice(v, "area", &["desk", "care", "coverage", "account"])?;
    if old.is_some_and(|e| {
        e["definition"]["area"] != v["area"]
            || e["definition"]["visit_type_id"] != v["visit_type_id"]
    }) {
        return Err(bad(
            "To change team or visit type, retire this item and create a new one.",
        ));
    }
    let selected = if v["visit_type_id"].is_null() {
        if !v["type_revision"].is_null() {
            return Err(bad("Select a visit type."));
        }
        Value::Null
    } else {
        let kind = record(c, "visit_types", integer(v, "visit_type_id")?)?;
        if kind["active"] != true || v["type_revision"] != kind["revision"] {
            return Err(conflict("Review the current visit type."));
        }
        kind
    };
    let mut applied_count = 0;
    for item in versions
        .values()
        .filter(|e| e["status"] == "active" && e["id"] != v["previous_id"])
    {
        let earlier = &item["definition"];
        let same_type = earlier["visit_type_id"] == v["visit_type_id"];
        if same_type {
            applied_count += 1;
        }
        if (same_type || earlier["visit_type_id"].is_null() || v["visit_type_id"].is_null())
            && earlier["area"] == v["area"]
            && text(earlier, "label")?.to_lowercase() == label.to_lowercase()
        {
            return Err(conflict(
                "That team already has a step with the same title for these visits.",
            ));
        }
    }
    if applied_count >= 24 {
        return Err(bad(
            "Retire a step first. A checklist can contain up to 24 active custom items.",
        ));
    }
    let def = json!({"area":v["area"],"label":label,"instruction":detail,"lead_days":lead,"visit_type_id":selected["id"],"visit_type":selected["name"],"type_revision":selected["revision"]});
    if old.is_some_and(|r| r["definition"] == def && r["status"] == "active") {
        return Err(bad("Change the checklist item before publishing."));
    }
    Ok(def)
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, RULE, &v)?;
    if let Some(e) = replay {
        return Ok(Json(e));
    }
    let versions = current(&tx)?;
    let old = previous(&v, &versions)?;
    let def = definition(&tx, &v, &versions, old)?;
    let status = if v["action"] == "retire" {
        "retired"
    } else {
        "active"
    };
    let version = old.and_then(|e| e["version"].as_i64()).unwrap_or(0) + 1;
    let saved = create(
        &tx,
        RULE,
        json!({"root_id":v["root_id"],"previous_id":v["previous_id"],"status":status,"version":version,
    "definition":def,"reason":optional(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(super) fn area(s: &Value) -> ApiResult<&'static str> {
    match text(s, "area")? {
        "desk" => Ok("desk"),
        "care" => Ok("care"),
        "account" => Ok("account"),
        "coverage" => Ok("coverage"),
        _ => Err(bad("Unknown preparation area.")),
    }
}
