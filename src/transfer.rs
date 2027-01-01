//! Administrator-reviewed conversion files. Keep a readable accounting of
//! exceptions and totals instead of silently flattening the practice into a
//! roster. A complete recovery copy remains a separate operation.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::object;
mod csv;
mod extract;
const LIMIT: usize = 64 * 1024 * 1024;
const SECTIONS: &[&str] = &["roster", "balances", "care", "history", "structured"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/transfer.js",
            asset("text/javascript", include_str!("../static/transfer.js")),
        )
        .route("/api/transfer/preview", post(preview))
        .route("/api/transfer/export", post(export))
}
struct Output {
    files: Vec<(String, Vec<u8>)>,
    entries: Vec<Value>,
    warnings: Vec<Value>,
    size: usize,
}
impl Output {
    fn new() -> Self {
        Self {
            files: vec![],
            entries: vec![],
            warnings: vec![],
            size: 0,
        }
    }
    fn add(&mut self, path: String, rows: usize, body: Vec<u8>) -> ApiResult<()> {
        self.size += body.len();
        if self.size > LIMIT {
            return Err(bad(
                "This export exceeds 64 MiB. Select fewer sections or use a practice backup.",
            ));
        }
        self.entries
            .push(json!({"path":path,"rows":rows,"bytes":body.len(),"sha256":sha256_bytes(&body)}));
        self.files.push((path, body));
        Ok(())
    }
    fn warn(&mut self, kind: &str, id: i64, reason: &str) {
        self.warnings
            .push(json!({"kind":kind,"id":id,"reason":reason}));
    }
}
fn build(c: &Connection, v: &Value) -> ApiResult<(Value, Output)> {
    object(v, &["sections"])?;
    let mut chosen = BTreeSet::new();
    for section in v["sections"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Choose data to extract"))?
    {
        if !section
            .as_str()
            .is_some_and(|s| SECTIONS.contains(&s) && chosen.insert(s))
        {
            return Err(bad("Choose each available section once"));
        }
    }
    let mut out = Output::new();
    let today = Local::now().date_naive();
    let mut totals = json!({});
    extract::tables(c, today, &chosen, &mut out, &mut totals)?;
    let manifest = json!({"format":"enamel-transfer-v1","as_of":today,"sections":chosen,"files":out.entries,"totals":totals,"exceptions":out.warnings,"size":out.size});
    let digest = sha256_hex(&manifest.to_string());
    Ok((json!({"manifest":manifest,"digest":digest}), out))
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    Ok(Json(build(&c, &v)?.0))
}
async fn export(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Response> {
    origin(&headers)?;
    object(&v, &["selection", "digest", "confirmed"])?;
    if v["confirmed"] != true {
        return Err(bad("Confirm the export sections and exceptions first"));
    }
    let (report, mut output) = {
        let c = lock(&db)?;
        let result = build(&c, &v["selection"])?;
        if text(&v, "digest")? != result.0["digest"] {
            return Err(conflict(
                "Selected practice data changed. Review the export again.",
            ));
        }
        result
    };
    let data =
        serde_json::to_vec_pretty(&report).map_err(|_| bad("Could not format the manifest"))?;
    output.files.push(("manifest.json".to_owned(), data));
    output.files.push((
        "README.txt".to_owned(),
        include_bytes!("transfer/readme.txt").to_vec(),
    ));
    let bytes = tokio::task::spawn_blocking(move || archive::encode(output.files))
        .await
        .map_err(|_| bad("Could not assemble the transfer"))??;
    let c = lock(&db)?;
    audit(&c, "exported", "practice_transfer", 0)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=enamel-practice-transfer.zip",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}
