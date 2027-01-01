//! Role-limited targeted lists. Save only a staff member's selection criteria,
//! never the last patients returned. Re-run the list for each follow-up batch.
use super::*;
use chrono::Datelike;
use std::collections::{BTreeMap, BTreeSet};
use workflow::object;
mod report;
pub(super) const PRIVATE: &[&str] = &["patient_list_views", "list_batches"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/patient-lists.js",
            asset(
                "text/javascript",
                include_str!("../static/patient-lists.js"),
            ),
        )
        .route(
            "/patient-lists.css",
            asset("text/css", include_str!("../static/patient-lists.css")),
        )
        .route("/api/patient-lists/run", post(run))
        .route("/api/patient-lists/save", post(save_view))
        .route("/api/patient-lists/archive", post(archive))
        .route("/api/patient-lists/tasks", post(batch))
}
pub(crate) fn campaign(c: &Connection, scope: &Value) -> ApiResult<Value> {
    if !auth::current_actor().is_some_and(|a| a.role == "admin") {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Administrator required.".into(),
        ));
    }
    report::build(c, "admin", scope)
}
fn staff() -> ApiResult<auth::Actor> {
    auth::current_actor().ok_or_else(|| {
        ApiError(
            StatusCode::UNAUTHORIZED,
            "Sign in to use patient lists".into(),
        )
    })
}
pub(super) fn personal(c: &Connection, a: &auth::Actor) -> ApiResult<Vec<Value>> {
    Ok(list(c, PRIVATE[0])?
        .into_iter()
        .filter(|view| {
            view["recorded_by"]["id"] == a.id
                && view["status"] == "active"
                && report::check(&a.role, &view["scope"]).is_ok()
        })
        .collect())
}
async fn run(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(report::build(&c, &staff()?.role, &v)?))
}
async fn save_view(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(&v, &["name", "scope"])?;
    normalize(&mut v);
    let a = staff()?;
    let name = text(&v, "name")?;
    if name.len() > 80 || name.chars().any(char::is_control) {
        return Err(bad("Use a short list name"));
    }
    report::check(&a.role, &v["scope"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let personal = personal(&tx, &a)?;
    if personal.len() >= 50
        || personal.iter().any(|row| {
            row["name"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
    {
        return Err(conflict(
            "Use a unique list name. Each user can have up to 50 saved lists.",
        ));
    }
    let row = workflow::create(
        &tx,
        PRIVATE[0],
        json!({"name":name,"scope":v["scope"],"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(row)))
}
async fn archive(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, PRIVATE[0], integer(&v, "id")?)?;
    if item["recorded_by"]["id"] != staff()?.id {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the owner can archive this list".into(),
        ));
    }
    if item["status"] != "active" {
        return Err(conflict("List archived"));
    }
    workflow::transition(&tx, PRIVATE[0], &mut item, json!({"status":"archived"}))?;
    tx.commit()?;
    Ok(Json(item))
}
async fn batch(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    normalize(&mut v);
    object(
        &v,
        &[
            "scope",
            "digest",
            "patient_ids",
            "request_id",
            "assignee_id",
            "due_date",
            "confirmed",
        ],
    )?;
    let actor = staff()?;
    if v["confirmed"] != true {
        return Err(bad("Confirm the charts for staff review"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut request = v.clone();
    request["actor_id"] = json!(actor.id);
    if let Some(prior) = cashier::previous(&tx, PRIVATE[1], &request)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let due = canonical_day(text(&v, "due_date")?)?;
    if due < Local::now().date_naive() {
        return Err(bad("Choose today or a future date for review"));
    }
    let selection = report::build(&tx, &actor.role, &v["scope"])?;
    if text(&v, "digest")? != selection["digest"] {
        return Err(conflict(
            "This list changed. Run it again to confirm the current matches.",
        ));
    }
    let allowed = selection["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["eligible"] == true)
        .filter_map(|p| p["id"].as_i64())
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    let mut saved = vec![];
    let mut skipped = vec![];
    let title = "Review patient follow-up";
    let pending = list(&tx, "tasks")?
        .iter()
        .filter(|t| t["title"] == title && t["status"] != "done")
        .filter_map(|t| t["patient_id"].as_i64())
        .collect::<BTreeSet<_>>();
    for item in v["patient_ids"]
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(|| bad("Select 1–100 matching charts"))?
    {
        let pid = item
            .as_i64()
            .filter(|id| allowed.contains(id) && seen.insert(*id))
            .ok_or_else(|| bad("Choose each active or prospective match once"))?;
        if pending.contains(&pid) {
            skipped.push(pid);
            continue;
        }
        let task = team::create_task(
            &tx,
            json!({"patient_id":pid,"title":title,"assignee_id":v["assignee_id"],"due_date":due,"details":"Review the chart and current contact permissions before deciding on follow-up."}),
        )?;
        saved.push(task["id"].clone());
    }
    let result = workflow::create(
        &tx,
        PRIVATE[1],
        json!({"request":request,"task_ids":saved,"skipped":skipped}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
