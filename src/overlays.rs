//! Versioned drawing instructions for a single immutable original.
//! Distances default to displayed source pixels. Any reference is manual,
//! limited to that file and version, and never inferred from the device.
use super::*;
use workflow::{create, object, on_patient, optional};

pub(super) const RECORDS: &[&str] = &["image_overlays"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/image-geometry.js",
            asset(
                "text/javascript",
                include_str!("../static/image-geometry.js"),
            ),
        )
        .route(
            "/overlays.js",
            asset("text/javascript", include_str!("../static/overlays.js")),
        )
        .route(
            "/overlays.css",
            asset("text/css", include_str!("../static/overlays.css")),
        )
        .route("/api/care/images/overlays", post(publish))
}
fn point(value: &Value) -> ApiResult<(f64, f64)> {
    object(value, &["x", "y"])?;
    let coordinate = |key: &str| {
        value[key]
            .as_f64()
            .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
            .ok_or_else(|| bad("Place each point inside the original image"))
    };
    Ok((coordinate("x")?, coordinate("y")?))
}
fn vertices(item: &Value, count: std::ops::RangeInclusive<usize>) -> ApiResult<Vec<(f64, f64)>> {
    let points = item["points"]
        .as_array()
        .filter(|a| count.contains(&a.len()))
        .ok_or_else(|| bad("Unexpected point count for this drawing"))?;
    let points = points.iter().map(point).collect::<ApiResult<Vec<_>>>()?;
    if points.windows(2).any(|p| p[0] == p[1]) {
        return Err(bad("Separate adjacent points"));
    }
    Ok(points)
}
fn distance(a: (f64, f64), b: (f64, f64), w: f64, h: f64) -> f64 {
    ((a.0 - b.0) * w).hypot((a.1 - b.1) * h)
}
fn measurements(v: &Value) -> ApiResult<Vec<Value>> {
    let w = integer(v, "width")?;
    let h = integer(v, "height")?;
    if !(1..=65535).contains(&w) || !(1..=65535).contains(&h) {
        return Err(bad("Review the original image dimensions"));
    }
    let (w, h) = (w as f64, h as f64);
    let scale = if v["reference"].is_null() {
        None
    } else {
        object(&v["reference"], &["points", "length_mm"])?;
        let p = vertices(&v["reference"], 2..=2)?;
        let mm = v["reference"]["length_mm"]
            .as_f64()
            .filter(|n| n.is_finite() && (0.01..=1000.0).contains(n))
            .ok_or_else(|| bad("Use a known length from 0.01 through 1000 mm"))?;
        let px = distance(p[0], p[1], w, h);
        if px < 1.0 {
            return Err(bad("Use a reference spanning at least one source pixel"));
        }
        Some(mm / px)
    };
    let mut result = vec![];
    for mark in v["marks"]
        .as_array()
        .filter(|m| m.len() <= 60)
        .ok_or_else(|| bad("Use at most 60 marks in one overlay"))?
    {
        object(mark, &["kind", "label", "points", "color"])?;
        let label = optional(mark, "label")?;
        if label.len() > 160 || label.chars().any(char::is_control) {
            return Err(bad("Use one-line image labels up to 160 bytes"));
        }
        choice(mark, "color", &["gold", "aqua", "rose", "white"])?;
        let kind = text(mark, "kind")?;
        let mut line = mark.clone();
        match kind {
            "pin" => {
                vertices(mark, 1..=1)?;
                text(mark, "label")?;
            }
            "distance" | "path" | "arrow" => {
                let max = if kind == "path" { 48 } else { 2 };
                let p = vertices(mark, 2..=max)?;
                let length = p
                    .windows(2)
                    .map(|a| distance(a[0], a[1], w, h))
                    .sum::<f64>();
                if length < 0.01 {
                    return Err(bad("Use a longer segment"));
                }
                if kind != "arrow" {
                    line["pixels"] = json!(length);
                    line["mm"] = json!(scale.map(|s| s * length));
                }
            }
            "angle" => {
                let p = vertices(mark, 3..=3)?;
                let a = ((p[0].0 - p[1].0) * w, (p[0].1 - p[1].1) * h);
                let b = ((p[2].0 - p[1].0) * w, (p[2].1 - p[1].1) * h);
                if a.0.hypot(a.1) < 0.01 || b.0.hypot(b.1) < 0.01 {
                    return Err(bad("Extend both arms of the angle"));
                }
                line["degrees"] = json!(
                    (a.0 * b.1 - a.1 * b.0)
                        .abs()
                        .atan2(a.0 * b.0 + a.1 * b.1)
                        .to_degrees()
                );
            }
            _ => return Err(bad("Choose a supported drawing tool")),
        }
        result.push(line);
    }
    Ok(result)
}
async fn publish(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "patient_id",
            "document_id",
            "document_revision",
            "previous_id",
            "width",
            "height",
            "marks",
            "reference",
            "note",
            "attest",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let did = integer(&v, "document_id")?;
    let note = text(&v, "note")?;
    if v["attest"] != true {
        return Err(bad("Review the geometry and reference before saving"));
    }
    let marks = measurements(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(prior) = cashier::previous(&tx, "image_overlays", &v)? {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let mut doc = on_patient(&tx, pid, "documents", did)?;
    imaging::defaults("documents", &mut doc);
    if !matches!(doc["media_type"].as_str(), Some("image/png" | "image/jpeg")) {
        return Err(bad("Select a PNG or JPEG original"));
    }
    if v["document_revision"] != doc["revision"] {
        return Err(conflict(
            "Document details changed. Recheck the selected image.",
        ));
    }
    let prior = list(&tx, "image_overlays")?
        .into_iter()
        .rev()
        .find(|m| m["document_id"] == did);
    if prior.as_ref().map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["previous_id"] {
        return Err(conflict(
            "A newer overlay is available. Review that version first.",
        ));
    }
    if prior.is_none() && marks.is_empty() && v["reference"].is_null() {
        return Err(bad("Start with a drawing or a reference"));
    }
    let version = if let Some(p) = prior {
        if p["width"] != v["width"] || p["height"] != v["height"] {
            return Err(conflict("Source dimensions differ from earlier overlays"));
        }
        integer(&p, "version")? + 1
    } else {
        1
    };
    let item = create(
        &tx,
        "image_overlays",
        json!({"patient_id":pid,"document_id":did,"document_revision":doc["revision"],"name":doc["name"],"previous_id":v["previous_id"],"width":v["width"],"height":v["height"],"marks":marks,"reference":v["reference"],"note":note,"version":version,"request":v}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
