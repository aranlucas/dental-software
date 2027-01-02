//! Review a supported Part 10 object against one chart before saving any bytes.
//! Never treat a DICOM source as an ordinary image, and never replace the original.
use super::*;
use workflow::{create, object, optional, past_day, signed_attempt};
mod pixels;
mod reader;
mod window;
pub(crate) const VIEW: &str = "dicom_views";

pub(crate) const INSTANCE: &str = "dicom_instances";
pub(super) const RECORDS: &[&str] = &[INSTANCE, VIEW];
const MAX: usize = 5 * 1024 * 1024;
const IO: &str = "1.2.840.10008.5.1.4.1.1.1.3";
const DX: &str = "1.2.840.10008.5.1.4.1.1.1.1";
const CR: &str = "1.2.840.10008.5.1.4.1.1.1";
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(window::routes())
        .route(
            "/dicom.js",
            asset("text/javascript", include_str!("../static/dicom.js")),
        )
        .route(
            "/dicom.css",
            asset("text/css", include_str!("../static/dicom.css")),
        )
        .route("/api/dicom/preview", post(preview))
        .route("/api/dicom/import", post(import))
}
struct Decoded {
    image: Value,
    source: Vec<u8>,
    display: Vec<u8>,
    name: String,
    birth: String,
    external: String,
}
fn day(raw: &str) -> ApiResult<String> {
    if raw.is_empty() {
        return Ok(String::new());
    }
    if raw.len() != 8 || !raw.bytes().all(|x| x.is_ascii_digit()) {
        return Err(bad("Check DICOM date format."));
    }
    let s = format!("{}-{}-{}", &raw[..4], &raw[4..6], &raw[6..]);
    if canonical_day(&s)? > Local::now().date_naive() {
        return Err(bad("DICOM dates cannot be in the future."));
    }
    Ok(s)
}
fn label(s: &str) -> ApiResult<&str> {
    if s.contains(['\\', '='])
        || s.chars().count() > 64
        || s.chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err(bad("Use a single, unambiguous DICOM patient label."));
    }
    Ok(s)
}
fn patient_name(s: &str) -> ApiResult<String> {
    let parts = label(s)?.split('^').map(str::trim).collect::<Vec<_>>();
    if parts.len() > 5 {
        return Err(bad("Check DICOM patient name components."));
    }
    let order = [3, 1, 2, 0, 4];
    Ok(order
        .iter()
        .filter_map(|&i| parts.get(i).copied())
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" "))
}
fn folded(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn decode(encoded: &str, full: bool) -> ApiResult<Decoded> {
    let source = STANDARD
        .decode(encoded)
        .map_err(|_| bad("Invalid DICOM base64 data."))?;
    if source.is_empty() || source.len() > MAX {
        return Err(bad("Choose a DICOM file up to 5 MiB."));
    }
    let file = reader::File::read(&source)?;
    if !matches!(
        file.optional(0x00080005, b"CS")?,
        "" | "ISO_IR 6" | "ISO_IR 192"
    ) {
        return Err(bad("Choose ASCII or UTF-8 DICOM labels."));
    }
    let sop = file.uid(0x00080016)?;
    let modality = file.string(0x00080060, b"CS")?;
    if !matches!((sop, modality), (IO, "IO") | (DX, "DX" | "PX") | (CR, "CR"))
        || !matches!(file.optional(0x00080068, b"CS")?, "" | "FOR PRESENTATION")
    {
        return Err(bad(
            "Choose a dental IO or DX presentation image, or a CR image.",
        ));
    }
    let uid = file.uid(0x00080018)?;
    let study = file.uid(0x0020000d)?;
    let series = file.uid(0x0020000e)?;
    if uid == study || uid == series || study == series {
        return Err(bad("Study, series and image UIDs must be distinct."));
    }
    let name = patient_name(file.optional(0x00100010, b"PN")?)?;
    let external = label(file.optional(0x00100020, b"LO")?)?.to_owned();
    let issuer = label(file.optional(0x00100021, b"LO")?)?;
    if file.optional(0x00080005, b"CS")? != "ISO_IR 192"
        && (!name.is_ascii() || !external.is_ascii() || !issuer.is_ascii())
    {
        return Err(bad("Non-ASCII patient labels must specify UTF-8."));
    }
    let birth = day(file.optional(0x00100030, b"DA")?)?;
    if name.is_empty() && birth.is_empty() {
        return Err(bad(
            "The file must include a patient name or birth date for matching.",
        ));
    }
    let study_date = day(file.optional(0x00080020, b"DA")?)?;
    let acquired = day(file.optional(0x00080022, b"DA")?)?;
    let img = pixels::Image::read(&file)?;
    let window = img.default_window();
    let preset: Vec<_> = img
        .windows
        .iter()
        .map(|w| json!({"center":w.center,"width":w.width}))
        .collect();
    let hash = sha256_bytes(&source);
    let image = json!({
       "modality":modality,"sop_class":sop,"instance_uid":uid,"study_uid":study,"series_uid":series,
       "study_date":study_date,"image_date":if acquired.is_empty(){&study_date}else{&acquired},
       "file_sha256":hash,"source_bytes":source.len(),"explicit":file.explicit,
       "patient_key":if external.is_empty(){None}else{Some(sha256_hex(&json!([issuer,external]).to_string()))},
       "rows":img.rows,"columns":img.cols,"bits_allocated":img.allocated,"bits_stored":img.stored,
       "photometric":if img.negative{"MONOCHROME1"}else{"MONOCHROME2"},
       "center":window.center,"width":window.width,"windows":preset
    });
    let display = img.png(window, if full { 8192 } else { 512 })?;
    Ok(Decoded {
        image,
        source,
        display,
        name,
        external,
        birth,
    })
}

async fn process(v: &mut Value, full: bool) -> ApiResult<Decoded> {
    let encoded = v
        .get_mut("content_base64")
        .map(Value::take)
        .ok_or_else(|| bad("Choose a DICOM file."))?;
    let slot = SLOTS
        .acquire()
        .await
        .map_err(|_| conflict("DICOM reader is unavailable."))?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let Value::String(s) = encoded else {
            return Err(bad("Choose a DICOM file."));
        };
        if s.len() > MAX.div_ceil(3) * 4 {
            return Err(bad("Choose a DICOM file up to 5 MiB."));
        }
        decode(&s, full)
    })
    .await
    .map_err(|_| bad("Unable to read DICOM file."))?
}
fn check(c: &Connection, pid: i64, d: &Decoded) -> ApiResult<Value> {
    let p = record(c, "patients", pid)?;
    if p["status"] != "active" {
        return Err(conflict("Choose an active chart for import."));
    }
    let pname = text(&p, "name")?;
    let dob = p["dob"].as_str().unwrap_or("");
    if !d.name.is_empty() && folded(&d.name) != folded(pname) {
        return Err(bad("DICOM patient name does not match this chart."));
    }
    if !d.birth.is_empty() && !dob.is_empty() && d.birth != dob {
        return Err(bad("DICOM birth date does not match this chart."));
    }
    let dob_match = !dob.is_empty() && d.birth == dob;
    if !dob_match && d.name.is_empty() {
        return Err(bad("No comparable patient name or birth date."));
    }
    let verify_id = !dob_match || d.name.is_empty();
    if verify_id && d.external.is_empty() {
        return Err(bad(
            "Incomplete demographics require an external patient ID for manual review.",
        ));
    }
    let a = &d.image;
    let known_birth = if dob.is_empty() {
        d.birth.as_str()
    } else {
        dob
    };
    if !known_birth.is_empty()
        && ["image_date", "study_date"].iter().any(|&key| {
            a[key]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s < known_birth)
        })
    {
        return Err(bad("The image date is before the chart birth date."));
    }
    for r in list(c, INSTANCE)? {
        let b = &r["image"];
        if b["instance_uid"] == a["instance_uid"] || b["file_sha256"] == a["file_sha256"] {
            return Err(conflict("This DICOM image has already been imported."));
        }
        let keys = ["study_uid", "series_uid", "instance_uid"];
        if keys
            .iter()
            .any(|&k| keys.iter().any(|&j| j != k && b[k] == a[j]))
        {
            return Err(conflict(
                "A DICOM UID was reused for a different type of object.",
            ));
        }
        let series = b["series_uid"] == a["series_uid"];
        let study = b["study_uid"] == a["study_uid"];
        let same_id = !a["patient_key"].is_null() && a["patient_key"] == b["patient_key"];
        if (same_id || series || study) && r["patient_id"] != pid {
            return Err(conflict(
                "DICOM identifiers conflict with the existing chart assignment.",
            ));
        }
        if series && (!study || b["modality"] != a["modality"])
            || study
                && (!a["patient_key"].is_null() && !b["patient_key"].is_null() && !same_id
                    || a["study_date"] != ""
                        && b["study_date"] != ""
                        && a["study_date"] != b["study_date"])
        {
            return Err(conflict(
                "Study and series identifiers disagree with a prior import.",
            ));
        }
    }
    Ok(
        json!({"digest":sha256_hex(&json!([pid,pname,dob,a]).to_string()),"manual_id":verify_id,
             "chart_name":pname,"chart_birth":dob,"file_name":d.name,"file_birth":d.birth,"external_id":d.external}),
    )
}

