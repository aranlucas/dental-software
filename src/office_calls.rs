//! Shared staff signals use office and room names, never a patient, visit
//! identifier or custom clinical message. Each response checks the version
//! staff actually saw. Calls are separate from attendance.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, optional};
pub(crate) const PRIVATE: &[&str] = &[PRESET, CALL];
const PRESET: &str = "office_call_presets";
const CALL: &str = "office_calls";
const EXPIRY: i64 = 60 * 60;
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/office-calls.js",
            asset("text/javascript", include_str!("../static/office-calls.js")),
        )
        .route(
            "/office-calls.css",
            asset("text/css", include_str!("../static/office-calls.css")),
        )
        .route("/api/office-calls/signal", get(signal))
        .route("/api/office-calls/board", get(board))
        .route("/api/office-calls/preset", post(preset))
        .route("/api/office-calls/request", post(request_call))
        .route("/api/office-calls/respond", post(respond))
}
fn actor() -> ApiResult<auth::Actor> {
    auth::current_actor()
        .filter(|a| {
            matches!(
                a.role.as_str(),
                "admin" | "receptionist" | "clinician" | "billing"
            )
        })
        .ok_or_else(|| {
            ApiError(
                StatusCode::FORBIDDEN,
                "Use an active office account.".into(),
            )
        })
}
fn defaults() -> Vec<Value> {
    [("ready","Ready for provider","clinician","teal"),("assist","Assistant requested","clinician","blue"),("desk","Front desk requested","receptionist","gold"),("reset","Room ready","all","teal"),("phone","Phone call","all","blue")].iter().map(|(key,label,audience,color)|json!({"key":key,"id":0,"label":label,"audience":audience,"color":color,"active":true})).collect()
}
fn catalog(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut items = defaults();
    for entry in list(c, PRESET)? {
        if let Some(old) = items.iter_mut().find(|p| p["key"] == entry["key"]) {
            *old = entry;
        } else {
            items.push(entry)
        }
    }
    Ok(items)
}
fn role(v: &Value) -> ApiResult<&str> {
    let r = text(v, "audience")?;
    if !matches!(
        r,
        "all" | "clinician" | "receptionist" | "billing" | "admin"
    ) {
        return Err(bad("Choose a staff group."));
    }
    Ok(r)
}
async fn preset(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "key",
            "previous_id",
            "label",
            "color",
            "audience",
            "active",
            "request_id",
            "confirm",
        ],
    )?;
    let label = text(&v, "label")?;
    if label.chars().count() > 36 || label.chars().any(char::is_control) {
        return Err(bad(
            "Use a shared, single-line button name up to 36 characters.",
        ));
    }
    let who = role(&v)?;
    let color = text(&v, "color")?;
    if !matches!(color, "teal" | "blue" | "gold" | "plum") {
        return Err(bad("Choose a button color."));
    }
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether this button is available."))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, PRESET, &v)?;
    if let Some(p) = prior {
        return Ok((StatusCode::OK, Json(p)));
    }
    let items = catalog(&tx)?;
    let key = optional(&v, "key")?;
    let key = if key.is_empty() {
        if !v["previous_id"].is_null() || !active {
            return Err(bad("Start with a new active button."));
        }
        format!("button-{}", items.len() + 1)
    } else {
        if !items
            .iter()
            .any(|r| r["key"] == key && r["id"] == v["previous_id"])
        {
            return Err(conflict("This button changed. Refresh before saving."));
        }
        key.to_owned()
    };
    if active {
        let existing = items
            .iter()
            .filter(|x| x["key"] != key && x["active"] == true)
            .collect::<Vec<_>>();
        if existing.len() >= 24 {
            return Err(bad("Keep up to 24 active call buttons."));
        }
        if existing.iter().any(|x| {
            x["label"]
                .as_str()
                .is_some_and(|s| s.to_lowercase() == label.to_lowercase())
        }) {
            return Err(conflict("Choose a distinct button name."));
        }
    }
    let row = create(
        &tx,
        PRESET,
        json!({"key":key,"previous_id":v["previous_id"],"label":label,"color":color,"audience":who,"active":active,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(row)))
}
fn stations(c: &Connection) -> ApiResult<Vec<Value>> {
    let today = Local::now().date_naive();
    let sites = list(c, "office_sites")?
        .into_iter()
        .map(|s| Ok((integer(&s, "id")?, s)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let placements = list(c, "room_placements")?;
    let mut rooms = BTreeSet::new();
    for r in list(c, "operatories")? {
        if r["active"] != false {
            rooms.insert(text(&r, "name")?.to_owned());
        }
    }
    if rooms.is_empty() {
        for a in list(c, "appointments")? {
            if active(&a) {
                rooms.insert(text(&a, "operatory")?.to_owned());
            }
        }
    }
    let mut options = vec![json!({"kind":"desk","label":"Front desk","site":null})];
    for s in sites.values().filter(|s| s["active"] == true) {
        options.push(
            json!({"kind":"desk","label":"Front desk","site":{"id":s["id"],"name":s["name"]}}),
        );
    }
    for room in rooms {
        let site = office::placement(&placements, &room, today)?
            .and_then(|x| x["site_id"].as_i64())
            .and_then(|id| sites.get(&id))
            .map(|s| json!({"id":s["id"],"name":s["name"]}));
        options.push(json!({"kind":"room","label":room,"site":site}));
    }
    Ok(options)
}
fn contacts(c: &Connection) -> ApiResult<Vec<Value>> {
    Ok(team::directory(c)?
        .into_iter()
        .filter(|p| p["role"] != "read_only")
        .collect())
}
fn waiting(r: &Value, now: i64) -> bool {
    matches!(r["status"].as_str(), Some("waiting" | "claimed"))
        && r["expires"].as_i64().is_some_and(|e| e > now)
}
fn recipient(a: &auth::Actor, r: &Value) -> bool {
    if r["recorded_by"]["id"] == a.id {
        return false;
    }
    if r["recipient"]["id"].is_i64() {
        return r["recipient"]["id"] == a.id && r["recipient"]["role"] == a.role;
    }
    let audience = &r["audience"];
    *audience == "all" || *audience == a.role || a.role == "admin"
}
fn active_rows(c: &Connection, now: i64) -> ApiResult<Vec<Value>> {
    let mut q=c.prepare_cached("SELECT data FROM records WHERE kind=? AND json_extract(data,'$.expires')>? AND json_extract(data,'$.status') IN ('waiting','claimed') ORDER BY id DESC")?;
    q.query_map(params![CALL, now], |r| r.get::<_, String>(0))?
        .map(|v| serde_json::from_str(&v?).map_err(|_| bad("Invalid office call")))
        .collect()
}
fn project(mut r: Value, a: &auth::Actor, now: i64) -> Value {
    let active = waiting(&r, now);
    let waiting = active && r["status"] == "waiting";
    let owns = r["recorded_by"]["id"] == a.id;
    let helper = r["helper"]["id"] == a.id;
    let controls = owns || a.role == "admin";
    if !active && matches!(r["status"].as_str(), Some("waiting" | "claimed")) {
        r["status"] = json!("expired");
    }
    if let Some(o) = r.as_object_mut() {
        o.remove("fingerprint");
        o.remove("request_id");
    }
    r["can_claim"] = json!(waiting && recipient(a, &r));
    r["can_release"] = json!(active && !waiting && (helper || a.role == "admin"));
    r["can_cancel"] = json!(active && controls);
    r["can_complete"] = json!(active && !waiting && (helper || controls));
    r["sender"] = json!(owns);
    r
}
fn stamp(c: &Connection, now: i64) -> ApiResult<Value> {
    let revision: i64 = c.query_row(
        "SELECT coalesce(sum(revision),0) FROM workspace_changes WHERE kind IN (?,?)",
        params![CALL, PRESET],
        |r| r.get(0),
    )?;
    Ok(json!({"revision":revision,"now":now}))
}
#[derive(serde::Deserialize)]
pub(super) struct Revision {
    since: Option<i64>,
}
async fn signal(
    State(db): State<Db>,
    axum::extract::Query(q): axum::extract::Query<Revision>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let a = actor()?;
    let now = Utc::now().timestamp();
    let mut result = stamp(&c, now)?;
    if q.since != result["revision"].as_i64() {
        result["requests"] = json!(
            active_rows(&c, now)?
                .iter()
                .filter(|r| r["status"] == "waiting" && recipient(&a, r))
                .map(|r| json!({"id":r["id"],"expires":r["expires"]}))
                .collect::<Vec<_>>()
        );
    }
    Ok(Json(result))
}
async fn board(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let a = actor()?;
    let now = Utc::now().timestamp();
    let mut q =
        c.prepare_cached("SELECT data FROM records WHERE kind=? ORDER BY id DESC LIMIT 100")?;
    let mut history = vec![];
    for s in q.query_map([CALL], |r| r.get::<_, String>(0))? {
        let r: Value = serde_json::from_str(&s?).map_err(|_| bad("Invalid office call"))?;
        if !waiting(&r, now) {
            history.push(project(r, &a, now))
        }
    }
    let active = active_rows(&c, now)?
        .into_iter()
        .map(|r| project(r, &a, now))
        .collect::<Vec<_>>();
    let presets=catalog(&c)?.into_iter().map(|p|json!({"id":p["id"],"key":p["key"],"label":p["label"],"audience":p["audience"],"color":p["color"],"active":p["active"]})).collect::<Vec<_>>();
    Ok(Json(
        json!({"signal":stamp(&c,now)?,"stations":stations(&c)?,"team":contacts(&c)?,"presets":presets,"can_send":auth::permissions::office_message(&c,&a).is_ok(),"active":active,"history":history}),
    ))
}
async fn request_call(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "preset_key",
            "preset_id",
            "station",
            "recipient",
            "audience",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = actor()?;
    auth::permissions::office_message(&tx, &a)?;
    let (hash, prior) = workflow::signed_attempt(&tx, CALL, &v)?;
    let now = Utc::now().timestamp();
    if let Some(p) = prior {
        return Ok((StatusCode::OK, Json(project(p, &a, now))));
    }
    let station = stations(&tx)?
        .into_iter()
        .find(|s| *s == v["station"])
        .ok_or_else(|| conflict("The selected room changed. Refresh the board."))?;
    let preset = catalog(&tx)?
        .into_iter()
        .find(|p| p["key"] == v["preset_key"] && p["id"] == v["preset_id"] && p["active"] == true)
        .ok_or_else(|| conflict("This call button changed. Choose a current button."))?;
    let target = if v["recipient"].is_null() {
        Value::Null
    } else {
        contacts(&tx)?
            .into_iter()
            .find(|p| *p == v["recipient"] && p["id"] != a.id)
            .ok_or_else(|| conflict("Choose another active staff member."))?
    };
    let audience = if target.is_null() {
        role(&v)?
    } else {
        if !v["audience"].is_null() {
            return Err(bad("Choose one person or one group."));
        }
        "person"
    };
    if active_rows(&tx, now)?.iter().any(|r| {
        r["station"]["kind"] == station["kind"]
            && r["station"]["label"] == station["label"]
            && r["station"]["site"]["id"] == station["site"]["id"]
            && r["preset_key"] == preset["key"]
    }) {
        return Err(conflict(
            "A matching request is already open for this location.",
        ));
    }
    let item = create(
        &tx,
        CALL,
        json!({"station":station,"preset_id":preset["id"],"preset_key":preset["key"],"label":preset["label"],"color":preset["color"],
  "recipient":target,"audience":audience,"status":"waiting","helper":null,"sent":now,"expires":now+EXPIRY,"events":[],"request_id":v["request_id"],"fingerprint":hash}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(project(item, &a, now))))
}
async fn respond(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["id", "revision", "action"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let a = actor()?;
    let mut r = record(&tx, CALL, integer(&v, "id")?)?;
    workflow::check_revision(&r, &v)?;
    let now = Utc::now().timestamp();
    if !waiting(&r, now) {
        return Err(conflict("That request has ended."));
    }
    let check = project(r.clone(), &a, now);
    let action = text(&v, "action")?;
    let status = match action {
        "claim" if check["can_claim"] == true => {
            r["helper"] = json!(auth::actor_snapshot());
            "claimed"
        }
        "release" if check["can_release"] == true => {
            r["helper"] = Value::Null;
            "waiting"
        }
        "complete" if check["can_complete"] == true => "done",
        "cancel" if check["can_cancel"] == true => "cancelled",
        _ => {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "This account cannot take that action.".into(),
            ));
        }
    };
    workflow::transition(
        &tx,
        CALL,
        &mut r,
        json!({"action":action,"status":status,"at":now}),
    )?;
    tx.commit()?;
    Ok(Json(project(r, &a, now)))
}
