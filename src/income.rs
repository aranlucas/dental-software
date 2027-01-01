//! Receipt attribution follows explicit allocations to immutable charge
//! snapshots. A family transfer changes the owner of a credit, never its
//! payment origin. Keep production, applied receipts and cash dates separate.
use super::*;
use std::collections::BTreeMap;
use workflow::{object, past_day};
mod acquisition;
pub(crate) mod compensation;
pub(crate) mod credits;
mod history;
pub(crate) mod marketing;
mod receivables;
mod report;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(credits::routes())
        .merge(receivables::routes())
        .merge(acquisition::routes())
        .merge(marketing::routes())
        .merge(compensation::routes())
        .route(
            "/income-model.js",
            asset("text/javascript", include_str!("../static/income-model.js")),
        )
        .route(
            "/income.js",
            asset("text/javascript", include_str!("../static/income.js")),
        )
        .route(
            "/income.css",
            asset("text/css", include_str!("../static/income.css")),
        )
        .route("/api/income/report", post(read))
}
async fn read(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["from", "through", "as_of", "basis"])?;
    let from = past_day(&v, "from")?;
    let through = past_day(&v, "through")?;
    let cutoff = if v["as_of"].is_null() {
        through
    } else {
        past_day(&v, "as_of")?
    };
    choice(
        &v,
        "basis",
        &["allocation", "receipt", "service", "deposit"],
    )?;
    let basis = text(&v, "basis")?;
    if from > through || through > cutoff || basis == "allocation" && through != cutoff {
        return Err(bad(
            "Choose a date range ending by the cutoff. Allocation activity uses the end date as its cutoff.",
        ));
    }
    let c = lock(&db)?;
    Ok(Json(report::build(&c, from, through, cutoff, basis)?))
}