async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "content_base64"])?;
    let pid = integer(&v, "patient_id")?;
    let d = process(&mut v, false).await?;
    let mut review = {
        let c = lock(&db)?;
        check(&c, pid, &d)?
    };
    review["image"] = d.image;
    review["thumbnail"] = json!(STANDARD.encode(d.display));
    Ok(Json(review))
}
async fn import(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "content_base64",
            "service_date",
            "tooth",
            "label",
            "digest",
            "confirm",
            "verified_id",
            "request_id",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let service = past_day(&v, "service_date")?;
    let d = process(&mut v, true).await?;
    v["file_sha256"] = d.image["file_sha256"].clone();
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, INSTANCE, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let review = check(&tx, pid, &d)?;
    if v["digest"] != review["digest"] {
        return Err(conflict("Preview this file again for the current chart."));
    }
    if review["manual_id"] == true && text(&v, "verified_id")? != d.external {
        return Err(bad(
            "Confirm the external patient ID against the source record.",
        ));
    }
    if d.image["image_date"] != "" && d.image["image_date"] != v["service_date"] {
        return Err(bad("Retain the date in the DICOM file."));
    }
    let service_date = text(&v, "service_date")?;
    if ["chart_birth", "file_birth"].into_iter().any(|key| {
        review[key]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s > service_date)
    }) {
        return Err(bad("The image date is before the chart birth date."));
    }
    let title = text(&v, "label")?;
    if title.len() > 140 || title.contains(['\\', '/']) || title.chars().any(char::is_control) {
        return Err(bad("Use a short image label without path separators."));
    }
    let tooth = optional(&v, "tooth")?;
    let doc = |suffix: &str, category: &str, mime: &str| {
        json!({
           "patient_id":pid,"service_date":service,"name":format!("{title}{suffix}"),
           "category":category,"media_type":mime,"dicom_uid":d.image["instance_uid"],"tooth":tooth,
        })
    };
    let raw = series::store_bytes(
        &tx,
        doc(".dcm", "DICOM source", "application/dicom"),
        &d.source,
    )?;
    let mut png = doc(" · display.png", "DICOM display", "image/png");
    png["dicom_original_id"] = raw["id"].clone();
    let display = series::store_bytes(&tx, png, &d.display)?;
    let item = create(
        &tx,
        INSTANCE,
        json!({
          "patient_id":pid,"service_date":service,"image":d.image,"original_id":raw["id"],"display_id":display["id"],
          "manual_id":review["manual_id"],"display_sha256":sha256_bytes(&d.display),
          "request_id":v["request_id"],"fingerprint":fingerprint
        }),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
