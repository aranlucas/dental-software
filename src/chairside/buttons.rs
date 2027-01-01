//! Practice-wide Quick chart defaults. A saved button contains only reusable
//! procedure/finding values and never holds a patient's selected teeth or notes.
use super::*;
const BUTTONS: &str = "chart_buttons";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/chart-button-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/chart-button-model.js"),
            ),
        )
        .route(
            "/chart-buttons.js",
            asset(
                "text/javascript",
                include_str!("../../static/chart-buttons.js"),
            ),
        )
        .route(
            "/chart-buttons.css",
            asset("text/css", include_str!("../../static/chart-buttons.css")),
        )
        .route("/api/care/chart-buttons", post(button))
        .route("/api/care/chart-buttons/{id}/revise", post(revise))
        .route("/api/care/chart-buttons/{id}/use", post(resolve))
}

fn defaults(tx: &Connection, v: &Value, editing: Option<i64>) -> ApiResult<Value> {
    let title = text(v, "name")?;
    let category = optional(v, "category")?;
    let favorite = match v.get("favorite") {
        None => false,
        Some(raw) => raw
            .as_bool()
            .ok_or_else(|| bad("Favorite must be true or false"))?,
    };
    if title.len() > 80
        || category.len() > 60
        || title.chars().any(char::is_control)
        || category.chars().any(char::is_control)
    {
        return Err(bad(
            "Use a single line for the name (80 bytes) and category (60 bytes)",
        ));
    }
    if list(tx, BUTTONS)?.iter().any(|b| {
        b["status"] == "active"
            && editing != b["id"].as_i64()
            && b["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(title))
    }) {
        return Err(conflict("This chart button is already in use"));
    }
    let mut steps = Vec::new();
    for raw in lines(v, 12)? {
        let mut item = raw.clone();
        match text(raw, "kind")? {
            "finding" => {
                object(raw, &["kind", "finding"])?;
                choice(raw, "finding", FINDINGS)?;
            }
            "procedure" => {
                object(
                    raw,
                    &[
                        "kind",
                        "status",
                        "code",
                        "description",
                        "fee_cents",
                        "priority",
                        "catalog_version_id",
                        "placement",
                    ],
                )?;
                if raw.get("placement").is_some() {
                    choice(raw, "placement", &["tooth", "mouth", "selection"])?;
                    let placement = text(raw, "placement")?;
                    if placement == "selection" {
                        item.as_object_mut().unwrap().remove("placement");
                    } else {
                        item["placement"] = json!(placement);
                    }
                }
                procedure(tx, raw)?;
            }
            _ => return Err(bad("Choose a finding or a procedure")),
        }
        normalize(&mut item);
        if steps.contains(&item) {
            return Err(bad("Remove repeated defaults from this button"));
        }
        steps.push(item);
    }
    Ok(json!({"name":title,"category":category,"lines":steps,"favorite":favorite}))
}
async fn button(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(&v, &["name", "category", "lines", "favorite"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = defaults(&tx, &v, None)?;
    item["status"] = json!("active");
    item["events"] = json!([]);
    let out = create(&tx, BUTTONS, item)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
fn snapshot(item: &Value) -> Value {
    json!({"name":item["name"],"category":item["category"],"lines":item["lines"],"favorite":item["favorite"].as_bool().unwrap_or(false)})
}
async fn revise(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "revision", "name", "category", "lines", "favorite", "reason", "restore",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut current = record(&tx, BUTTONS, id)?;
    workflow::check_revision(&current, &v)?;
    let old = snapshot(&current);
    let restore = v["restore"] == true;
    if (current["status"] == "archived") != restore {
        return Err(conflict("Check the archive status before continuing"));
    }
    let mut updated = defaults(&tx, &v, Some(id))?;
    if updated == old && !restore {
        return Err(conflict("No button changes to save"));
    }
    let note = text(&v, "reason")?;
    if note.len() > 2000 {
        return Err(bad("Enter a reason up to 2,000 bytes"));
    }
    for key in ["name", "category", "favorite", "lines"] {
        current[key] = updated[key].take();
    }
    workflow::transition(
        &tx,
        BUTTONS,
        &mut current,
        json!({"status":"active","note":note,"before":old,"restore":restore}),
    )?;
    tx.commit()?;
    Ok(Json(current))
}
async fn resolve(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision"])?;
    let c = lock(&db)?;
    let current = record(&c, BUTTONS, id)?;
    workflow::check_revision(&current, &v)?;
    if current["status"] != "active" {
        return Err(conflict("This button was archived. Reload the chart."));
    }
    for step in lines(&current, 12)? {
        if step["kind"] == "procedure" {
            procedure(&c, step)?;
        }
    }
    Ok(Json(snapshot(&current)))
}
