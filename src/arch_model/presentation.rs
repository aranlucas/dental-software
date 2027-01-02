//! Staff-attested chart illustrations. The image is browser-supplied RGB.
//! Only the server creates the PNG and the immutable review record.
use super::*;
use std::collections::BTreeSet;
use workflow::{create, object, signed_attempt};

pub(crate) const RECORD: &str = "arch_presentations";
pub(super) const WIDTH: usize = 1280;
pub(super) const HEIGHT: usize = 800;
const BYTES: usize = WIDTH * HEIGHT * 3;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/arch-presentation.js",
            asset(
                "text/javascript",
                include_str!("../../static/arch-presentation.js"),
            ),
        )
        .route(
            "/arch-presentation.css",
            asset(
                "text/css",
                include_str!("../../static/arch-presentation.css"),
            ),
        )
        .route("/api/arch-model/review", post(review))
        .route("/api/arch-model/file", post(file))
}

// Only values that affect the rendered view are exchanged. The client sends
// the source it actually used, including records since replaced or withdrawn.
const INPUTS: &[(&str, &[&str])] = &[
    (
        "tooth_findings",
        &[
            "id",
            "tooth",
            "finding",
            "surfaces",
            "observed_date",
            "supersedes_id",
            "additional_status_ids",
        ],
    ),
    ("tooth_positions", &["id", "tooth", "revision", "position"]),
    ("tooth_visibility", &["id", "tooth", "revision", "hidden"]),
    (
        "procedures",
        &["id", "tooth", "surfaces", "code", "description", "status"],
    ),
    (
        "prior_care",
        &[
            "id",
            "record_type",
            "tooth",
            "surfaces",
            "code",
            "description",
        ],
    ),
    (
        "prior_reviews",
        &["id", "prior_id", "status", "display_on_chart"],
    ),
    ("implant_devices", &["id", "tooth", "component", "status"]),
];

pub(crate) fn basis(c: &Connection, pid: i64) -> ApiResult<Value> {
    let mut p = record(c, "patients", pid)?;
    defaults("patients", &mut p);
    let mut result = json!({"patient":[p["id"],p["name"],p["dob"]]});
    for &(kind, fields) in INPUTS {
        let mut entries = lookups::patient_records(c, kind, pid)?;
        entries.sort_by_key(|v| v["id"].as_i64());
        for row in &mut entries {
            defaults(kind, row);
        }
        result[kind] = Value::Array(
            entries
                .iter()
                .map(|item| Value::Array(fields.iter().map(|key| item[*key].clone()).collect()))
                .collect(),
        );
    }
    Ok(result)
}

