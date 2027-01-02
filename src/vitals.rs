//! Signed, manually recorded vital signs. Preserve the entered values and
//! units. Use consistent display units for trends without classifying results.
use super::*;
use workflow::{create, linked, object, on_patient, optional, past_day, signed_attempt};
const READING: &str = "vital_signs";
pub(super) const RECORDS: &[&str] = &[READING];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/vitals.js",
            asset("text/javascript", include_str!("../static/vitals.js")),
        )
        .route(
            "/vitals-model.js",
            asset("text/javascript", include_str!("../static/vitals-model.js")),
        )
        .route(
            "/vitals.css",
            asset("text/css", include_str!("../static/vitals.css")),
        )
        .route("/api/vitals/record", post(submit))
}

struct Metric {
    key: &'static str,
    title: &'static str,
    units: &'static [&'static str],
    group: &'static str,
    precision: usize,
}
const fn metric(
    key: &'static str,
    title: &'static str,
    units: &'static [&'static str],
    group: &'static str,
    precision: usize,
) -> Metric {
    Metric {
        key,
        title,
        units,
        group,
        precision,
    }
}
const CATALOG: &[Metric] = &[
    metric("systolic", "Systolic", &["mmHg"], "Chairside", 0),
    metric("diastolic", "Diastolic", &["mmHg"], "Chairside", 0),
    metric("pulse", "Pulse", &["bpm"], "Chairside", 0),
    metric(
        "respirations",
        "Respiratory rate",
        &["breaths/min"],
        "Chairside",
        0,
    ),
    metric("oxygen", "Oxygen saturation", &["%"], "Chairside", 1),
    metric("temperature", "Temperature", &["°C", "°F"], "Chairside", 2),
    metric("pain", "Pain score", &["/10"], "Chairside", 0),
    metric("height", "Height", &["cm", "in"], "Height and weight", 3),
    metric("weight", "Weight", &["kg", "lb"], "Height and weight", 3),
    metric(
        "glucose",
        "Blood glucose",
        &["mg/dL"],
        "Additional readings",
        2,
    ),
    metric("a1c", "Hemoglobin A1c", &["%"], "Additional readings", 2),
    metric(
        "ldl",
        "LDL cholesterol",
        &["mg/dL"],
        "Additional readings",
        2,
    ),
    metric(
        "hdl",
        "HDL cholesterol",
        &["mg/dL"],
        "Additional readings",
        2,
    ),
    metric(
        "cholesterol",
        "Total cholesterol",
        &["mg/dL"],
        "Additional readings",
        2,
    ),
    metric(
        "triglycerides",
        "Triglycerides",
        &["mg/dL"],
        "Additional readings",
        2,
    ),
    metric(
        "hscrp",
        "High-sensitivity CRP",
        &["mg/L"],
        "Additional readings",
        3,
    ),
    metric(
        "fvc",
        "Forced vital capacity",
        &["L"],
        "Additional readings",
        3,
    ),
    metric("fev1", "FEV1", &["L"], "Additional readings", 3),
    metric("ratio", "FEV1/FVC", &["%"], "Additional readings", 2),
    metric(
        "peak_flow",
        "Peak expiratory flow",
        &["L/min"],
        "Additional readings",
        2,
    ),
];
pub(super) fn catalog() -> Value {
    json!(CATALOG.iter().map(|m|json!({"key":m.key,"title":m.title,"units":m.units,"precision":m.precision,"group":m.group})).collect::<Vec<_>>())
}
fn decimal(s: &str, precision: usize) -> ApiResult<f64> {
    let (w, f) = s.split_once('.').unwrap_or((s, ""));
    if w.is_empty()
        || w.len() > 5
        || f.len() > precision
        || s.ends_with('.')
        || !w.bytes().chain(f.bytes()).all(|b| b.is_ascii_digit())
    {
        return Err(bad(&format!(
            "Use a nonnegative number with at most five whole digits and {precision} decimal places"
        )));
    }
    s.parse().map_err(|_| bad("Invalid reading"))
}
fn observation(m: &Metric, raw: &Value) -> ApiResult<Value> {
    object(raw, &["unit", "value"])?;
    choice(raw, "unit", m.units)?;
    let unit = text(raw, "unit")?;
    let value = text(raw, "value")?;
    let number = decimal(value, m.precision)?;
    if (unit == "%" && number > 100.0) || (m.key == "pain" && number > 10.0) {
        return Err(bad(&format!("Check the scale for {}", m.title)));
    }
    if matches!(m.key, "height" | "weight") && number == 0.0 {
        return Err(bad(
            "Enter a positive height or weight, or leave the field empty",
        ));
    }
    let normalized = match unit {
        // NIST SP 811, B.9, conventional millimeter of mercury.
        "kPa" => number * 1_000.0 / 133.3224,
        "°F" => (number - 32.0) * 5.0 / 9.0,
        "in" => number * 2.54,
        "lb" => number * 0.453_592_37,
        _ => number,
    };
    Ok(json!({"value":value,"unit":unit,"metric_value":normalized,"metric_unit":m.units[0]}))
}
// Limit operative entries to the observations supported by the time grid.
// Reuse the same precision, scale and paired-pressure validation as the chart.
const SURGICAL: &[Metric] = &[
    metric("etco2", "End-tidal CO₂", &["mmHg", "kPa"], "Surgical", 2),
    metric("map", "Mean arterial pressure", &["mmHg"], "Surgical", 0),
    metric("fio2", "Inspired oxygen fraction", &["%"], "Surgical", 1),
    metric("oxygen_flow", "Oxygen flow", &["L/min"], "Surgical", 2),
];
fn operative_metrics() -> impl Iterator<Item = &'static Metric> {
    CATALOG
        .iter()
        .filter(|m| m.group == "Chairside")
        .chain(SURGICAL)
}
pub(super) fn operative_catalog() -> Value {
    json!(
        operative_metrics()
            .map(|m| json!({"key":m.key,"title":m.title,"units":m.units,"precision":m.precision}))
            .collect::<Vec<_>>()
    )
}
pub(super) fn operative_readings(raw: &Value) -> ApiResult<(Value, String)> {
    collect_from(raw, operative_metrics())
}
fn collect(raw: &Value) -> ApiResult<(Value, String)> {
    collect_from(raw, CATALOG.iter())
}
fn collect_from(
    raw: &Value,
    metrics: impl Iterator<Item = &'static Metric>,
) -> ApiResult<(Value, String)> {
    let entries = raw
        .as_object()
        .ok_or_else(|| bad("Supply a set of measurements"))?;
    if entries.is_empty() {
        return Err(bad("Record at least one measurement"));
    }
    if entries.contains_key("systolic") != entries.contains_key("diastolic") {
        return Err(bad("Enter both parts of the blood pressure reading"));
    }
    let mut measured = json!({});
    let mut summary = Vec::new();
    for m in metrics {
        if let Some(r) = entries.get(m.key) {
            let value = observation(m, r)?;
            summary.push(format!(
                "{} {} {}",
                m.title,
                text(&value, "value")?,
                text(&value, "unit")?
            ));
            measured[m.key] = value;
        }
    }
    if summary.len() != entries.len() {
        return Err(bad("Unknown or derived measurement"));
    }
    // Same-entry values only. An older measurement may relate to a different visit.
    if let (Some(height), Some(weight)) = (
        measured["height"]["metric_value"].as_f64(),
        measured["weight"]["metric_value"].as_f64(),
    ) {
        let bmi = weight / (height / 100.0).powi(2);
        let rounded = format!("{bmi:.1}");
        summary.push(format!("BMI {rounded} kg/m² (calculated)"));
        measured["bmi"] = json!({"value":rounded,"unit":"kg/m²","metric_value":(bmi*10.0).round()/10.0,"metric_unit":"kg/m²","calculated":true});
    }
    Ok((measured, summary.join(" · ")))
}
fn attribute<'a>(v: &'a Value, key: &str, values: &[&str]) -> ApiResult<&'a str> {
    let s = optional(v, key)?;
    if !s.is_empty() {
        choice(v, key, values)?;
    }
    Ok(s)
}
fn measured(c: &Connection, v: &Value, all: &[Value]) -> ApiResult<Value> {
    let when = past_day(v, "service_date")?;
    let time = optional(v, "time")?;
    if time.is_empty() {
        if !matches!(
            v["context"].as_str(),
            Some("Outside record" | "Patient reported")
        ) {
            return Err(bad("Enter the local time for an office reading"));
        }
    } else {
        let at = chrono::NaiveTime::parse_from_str(time, "%H:%M")
            .map_err(|_| bad("Use the local measurement time in HH:MM format"))?;
        if at.format("%H:%M").to_string() != time || when.and_time(at) > Local::now().naive_local()
        {
            return Err(bad("Check the measurement time and date"));
        }
    }
    let visit = linked(c, v, "appointment_id", "appointments")?;
    if let Some(a) = &visit
        && (!active(a) || timestamp(a, "start")?.date() != when)
    {
        return Err(bad("Choose a current appointment on the measurement date"));
    }
    let doc = linked(c, v, "document_id", "documents")?;
    if let Some(original) = linked(c, v, "legacy_id", "specialty_records")? {
        if original["record_type"] != "Vital signs"
            || original["service_date"] != v["service_date"]
            || list(c, "specialty_records")?
                .iter()
                .any(|f| f["supersedes_id"] == original["id"])
        {
            return Err(bad(
                "Choose the current vital signs source on the same date",
            ));
        }
        if all.iter().any(|r| {
            r["legacy_id"] == original["id"]
                && r["id"] != v["supersedes_id"]
                && r["status"] != "void"
                && !all.iter().any(|other| other["supersedes_id"] == r["id"])
        }) {
            return Err(conflict("These source readings were already transcribed"));
        }
    }
    let (readings, summary) = collect(&v["readings"])?;
    let arm = attribute(v, "arm", &["Left", "Right", "Other"])?;
    let position = attribute(
        v,
        "position",
        &["Seated", "Standing", "Reclined", "Supine", "Other"],
    )?;
    let route = attribute(
        v,
        "route",
        &["Oral", "Ear", "Temporal", "Axillary", "Other"],
    )?;
    if (!arm.is_empty() && readings["systolic"].is_null())
        || (!route.is_empty() && readings["temperature"].is_null())
    {
        return Err(bad(
            "Enter the corresponding pressure or temperature, or remove its site",
        ));
    }
    choice(
        v,
        "context",
        &[
            "Before visit",
            "During visit",
            "After visit",
            "Office reading",
            "Outside record",
            "Patient reported",
        ],
    )?;
    let mut item = json!({"patient_id":v["patient_id"],"service_date":when,"time":time,"provider":text(v,"provider")?,
        "context":text(v,"context")?,"arm":arm,"position":position,"route":route,"readings":readings,"measurements":summary,
        "status":"signed","notes":optional(v,"notes")?,"follow_up":optional(v,"follow_up")?,
        "appointment_id":v["appointment_id"],"document_id":v["document_id"],"legacy_id":v["legacy_id"]});
    if let Some(a) = visit {
        item["appointment_start"] = a["start"].clone();
    }
    if let Some(d) = doc {
        item["document_name"] = d["name"].clone();
    }
    Ok(item)
}
async fn submit(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (digest, prior) = signed_attempt(&tx, READING, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let pid = integer(&v, "patient_id")?;
    record(&tx, "patients", pid)?;
    let all = list(&tx, READING)?
        .into_iter()
        .filter(|r| r["patient_id"] == pid)
        .collect::<Vec<_>>();
    let before = if !v["supersedes_id"].is_null() {
        let prior = on_patient(&tx, pid, READING, integer(&v, "supersedes_id")?)?;
        if prior["status"] == "void" || all.iter().any(|r| r["supersedes_id"] == prior["id"]) {
            return Err(conflict("Only the current signed reading can be corrected"));
        }
        text(&v, "reason")?;
        Some(prior)
    } else {
        None
    };
    let mut entry = if v["void"] == true {
        object(
            &v,
            &[
                "patient_id",
                "supersedes_id",
                "reason",
                "void",
                "confirm",
                "request_id",
            ],
        )?;
        let old = before
            .as_ref()
            .ok_or_else(|| bad("Choose a signed measurement to void"))?;
        json!({"patient_id":pid,"service_date":old["service_date"],"time":old["time"],"status":"void","appointment_id":old["appointment_id"]})
    } else {
        object(
            &v,
            &[
                "patient_id",
                "time",
                "context",
                "service_date",
                "provider",
                "arm",
                "route",
                "position",
                "appointment_id",
                "document_id",
                "legacy_id",
                "readings",
                "notes",
                "follow_up",
                "supersedes_id",
                "reason",
                "request_id",
                "confirm",
            ],
        )?;
        let next = measured(&tx, &v, &all)?;
        if before.is_none()
            && all.iter().any(|e| {
                e["service_date"] == next["service_date"]
                    && e["time"] == next["time"]
                    && e["readings"] == next["readings"]
                    && !all.iter().any(|other| other["supersedes_id"] == e["id"])
            })
        {
            return Err(conflict("This set is already recorded at the same time"));
        }
        next
    };
    if let Some(old) = before {
        entry["reason"] = json!(text(&v, "reason")?);
        entry["supersedes_id"] = old["id"].clone();
    }
    entry["request_id"] = v["request_id"].clone();
    entry["fingerprint"] = json!(digest);
    let out = create(&tx, READING, entry)?;
    tx.commit()?;
    Ok(Json(out))
}
/// Exams keep the exact selected observations at signature time. A correction
/// is shown separately and cannot retroactively change a signed exam.
pub(super) fn for_exam(c: &Connection, v: &Value, day: NaiveDate) -> ApiResult<Option<String>> {
    let Some(item) = linked(c, v, "vital_id", READING)? else {
        return Ok(None);
    };
    if item["status"] != "signed"
        || list(c, READING)?
            .iter()
            .any(|r| r["supersedes_id"] == item["id"])
    {
        return Err(conflict(
            "Selected readings changed. Review current vital signs before signing.",
        ));
    }
    if date(&item, "service_date")? > day {
        return Err(bad(
            "Select readings taken on or before the examination date",
        ));
    }
    let at = optional(&item, "time")?;
    Ok(Some(format!(
        "{} {} · {} · {}",
        text(&item, "service_date")?,
        if at.is_empty() { "time unknown" } else { at },
        text(&item, "context")?,
        text(&item, "measurements")?
    )))
}
