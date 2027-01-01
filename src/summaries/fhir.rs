//! Export the exact, reviewed patient projection as a local base FHIR R4
//! document. No network endpoint, terminology lookup or coding inference.
use super::*;
use chrono::TimeZone;
mod care;
mod document;
mod observations;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/summaries/structured", post(structured))
        .route(
            "/summary-export.js",
            asset(
                "text/javascript",
                include_str!("../../static/summary-export.js"),
            ),
        )
}
fn uuid() -> String {
    let mut bytes = rand::random::<[u8; 16]>();
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let s = format!("{:032x}", u128::from_be_bytes(bytes));
    format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    )
}
fn narrative(s: &str) -> Value {
    let body = s
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace("\r\n", "\n")
        .replace(['\r', '\n'], "<br/>");
    json!({"status":"generated","div":format!("<div xmlns=\"http://www.w3.org/1999/xhtml\"><p>{body}</p></div>")})
}
fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}
fn words(values: &[&str]) -> String {
    values
        .iter()
        .copied()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
fn local(s: &str) -> ApiResult<String> {
    let value = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .map_err(|_| bad("Check the date and time in the signed copy."))?;
    Ok(Local.from_local_datetime(&value).single().ok_or_else(||bad("A time is ambiguous in this practice time zone. Review the recorded date and time."))?.to_rfc3339())
}
fn concept(system: &str, code: &str) -> Value {
    json!({"coding":[{"system":system,"code":code}]})
}
fn plain(v: &Value) -> bool {
    match v {
        Value::String(s) => s.chars().all(|c| {
            (!c.is_control() || matches!(c, '\n' | '\t' | '\r'))
                && !matches!(c, '\u{fffe}' | '\u{ffff}')
        }),
        Value::Object(map) => map.values().all(plain),
        Value::Array(a) => a.iter().all(plain),
        _ => true,
    }
}
#[derive(Default)]
struct Part {
    entries: Vec<Value>,
    lines: Vec<String>,
}
impl Part {
    fn push(&mut self, entry: Value, label: String) {
        self.entries.push(entry);
        self.lines.push(label);
    }
    fn add(self, book: &mut Book, title: &str, empty: &str) {
        let body = if self.lines.is_empty() {
            empty.to_owned()
        } else {
            self.lines.join("\n")
        };
        let mut part = json!({"title":title,"text":narrative(&body)});
        if !self.entries.is_empty() {
            part["entry"] = json!(self.entries)
        }
        book.sections.push(part);
    }
}
struct Book {
    ids: Vec<String>,
    entries: Vec<Value>,
    sections: Vec<Value>,
    patient: Value,
    encounter: Option<Value>,
}
impl Book {
    fn add(&mut self, kind: &str, mut resource: Value, label: &str) -> Value {
        if self.entries.len() >= self.ids.len() {
            self.ids.push(uuid());
        }
        let id = &self.ids[self.entries.len()];
        let url = format!("urn:uuid:{id}");
        resource["id"] = json!(id);
        resource["resourceType"] = json!(kind);
        resource["text"] = narrative(label);
        self.entries
            .push(json!({"fullUrl":url,"resource":resource}));
        json!({"reference":url})
    }
    fn note(&mut self, title: &str, body: &str) {
        if !body.is_empty() {
            let mut p = Part::default();
            p.lines.push(body.to_string());
            p.add(self, title, "");
        }
    }
}
fn private_text<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    let s = text(v, k)?;
    if s.chars().count() > 240 || s.chars().any(char::is_control) {
        return Err(bad("Enter a short recipient and purpose."));
    }
    Ok(s)
}
async fn structured(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "summary_id",
            "source_digest",
            "recipient",
            "purpose",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (pid, id) = (integer(&v, "patient_id")?, integer(&v, "summary_id")?);
    let s = current(&tx, pid, id)?;
    if v["source_digest"] != s["source_digest"] {
        return Err(stale());
    }
    let recipient = private_text(&v, "recipient")?;
    let purpose = private_text(&v, "purpose")?;
    let mut entry = json!({"action":"structured","patient_id":pid,"summary_id":id,"recipient":recipient,"purpose":purpose});
    auth::permissions::guard(&tx, EVENT, None, &entry)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    let (identity, instant, ids) = if let Some(old) = &prior {
        (
            text(old, "document_id")?.to_owned(),
            text(old, "assembled_at")?.to_owned(),
            serde_json::from_value::<Vec<String>>(old["resource_ids"].clone())
                .map_err(|_| stale())?,
        )
    } else {
        (
            uuid(),
            Utc::now().to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
            vec![],
        )
    };
    let (bundle, resource_ids) = document::assemble(&patient_view(&s), &identity, &instant, ids)?;
    let compact = bundle.to_string();
    if compact.len() > 4_000_000 || resource_ids.len() > 2000 {
        return Err(bad("Narrow the history before saving a structured file."));
    }
    let digest = sha256_hex(&compact);
    if let Some(old) = prior {
        if old["content_hash"] != digest {
            return Err(conflict(
                "The file format changed. Prepare and review a new export.",
            ));
        }
    } else {
        entry["content_hash"] = json!(digest);
        entry["document_id"] = json!(identity);
        entry["assembled_at"] = json!(instant);
        entry["resource_ids"] = json!(resource_ids);
        entry["request_id"] = v["request_id"].clone();
        entry["fingerprint"] = json!(fp);
        create(&tx, EVENT, entry)?;
    }
    audit(&tx, "export_fhir_document", COPY, id)?;
    tx.commit()?;
    Ok(Json(bundle))
}