fn site_index(f: &Value, tooth: &str) -> Option<usize> {
    let primary = f["primary"] == true;
    let index = if primary && matches!(tooth.as_bytes(), [b'A'..=b'T']) {
        usize::from(tooth.as_bytes()[0] - b'A')
    } else if !primary && teeth::permanent(tooth) {
        tooth.parse::<usize>().ok()? - 1
    } else {
        return None;
    };
    let upper = index < if primary { 10 } else { 16 };
    if (upper && f["arch"] == "lower") || (!upper && f["arch"] == "upper") {
        None
    } else {
        Some(index)
    }
}
fn concealed(source: &Value) -> BTreeSet<&str> {
    let mut blocked = BTreeSet::new();
    let mut visibility = std::collections::BTreeMap::new();
    for row in source["tooth_visibility"].as_array().into_iter().flatten() {
        if let Some(tooth) = row[1].as_str() {
            let prior = visibility.entry(tooth).or_insert((0, false));
            if row[2].as_i64().unwrap_or(0) > prior.0 {
                *prior = (row[2].as_i64().unwrap_or(0), row[3] == true);
            }
        }
    }
    for (id, (_, hidden)) in visibility {
        if hidden {
            blocked.insert(id);
        }
    }
    let rows = source["tooth_findings"].as_array().into_iter().flatten();
    let old: BTreeSet<_> = rows
        .clone()
        .flat_map(|r| std::iter::once(&r[5]).chain(r[6].as_array().into_iter().flatten()))
        .filter_map(Value::as_i64)
        .collect();
    for r in rows {
        if r[2] == "missing"
            && r[0].as_i64().is_some_and(|id| !old.contains(&id))
            && let Some(id) = r[1].as_str()
        {
            blocked.insert(id);
        }
    }
    blocked
}
pub(crate) fn check_frame(f: &Value, source: &Value) -> ApiResult<()> {
    object(
        f,
        &[
            "primary",
            "roots",
            "arch",
            "mode",
            "isolated",
            "selected",
            "surface",
            "gap",
            "yaw",
            "pitch",
            "zoom",
            "dx",
            "dy",
            "numbering",
            "layers",
            "procedure_ids",
        ],
    )?;
    for field in ["primary", "roots", "isolated"] {
        if !f[field].is_boolean() {
            return Err(bad("Check the presentation options."));
        }
    }
    for (key, low, high) in [
        ("gap", 0, 22),
        ("yaw", -18000, 18000),
        ("pitch", -9000, 9000),
        ("zoom", 550, 4000),
        ("dx", -900, 900),
        ("dy", -900, 900),
    ] {
        if !(low..=high).contains(&integer(f, key)?) {
            return Err(bad("The model position is outside its supported range."));
        }
    }
    choice(f, "arch", &["both", "upper", "lower"])?;
    choice(f, "mode", &["single", "care", "movement"])?;
    choice(f, "numbering", &["universal", "fdi", "palmer", "haderup"])?;
    let selected = f["selected"]
        .as_str()
        .ok_or_else(|| bad("Check the selected tooth."))?;
    let site = f["surface"]
        .as_str()
        .ok_or_else(|| bad("Check the selected surface."))?;
    let blocked = concealed(source);
    if selected.is_empty() {
        if f["isolated"] == true || !site.is_empty() {
            return Err(bad("Choose a tooth first."));
        }
    } else {
        let index = site_index(f, selected)
            .ok_or_else(|| bad("Tooth does not match the dentition and arch."))?;
        let quadrant = if f["primary"] == true { 5 } else { 8 };
        let front = (quadrant - 3..quadrant + 3).contains(&(index % (2 * quadrant)));
        let site_fits = matches!(site, "" | "M" | "D" | "L")
            || if front {
                matches!(site, "F" | "I")
            } else {
                matches!(site, "O" | "B")
            };
        if !site_fits || ((!site.is_empty() || f["isolated"] == true) && blocked.contains(selected))
        {
            return Err(bad("Check the tooth, surface and displayed arch."));
        }
    }
    let layers = f["layers"]
        .as_array()
        .ok_or_else(|| bad("Choose display layers."))?;
    let mut seen = BTreeSet::new();
    for layer in layers {
        let name = layer
            .as_str()
            .ok_or_else(|| bad("Choose display layers."))?;
        if !matches!(
            name,
            "findings" | "existing" | "completed" | "planned" | "referred"
        ) || !seen.insert(name)
        {
            return Err(bad("Review the selected layers."));
        }
    }
    if f["mode"] == "care" && !(seen.contains("planned") || seen.contains("referred")) {
        return Err(bad(
            "Include planned or referred treatment in the comparison.",
        ));
    }
    let filter = f["procedure_ids"]
        .as_array()
        .filter(|v| v.len() <= 500)
        .ok_or_else(|| bad("Choose up to 500 planned or referred entries."))?;
    let mut ids = BTreeSet::new();
    // An empty list means all open work. Only tooth-linked open procedures
    // may be singled out, and only within this patient's chart.
    let eligible: BTreeSet<i64> = source["procedures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let tooth = p[1].as_str()?;
            if blocked.contains(tooth) || (f["isolated"] == true && tooth != selected) {
                return None;
            }
            site_index(f, tooth)?;
            match p[5].as_str()? {
                "accepted" | "planned" if seen.contains("planned") => p[0].as_i64(),
                "referred" if seen.contains("referred") => p[0].as_i64(),
                _ => None,
            }
        })
        .collect();
    if f["mode"] == "care" && eligible.is_empty() {
        return Err(bad("Choose visible open treatment for comparison."));
    }
    for id in filter {
        if !id
            .as_i64()
            .is_some_and(|id| eligible.contains(&id) && ids.insert(id))
        {
            return Err(bad(
                "Check the selected care against this patient's open treatment.",
            ));
        }
    }
    Ok(())
}

