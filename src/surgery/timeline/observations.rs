//! Preserve the original unit and text for every signed set. Values for
//! display use the shared vital-sign model. No classifications or alerts.
use super::*;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/surgery/observation", post(sign))
        .route(
            "/surgery-observations.js",
            asset(
                "text/javascript",
                include_str!("../../../static/surgery-observations.js"),
            ),
        )
}
pub(super) fn detail(case: &Value, v: &Value) -> ApiResult<Value> {
    let at = text(v, "at")?;
    let when = checked_time(case, at)?;
    let (readings, measurements) = vitals::operative_readings(&v["readings"])?;
    let mut lines = vec![format!("{} · {measurements}", at.replace('T', " "))];
    let mut entry = json!({"title":"Operative measurements","action":"observation","at":at,"service_date":when.date(),"time":when.format("%H:%M").to_string(),
  "readings":readings,"measurements":measurements});
    for (k, label, len) in [
        ("source", "Source", 200),
        ("rhythm", "Rhythm", 300),
        ("airway", "Airway and breathing", 1000),
        ("responsiveness", "Responsiveness", 500),
        ("support", "Support or intervention", 1000),
        ("notes", "Observations", 2000),
    ] {
        let s = input(v, k, len, k == "source")?;
        if !s.is_empty() {
            lines.push(format!("{label} · {s}"));
        }
        entry[k] = json!(s);
    }
    entry["surgery_summary"] = json!(lines.join("\n"));
    Ok(entry)
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "case_id",
            "patient_id",
            "identity",
            "action",
            "supersedes_id",
            "evaluation_id",
            "revision",
            "reason",
            "at",
            "readings",
            "source",
            "rhythm",
            "airway",
            "responsiveness",
            "support",
            "notes",
            "confirm",
            "request_id",
        ],
    )?;
    if v["action"] != "observation" {
        return Err(bad("Choose a time and enter measurements."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let mut case = active_case(&tx, &v)?;
    checked_patient(&tx, &case, &v)?;
    let items = active_entries(&tx, &case)?;
    let superseded = change(&items, &v)?;
    let mut item = detail(&case, &v)?;
    if let Some(prior) = superseded {
        item["corrected_source"] =
            json!({"id":prior["id"],"batch_id":prior["batch_id"],"source":prior["source"]});
    }
    stamp(&mut item, &case, &v, fp)?;
    let saved = append(&tx, &mut case, items, item)?;
    tx.commit()?;
    Ok(Json(saved))
}
