//! The schematic model uses the same authorization and chart data as Chart & history.
use super::*;
pub(crate) mod presentation;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(presentation::routes())
        .route(
            "/arch-geometry.js",
            asset(
                "text/javascript",
                include_str!("../static/arch-geometry.js"),
            ),
        )
        .route(
            "/arch-raster.js",
            asset("text/javascript", include_str!("../static/arch-raster.js")),
        )
        .route(
            "/arch-model.js",
            asset("text/javascript", include_str!("../static/arch-model.js")),
        )
        .route(
            "/arch-model.css",
            asset("text/css", include_str!("../static/arch-model.css")),
        )
}
