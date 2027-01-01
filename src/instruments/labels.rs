//! A sheet is a selection of existing pack identities, never more inventory.
//! Preserve only the approval. Regenerate the QR locally after each recheck.
use super::*;
use qrcode::{QrCode, render::svg};
pub(super) const SHEET: &str = "instrument_label_sheets";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/instruments/labels", post(prepare))
        .route("/api/instruments/check-labels", post(check))
        .route(
            "/instrument-labels.js",
            asset(
                "text/javascript",
                include_str!("../../static/instrument-labels.js"),
            ),
        )
}
fn stale() -> ApiError {
    conflict("The load, selected packs or latest label approval changed. Refresh before printing.")
}
fn sheet(c: &Connection, receipt: &Value) -> ApiResult<Value> {
    auth::permissions::guard(c, SHEET, None, receipt)?;
    let id = integer(receipt, "load_id")?;
    let load = record(c, LOAD, id)?;
    let outcome = latest(c, id)?;
    let last = list(c, SHEET)?
        .into_iter()
        .rev()
        .find(|r| r["load_id"] == id);
    if last.is_none_or(|r| r["id"] != receipt["id"])
        || outcome["status"] != "released"
        || outcome["id"] != receipt["decision_id"]
        || load["test"] == true
    {
        return Err(stale());
    }
    let recorded = visits::recorded(c)?;
    let withdrawn = trace::removed(c)?;
    let mut labels = vec![];
    let mut seen = BTreeSet::new();
    let now = Local::now().date_naive();
    for raw in receipt["codes"].as_array().into_iter().flatten() {
        let code = raw.as_str().ok_or_else(|| bad("Select a label code."))?;
        if withdrawn.contains(code) {
            return Err(conflict(
                "A pack was permanently withdrawn during a trace review.",
            ));
        }
        if recorded.contains(code) {
            return Err(conflict("A pack already appears on a clinical record."));
        }
        if !seen.insert(code) {
            return Err(bad("Print each pack at most once on a sheet."));
        }
        let pack = load["packs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["code"] == code)
            .ok_or_else(stale)?;
        let expires = optional(pack, "expires")?;
        if !expires.is_empty() && canonical_day(expires)? < now {
            return Err(conflict("An expired pack cannot receive a new label."));
        }
        let image = QrCode::new(code.as_bytes())
            .map_err(|_| bad("Check the pack code."))?
            .render::<svg::Color>()
            .min_dimensions(240, 240)
            .build();
        labels.push(json!({"code":code,"qr":STANDARD.encode(image),"load_id":id,"type_code":pack["type_code"],"day":timestamp(&load,"ran_at")?.date(),"expires":expires}));
    }
    if labels.is_empty() {
        return Err(bad("Select one or more packs."));
    }
    Ok(
        json!({"sheet_id":receipt["id"],"labels":labels,"start":receipt["start"],"reprint":receipt["reprint"]}),
    )
}
async fn prepare(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "load_id",
            "decision_id",
            "previous_id",
            "codes",
            "start",
            "reprint",
            "reason",
            "request_id",
            "confirm",
        ],
    )?;
    let mut conn = lock(&db)?;
    let tx = conn.transaction()?;
    let (fp, replay) = signed_attempt(&tx, SHEET, &v)?;
    let receipt = if let Some(existing) = replay {
        existing
    } else {
        let id = integer(&v, "load_id")?;
        let start = integer(&v, "start")?;
        if !(1..=30).contains(&start) {
            return Err(bad("Choose a first position from 1 to 30."));
        }
        let selected = v["codes"]
            .as_array()
            .filter(|rows| (1..=60).contains(&rows.len()))
            .ok_or_else(|| bad("Select 1–60 pack labels."))?;
        let sheets = list(&tx, SHEET)?;
        let mut previous = Value::Null;
        let mut reprint = false;
        for saved in sheets.iter().filter(|s| s["load_id"] == id) {
            previous = saved["id"].clone();
            if saved["codes"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|r| selected.contains(r)))
            {
                reprint = true
            }
        }
        if previous != v["previous_id"] || v["reprint"] != reprint {
            return Err(stale());
        }
        create(
            &tx,
            SHEET,
            json!({"load_id":id,"decision_id":integer(&v,"decision_id")?,"codes":selected,"previous_id":previous,"reprint":reprint,"start":start,"reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fp}),
        )?
    };
    let page = sheet(&tx, &receipt)?;
    tx.commit()?;
    Ok(Json(page))
}
async fn check(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["sheet_id"])?;
    let c = lock(&db)?;
    let id = integer(&v, "sheet_id")?;
    let saved = record(&c, SHEET, id)?;
    let _ = sheet(&c, &saved)?;
    audit(&c, "instrument_print_check", SHEET, id)?;
    Ok(Json(json!({"sheet_id":id})))
}