fn read_pixels(v: &Value) -> ApiResult<Vec<u8>> {
    let error = || bad("A complete 1280 × 800 RGB illustration is required.");
    let encoded = v["pixels"]
        .as_str()
        .filter(|s| s.len() == BYTES / 3 * 4)
        .ok_or_else(error)?;
    let bytes = STANDARD.decode(encoded).map_err(|_| error())?;
    if bytes.len() != BYTES {
        return Err(error());
    }
    Ok(bytes)
}
fn encode(rgb: &[u8]) -> ApiResult<Vec<u8>> {
    let error = |_| bad("Unable to encode this illustration.");
    let mut result = vec![];
    let mut encoder = png::Encoder::new(&mut result, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(error)?;
    writer.write_image_data(rgb).map_err(error)?;
    writer.finish().map_err(error)?;
    Ok(result)
}
fn check(c: &Connection, v: &Value, pixels: &str) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    duplicates::consolidation::working(c, pid)?;
    let source = basis(c, pid)?;
    if source != v["source"] {
        return Err(conflict(
            "The patient or chart changed. Reload and review a new presentation.",
        ));
    }
    check_frame(&v["frame"], &source)?;
    let source_digest = sha256_hex(&source.to_string());
    let fingerprint = sha256_hex(
        &json!([
            "arch-1",
            auth::actor_snapshot(),
            pid,
            v["frame"],
            source_digest,
            pixels
        ])
        .to_string(),
    );
    Ok(
        json!({"review":fingerprint,"source_digest":source_digest,"patient_id":pid,
        "width":WIDTH,"height":HEIGHT,"pixel_digest":pixels}),
    )
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "frame", "source", "pixels"])?;
    let digest = sha256_bytes(&read_pixels(&v)?);
    let c = lock(&db)?;
    Ok(Json(check(&c, &v, &digest)?))
}
async fn file(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "frame",
            "source",
            "pixels",
            "note",
            "review",
            "confirm",
            "request_id",
        ],
    )?;
    let note = text(&v, "note")?;
    if note.len() > 2000 {
        return Err(bad("Keep the review note within 2,000 bytes."));
    }
    let pid = integer(&v, "patient_id")?;
    let rgb = read_pixels(&v)?;
    let pixel_digest = sha256_bytes(&rgb);
    let bytes = encode(&rgb)?;
    let request = json!({"patient_id":pid,"frame":v["frame"],"source":v["source"],"pixel_digest":pixel_digest,
        "note":note,"confirm":v["confirm"],"review":v["review"],"request_id":v["request_id"]});
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, RECORD, &request)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let checked = check(&tx, &v, &pixel_digest)?;
    if checked["review"] != v["review"] {
        return Err(conflict(
            "The view, staff member or illustration changed. Review it again.",
        ));
    }
    let service_date = Local::now().date_naive().to_string();
    let doc = series::store_bytes(
        &tx,
        json!({"patient_id":pid,"category":"Chart schematic",
        "name":format!("Enamel-3D-{service_date}.png"),"tooth":v["frame"]["selected"],
        "service_date":service_date,"media_type":"image/png",
        "note":format!("Staff-reviewed 3D chart illustration. Schematic only. No scan or diagnostic measurements.\n{note}")}),
        &bytes,
    )?;
    let saved = create(
        &tx,
        RECORD,
        json!({"patient_id":pid,"renderer":"arch-1","document_id":doc["id"],
        "document_digest":sha256_bytes(&bytes),"frame":v["frame"],"source_digest":checked["source_digest"],
        "pixel_digest":pixel_digest,"note":note,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
