//! Reporting regions are named office lists. They do not confer access
//! or rewrite any original visit locations or posted ledger attribution.
use super::*;
use std::collections::BTreeSet;
pub(super) const REGION: &str = "report_regions";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/regions-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/regions-model.js"),
            ),
        )
        .route(
            "/regions.js",
            asset("text/javascript", include_str!("../../static/regions.js")),
        )
        .route(
            "/regions.css",
            asset("text/css", include_str!("../../static/regions.css")),
        )
        .route("/api/insights/regions", post(save))
}
fn deny() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Only an administrator can change reporting regions.".into(),
    )
}
async fn save(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    if auth::current_actor().is_none_or(|a| a.role != "admin") {
        return Err(deny());
    }
    object(
        &v,
        &[
            "previous_id",
            "name",
            "offices",
            "active",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, REGION, &v)?;
    if let Some(row) = replay {
        return Ok((StatusCode::OK, Json(row)));
    }
    let name = text(&v, "name")?;
    if name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(bad("Choose a reporting region name within 80 characters."));
    }
    let active = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose the reporting region status."))?;
    let all = list(&tx, REGION)?;
    let superseded = all
        .iter()
        .filter_map(|r| r["previous_id"].as_i64())
        .collect::<BTreeSet<_>>();
    let mut previous = None;
    let mut region_id = None;
    if !v["previous_id"].is_null() {
        let id = integer(&v, "previous_id")?;
        let row = all
            .iter()
            .find(|r| r["id"] == id && r["active"] == true && !superseded.contains(&id))
            .ok_or_else(|| {
                conflict("The reporting region changed. Refresh its current membership.")
            })?;
        region_id = Some(row["region_id"].as_i64().unwrap_or(id));
        previous = Some(row);
    }
    let mut ids = BTreeSet::new();
    let mut offices = vec![];
    if active {
        for row in &all {
            if row["active"] == true
                && row["id"] != v["previous_id"]
                && !superseded.contains(&integer(row, "id")?)
                && text(row, "name")?.to_lowercase() == name.to_lowercase()
            {
                return Err(conflict("Choose a unique active reporting region name."));
            }
        }
        let selection = v["offices"]
            .as_array()
            .ok_or_else(|| bad("Check your selected offices."))?;
        if selection.is_empty() || selection.len() > 250 {
            return Err(bad("Include between 1 and 250 distinct locations."));
        }
        for item in selection {
            object(item, &["id", "revision"])?;
            let id = integer(item, "id")?;
            if !ids.insert(id) {
                return Err(bad("An office appears twice in this region."));
            }
            let office = record(&tx, "office_sites", id)?;
            workflow::check_revision(&office, item)?;
            offices.push(json!({"id":id,"revision":office["revision"],"name":office["name"],"active":office["active"]}));
        }
    } else {
        let row = previous.ok_or_else(|| bad("Select an active region to archive."))?;
        if row["name"] != name || !v["offices"].is_null() {
            return Err(bad(
                "Archive the existing region without changing its membership.",
            ));
        }
        offices = row["offices"]
            .as_array()
            .cloned()
            .ok_or_else(|| bad("Review the current reporting region."))?;
    }
    let saved = create(
        &tx,
        REGION,
        json!({"region_id":region_id,"previous_id":v["previous_id"],"active":active,"name":name,"offices":offices,
       "fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(saved)))
}
