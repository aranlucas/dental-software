//! Clinician-specific, declarative chart navigation. No patient, current
//! position, unreviewed readings, or executable commands belong here.
use super::*;
use std::collections::HashSet;

pub(crate) const KIND: &str = "perio_navigation";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/perio-path-model.js",
            asset(
                "text/javascript",
                include_str!("../static/perio-path-model.js"),
            ),
        )
        .route(
            "/perio-paths.js",
            asset("text/javascript", include_str!("../static/perio-paths.js")),
        )
        .route(
            "/perio-paths.css",
            asset("text/css", include_str!("../static/perio-paths.css")),
        )
        .route("/api/perio-exams/paths", post(update))
}
pub(super) fn mine(c: &Connection, a: &auth::Actor) -> ApiResult<Value> {
    let data:Option<String>=c.query_row("SELECT data FROM records WHERE kind=? AND json_extract(data,'$.recorded_by.id')=? ORDER BY id DESC LIMIT 1",params![KIND,a.id],|row|row.get(0)).optional()?;
    let Some(data) = data else {
        return Ok(json!({"id":null,"paths":[]}));
    };
    let v: Value =
        serde_json::from_str(&data).map_err(|_| bad("Check the saved periodontal paths."))?;
    Ok(json!({"id":v["id"],"paths":v["paths"]}))
}
fn check(paths: &Value) -> ApiResult<()> {
    let paths = paths
        .as_array()
        .filter(|a| a.len() <= 12)
        .ok_or_else(|| bad("Save up to 12 personal paths."))?;
    let mut names = HashSet::new();
    for v in paths {
        workflow::object(
            v,
            &[
                "name",
                "passes",
                "keys",
                "group",
                "sites",
                "skip_filled",
                "exclude_implants",
            ],
        )?;
        let name = text(v, "name")?;
        if v["name"] != name
            || name.chars().count() > 60
            || name.chars().any(char::is_control)
            || !names.insert(name.to_lowercase())
        {
            return Err(bad(
                "Use distinct names of at most 60 characters for your paths.",
            ));
        }
        for (key, options) in [
            ("group", &["site", "tooth", "surface", "round"][..]),
            ("sites", &["all", "center", "outer"][..]),
        ] {
            if !v[key].as_str().is_some_and(|s| options.contains(&s)) {
                return Err(bad("Choose an entry order and sites."));
            }
        }
        for key in ["skip_filled", "exclude_implants"] {
            if !v[key].is_boolean() {
                return Err(bad("Specify both path options."));
            }
        }
        let passes = v["passes"]
            .as_array()
            .filter(|a| (1..=4).contains(&a.len()))
            .ok_or_else(|| bad("Choose one to four surfaces."))?;
        let mut used = HashSet::new();
        for code in passes {
            let s = code.as_str().unwrap_or_default();
            let face = s
                .strip_suffix(['+', '-'])
                .ok_or_else(|| bad("Specify the direction of the surface."))?;
            if !matches!(face, "ub" | "ul" | "lb" | "ll") || !used.insert(face) {
                return Err(bad("Use each arch surface at most once."));
            }
        }
        let keys = v["keys"]
            .as_array()
            .filter(|a| (1..=8).contains(&a.len()))
            .ok_or_else(|| bad("Choose one or more measurements."))?;
        let mut seen = HashSet::new();
        for entry in keys {
            let key = entry.as_str().unwrap_or_default();
            if !matches!(
                key,
                "probing_depth_mm"
                    | "gingival_margin_mm"
                    | "mgj_mm"
                    | "furcation_grade"
                    | "bleeding"
                    | "plaque"
                    | "calculus"
                    | "suppuration"
            ) || !seen.insert(key)
            {
                return Err(bad("Choose distinct measurements from the chart."));
            }
        }
        if used.len() == 1 && used.contains("ul") && seen.len() == 1 && seen.contains("mgj_mm") {
            return Err(bad("There are no upper lingual MGJ sites."));
        }
    }
    Ok(())
}
async fn update(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    workflow::object(&v, &["last_id", "paths", "request_id", "confirm"])?;
    let actor = auth::current_actor().ok_or_else(|| bad("Sign in to manage your paths."))?;
    check(&v["paths"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, KIND, None, &v)?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, KIND, &v)?;
    if let Some(row) = replay {
        return Ok((StatusCode::OK, Json(row)));
    }
    let current = mine(&tx, &actor)?;
    if v.get("last_id") != current.get("id") {
        return Err(conflict(
            "Your saved entry paths changed. Refresh and review the current list.",
        ));
    }
    if v["paths"] == current["paths"] {
        return Err(bad("Change at least one path before saving."));
    }
    let row = workflow::create(
        &tx,
        KIND,
        json!({"paths":v["paths"],"previous_id":current["id"],"fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(row)))
}
