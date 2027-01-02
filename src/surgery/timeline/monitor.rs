//! Review selected columns from one exported file. The local adapter
//! removes unmapped columns before preview. Never persist the raw file,
//! discarded columns or identifying filenames.
use super::*;
pub(in crate::surgery) const BATCH: &str = "surgery_measurement_imports";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/surgery/measurements/preview", post(preview))
        .route("/api/surgery/measurements/import", post(receive))
        .route(
            "/surgery-import.js",
            asset(
                "text/javascript",
                include_str!("../../../static/surgery-import.js"),
            ),
        )
}
fn mapping(q: &Value) -> ApiResult<&[Value]> {
    let catalog = vitals::operative_catalog();
    let all = catalog.as_array().unwrap();
    let cols = q["columns"]
        .as_array()
        .filter(|a| (2..=all.len() + 3).contains(&a.len()))
        .ok_or_else(|| bad("Map the time and at least one supported measurement."))?;
    let mut names = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for col in cols {
        object(col, &["key", "column", "unit"])?;
        let name = input(col, "column", 120, true)?;
        let key = text(col, "key")?;
        let unit = optional(col, "unit")?;
        if !names.insert(name.to_lowercase()) || !keys.insert(key) {
            return Err(bad("Map each field and source column just once."));
        }
        if matches!(key, "at" | "name" | "dob") && unit.is_empty() {
            continue;
        }
        if !all
            .iter()
            .any(|m| m["key"] == key && m["units"].as_array().unwrap().iter().any(|u| u == unit))
        {
            return Err(bad(
                "Choose a supported measurement and confirm its source unit.",
            ));
        }
    }
    if !keys.contains("at") || keys.iter().all(|k| matches!(*k, "name" | "dob" | "at")) {
        return Err(bad("Select a time and at least one measured field."));
    }
    if keys.contains("systolic") != keys.contains("diastolic") {
        return Err(bad("Map both blood pressure columns."));
    }
    Ok(cols)
}
fn sample(case: &Value, q: &Value, cols: &[Value], line: &Value, n: usize) -> ApiResult<Value> {
    let row = line
        .as_array()
        .filter(|s| s.len() == cols.len())
        .ok_or_else(|| bad("The fields do not match the selected columns."))?;
    let mut draft = json!({"source":q["source"],"readings":{}});
    for (col, raw) in cols.iter().zip(row) {
        let value = raw
            .as_str()
            .filter(|s| s.len() <= 256)
            .ok_or_else(|| bad("Use text values up to 256 bytes."))?
            .trim();
        let key = text(col, "key")?;
        if matches!(key, "name" | "dob") {
            if value.is_empty() || q["identity"][key] != value {
                return Err(conflict(
                    "Patient information in the file does not match the selected chart.",
                ));
            }
        } else if key == "at" {
            let stamp = if q["format"] == "time" {
                format!("{}T{value}", text(q, "day")?)
            } else {
                value.replace(' ', "T")
            };
            draft["at"] = json!(stamp);
        } else if !value.is_empty() {
            draft["readings"][key] = json!({"unit":col["unit"],"value":value});
        }
    }
    let mut item = observations::detail(case, &draft)?;
    item["import_row"] = json!(n);
    item["surgery_summary"] = json!(format!(
        "{}\nDevice report · {} · Data row {n}",
        text(&item, "surgery_summary")?,
        text(q, "reference")?
    ));
    Ok(item)
}
struct Review {
    case: Value,
    timing: Value,
    rows: Vec<Value>,
    receipt: Value,
}
fn prepare(c: &Connection, q: &Value) -> ApiResult<Review> {
    object(
        q,
        &[
            "patient_id",
            "case_id",
            "identity",
            "evaluation_id",
            "revision",
            "source",
            "reference",
            "format",
            "day",
            "columns",
            "rows",
        ],
    )?;
    auth::permissions::guard(c, BATCH, None, q)?;
    let case = active_case(c, q)?;
    checked_patient(c, &case, q)?;
    let source = input(q, "source", 150, true)?;
    let reference = input(q, "reference", 100, true)?;
    let import_key =
        sha256_hex(&json!([source.to_lowercase(), reference.to_lowercase()]).to_string());
    if list(c, BATCH)?
        .iter()
        .any(|r| r["import_key"] == import_key)
    {
        return Err(conflict(
            "This source and report reference have already been recorded. Review the original import.",
        ));
    }
    choice(q, "format", &["time", "datetime"])?;
    if q["format"] == "time" {
        canonical_day(text(q, "day")?)?;
    } else if !optional(q, "day")?.is_empty() {
        return Err(bad(
            "Use the date in each row or choose one date for times only.",
        ));
    }
    let cols = mapping(q)?;
    let raw = q["rows"]
        .as_array()
        .filter(|s| (1..=240).contains(&s.len()))
        .ok_or_else(|| bad("Review between 1 and 240 measurement rows at a time."))?;
    let mut rows = Vec::new();
    let mut current = active_entries(c, &case)?;
    let mut times = BTreeSet::new();
    for (i, line) in raw.iter().enumerate() {
        let n = i + 1;
        let item = sample(&case, q, cols, line, n)
            .map_err(|e| ApiError(e.0, format!("Data row {n} · {}", e.1)))?;
        if !times.insert(text(&item, "at")?.to_string()) {
            return Err(bad(&format!("Data row {n} repeats a minute in the file.")));
        }
        if current
            .values()
            .any(|r| r["action"] == "observation" && r["at"] == item["at"])
        {
            return Err(conflict(&format!(
                "Data row {n} overlaps a recorded minute. Review the existing measurements."
            )));
        }
        current.insert(-(n as i64), item.clone());
        rows.push(item);
    }
    let timing = order::build(&current)?;
    let digest = sha256_hex(&json!([q, &rows, auth::actor_snapshot()]).to_string());
    let receipt = json!({"patient_id":q["patient_id"],"case_id":q["case_id"],"appointment_id":case["appointment_id"],"evaluation_id":q["evaluation_id"],"visit_date":case["visit_date"],
   "source":source,"reference":reference,"import_key":import_key,"columns":cols,"format":q["format"],"day":q["day"],
   "first":times.first(),"last":times.last(),"count":rows.len(),"digest":digest});
    Ok(Review {
        case,
        timing,
        rows,
        receipt,
    })
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(q): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let view = prepare(&c, &q)?;
    let items=view.rows.iter().map(|row|json!({"row":row["import_row"],"at":row["at"],"measurements":row["measurements"]})).collect::<Vec<_>>();
    Ok(Json(
        json!({"rows":items,"first":view.receipt["first"],"last":view.receipt["last"],"digest":view.receipt["digest"]}),
    ))
}
async fn receive(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["query", "confirm", "digest", "request_id", "patient_match"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, BATCH, None, &v)?;
    let (fp, replay) = signed_attempt(&tx, BATCH, &v)?;
    if let Some(row) = replay {
        return Ok(Json(row));
    }
    let q = &v["query"];
    if v["patient_match"] != true {
        return Err(bad("Check the source patient and visit before signing."));
    }
    let Review {
        mut case,
        timing,
        rows,
        mut receipt,
    } = prepare(&tx, q)?;
    if v["digest"] != receipt["digest"] {
        return Err(conflict(
            "The file selection, staff member or source changed. Preview again.",
        ));
    }
    receipt["request_id"] = v["request_id"].clone();
    receipt["patient_match"] = json!(true);
    receipt["fingerprint"] = json!(fp);
    let batch = create(&tx, BATCH, receipt)?;
    for mut row in rows {
        for k in ["patient_id", "case_id", "appointment_id", "evaluation_id"] {
            row[k] = batch[k].clone();
        }
        row["identity"] = q["identity"].clone();
        row["provider"] = case["surgeon"].clone();
        row["stage"] = case["stage"].clone();
        row["batch_id"] = batch["id"].clone();
        create(&tx, EVENT, row)?;
    }
    update(&tx, &mut case, timing)?;
    tx.commit()?;
    Ok(Json(batch))
}
