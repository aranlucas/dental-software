//! Personal display preference. Tooth identifiers in the database, exports,
//! procedures and payer files always use the existing Universal notation.
use super::*;

pub(crate) const KIND: &str = "tooth_label_preferences";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/tooth-numbering.js",
            asset(
                "text/javascript",
                include_str!("../static/tooth-numbering.js"),
            ),
        )
        .route(
            "/notation.js",
            asset("text/javascript", include_str!("../static/notation.js")),
        )
        .route(
            "/notation.css",
            asset("text/css", include_str!("../static/notation.css")),
        )
        .route("/api/tooth-numbering", post(update))
}
pub(super) fn mine(c: &Connection, a: &auth::Actor) -> ApiResult<Value> {
    let result:Option<(i64,String)>=c.query_row("SELECT id,json_extract(data,'$.system') FROM records WHERE kind=? AND json_extract(data,'$.recorded_by.id')=? ORDER BY id DESC LIMIT 1", params![KIND,a.id], |r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    Ok(result
        .map(|(id, system)| json!({"id":id,"system":system}))
        .unwrap_or_else(|| json!({"id":null,"system":"universal"})))
}
async fn update(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    workflow::object(&v, &["system", "last_id", "request_id", "confirm"])?;
    choice(&v, "system", &["universal", "fdi", "palmer", "haderup"])?;
    let a = auth::current_actor().ok_or_else(|| bad("Sign in to change your tooth labels."))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = workflow::signed_attempt(&tx, KIND, &v)?;
    if let Some(item) = prior {
        return Ok(Json(item));
    }
    let previous = mine(&tx, &a)?;
    if previous.get("id") != v.get("last_id") {
        return Err(conflict(
            "Your labels changed in another window. Refresh and check the saved setting.",
        ));
    }
    if previous["system"] == v["system"] {
        return Err(bad("Choose a different numbering system."));
    }
    let item = workflow::create(
        &tx,
        KIND,
        json!({"previous_id":previous["id"],"system":text(&v,"system")?,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
