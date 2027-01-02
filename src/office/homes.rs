//! Reviewed changes to home offices. Existing appointments, guarantors,
//! treatment and service attribution never move with a preferred office.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, signed_attempt};
pub(crate) const MOVE: &str = "home_office_changes";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/home-offices.js",
            asset(
                "text/javascript",
                include_str!("../../static/home-offices.js"),
            ),
        )
        .route("/api/office/homes/preview", post(preview))
        .route("/api/office/homes/apply", post(apply))
}
fn optional_id(v: &Value, key: &str) -> ApiResult<Option<i64>> {
    if v.get(key) == Some(&Value::Null) {
        Ok(None)
    } else {
        integer(v, key).map(Some)
    }
}
fn identity(p: &Value) -> Value {
    json!({"id":p["id"],"name":p["name"],"dob":p["dob"],"status":p["status"],"guarantor_id":p["guarantor_id"]})
}
fn review(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["patient_ids", "from_id", "to_id"])?;
    let source = optional_id(v, "from_id")?;
    let target = optional_id(v, "to_id")?;
    if target == source {
        return Err(bad("Choose a different home office."));
    }
    let before = source.map(|id| record(c, "office_sites", id)).transpose()?;
    let after = target.map(|id| active_site(c, id)).transpose()?;
    let requested = v["patient_ids"]
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(|| bad("Choose 1–100 charts to move."))?;
    let mut ids = BTreeSet::new();
    for key in requested {
        if !key.as_i64().is_some_and(|id| id > 0 && ids.insert(id)) {
            return Err(bad("Choose each patient once."));
        }
    }
    let day = Local::now().date_naive();
    let mut active = BTreeMap::new();
    for assignment in list(c, "patient_sites")? {
        active.insert(integer(&assignment, "patient_id")?, assignment);
    }
    let mut people = vec![];
    for id in &ids {
        duplicates::consolidation::working(c, *id)?;
        let p = record(c, "patients", *id)?;
        let previous = active.get(id);
        if previous.and_then(|l| l["site_id"].as_i64()) != source {
            return Err(conflict(
                "A selected chart is assigned elsewhere. Refresh the office list.",
            ));
        }
        people.push(json!({"person":identity(&p),"previous_id":previous.map(|l|&l["id"])}));
    }
    let placements = list(c, "room_placements")?;
    let sites = list(c, "office_sites")?
        .into_iter()
        .map(|p| Ok((integer(&p, "id")?, tag(&p, "room"))))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let mut appointments = vec![];
    let mut review_count = 0;
    for a in list(c, "appointments")?.into_iter().filter(|a| {
        a["patient_id"].as_i64().is_some_and(|id| ids.contains(&id))
            && crate::active(a)
            && a["status"] != "completed"
    }) {
        let visit_day = timestamp(&a, "start")?.date();
        if visit_day < day {
            continue;
        }
        let room = text(&a, "operatory")?;
        let site = placement(&placements, room, visit_day)?.and_then(|p| p["site_id"].as_i64());
        let other = site.is_none() || site != target;
        if other {
            review_count += 1;
        }
        appointments.push(json!({"id":a["id"],"patient_id":a["patient_id"],"start":a["start"],"room":room,"site_id":site,"office":site.and_then(|id|sites.get(&id)),"status":a["status"],"review":other}));
    }
    appointments.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
    let mut view = json!({"date":day,"from":before.as_ref().map(|s|tag(s,"home")),"to":after.as_ref().map(|s|tag(s,"home")),
       "people":people,"appointments":appointments,"review_count":review_count});
    view["digest"] = json!(sha256_hex(&json!([view, before, after]).to_string()));
    Ok(view)
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    auth::permissions::guard(&c, MOVE, None, &v)?;
    Ok(Json(review(&c, &v)?))
}
async fn apply(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "draft",
            "digest",
            "confirm",
            "request_id",
            "keep_visits",
            "unassign",
            "reason",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, MOVE, None, &v)?;
    let (fingerprint, prior) = signed_attempt(&tx, MOVE, &v)?;
    if let Some(done) = prior {
        return Ok((StatusCode::OK, Json(done)));
    }
    let view = review(&tx, &v["draft"])?;
    if view["digest"] != v["digest"] {
        return Err(conflict(
            "Patients, office details or upcoming visits changed. Review the move again.",
        ));
    }
    if view["to"].is_null() && v["unassign"] != true {
        return Err(bad("Confirm removal of the selected home offices."));
    }
    if integer(&view, "review_count")? > 0 && v["keep_visits"] != true {
        return Err(bad(
            "Review the existing appointments before moving these charts.",
        ));
    }
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Use up to 500 characters for the reason."));
    }
    let mut changes = vec![];
    for item in view["people"]
        .as_array()
        .ok_or_else(|| bad("Review chart selection."))?
    {
        let patient = &item["person"]["id"];
        let next = links::save_home(
            &tx,
            &json!({"patient_id":patient,"site_id":view["to"]["id"],"note":reason,"last_id":item["previous_id"]}),
        )?;
        changes.push(json!({"patient_id":patient,"previous_id":item["previous_id"],"assignment_id":next["id"]}));
    }
    let receipt = create(
        &tx,
        MOVE,
        json!({"from":view["from"],"to":view["to"],"date":view["date"],"edits":changes,
      "reason":reason,"kept_visits":view["appointments"].as_array().map(Vec::len),"review_count":view["review_count"],"digest":view["digest"],
      "request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
