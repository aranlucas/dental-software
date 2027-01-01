//! Build the patient-visible contents from an explicit selection. Only
//! approved image/PDF originals, measurement values and the clinician's
//! signed narrative are eligible. Keep review instructions and chart names
//! out of the exported manifest.
use super::*;
pub(super) struct Packet {
    pub(super) manifest: Value,
    pub(super) files: Vec<(String, Vec<u8>)>,
    pub(super) digest: String,
}
fn chart(c: &Connection, pid: i64, entry: &Value) -> ApiResult<Value> {
    object(entry, &["id", "revision"])?;
    let id = integer(entry, "id")?;
    let exam = on_patient(c, pid, "perio_exams", id)?;
    workflow::check_revision(&exam, entry)?;
    if exam["status"] != "final"
        || list(c, "perio_exams")?
            .iter()
            .any(|r| r["corrects_id"] == id)
    {
        return Err(conflict(
            "Select the latest finalized periodontal exam. Review any corrections first.",
        ));
    }
    let teeth=exam["teeth"].as_array().into_iter().flatten().map(|t|{
   let status=if t["missing"]==true{"missing"}else if t["skip_reason"].as_str().is_some_and(|v|!v.is_empty()){"skipped"}else{"charted"};
   json!({"tooth":t["tooth"],"status":status,"mobility":t["mobility"],"furcation":t["furcation"],"implant":t["implant"],"sites":t["sites"]})
 }).collect::<Vec<_>>();
    Ok(
        json!({"date":exam["exam_date"],"provider":exam["provider"],"margin_convention":exam["margin_convention"],"teeth":teeth}),
    )
}
fn narrative(c: &Connection, pid: i64, entry: &Value) -> ApiResult<String> {
    object(entry, &["text", "note_id", "last_id"])?;
    let body = text(entry, "text")?;
    if body.chars().count() > 4000
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(bad("Enter a focused narrative up to 4,000 characters."));
    }
    if !entry["note_id"].is_null() {
        let id = integer(entry, "note_id")?;
        let note = on_patient(c, pid, "signed_notes", id)?;
        let events = list(c, "note_endorsements")?
            .into_iter()
            .filter(|e| e["signed_note_id"] == id)
            .collect::<Vec<_>>();
        if events.last().map(|e| &e["id"]).unwrap_or(&Value::Null) != &entry["last_id"]
            || note["reviewer"].is_object() && !events.iter().any(|e| e["action"] == "cosign")
        {
            return Err(conflict(
                "Review the latest signed note, endorsements and any pending co-signature.",
            ));
        }
    } else if !entry["last_id"].is_null() {
        return Err(bad("Select the source note."));
    }
    Ok(body.to_owned())
}
fn documents(
    c: &Connection,
    pid: i64,
    input: &Value,
    types: &mut BTreeSet<String>,
    files: &mut Vec<(String, Vec<u8>)>,
) -> ApiResult<Vec<Value>> {
    let list = input
        .as_array()
        .filter(|a| a.len() <= 10)
        .ok_or_else(|| bad("Choose up to ten files."))?;
    let mut output = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for (i, entry) in list.iter().enumerate() {
        object(entry, &["document_id", "revision", "kind"])?;
        let kind = text(entry, "kind")?;
        choice(entry, "kind", &["radiograph", "photo", "document", "eob"])?;
        let id = integer(entry, "document_id")?;
        let d = on_patient(c, pid, "documents", id)?;
        workflow::check_revision(&d, entry)?;
        let ext = match text(&d, "media_type")? {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "application/pdf" if matches!(kind, "document" | "eob") => "pdf",
            _ => {
                return Err(bad(
                    "Choose a PNG or JPEG for image evidence. Only supporting documents and EOBs can be PDFs.",
                ));
            }
        };
        let bytes = sharing::file(c, id, &d)?;
        total += bytes.len();
        if total > 20 * 1024 * 1024 {
            return Err(bad("Choose up to 20 MiB of documents."));
        }
        let hash = sha256_bytes(&bytes);
        if !seen.insert(hash.clone()) {
            return Err(bad("Select each unique original once."));
        }
        let name = format!("files/{:02}-{kind}.{ext}", i + 1);
        output.push(json!({"path":name,"kind":kind,"date":d["service_date"],"media_type":d["media_type"],"byte_count":bytes.len(),"sha256":hash}));
        types.insert(kind.to_owned());
        files.push((name, bytes));
    }
    Ok(output)
}
pub(super) fn build(c: &Connection, r: &Value, v: &Value) -> ApiResult<Packet> {
    object(v, &["documents", "perio", "narrative"])?;
    let pid = integer(r, "patient_id")?;
    let p = record(c, "patients", pid)?;
    let mut types = BTreeSet::new();
    let mut files = Vec::new();
    let docs = documents(c, pid, &v["documents"], &mut types, &mut files)?;
    let perio = if !v["perio"].is_null() {
        types.insert("perio".to_owned());
        chart(c, pid, &v["perio"])?
    } else {
        Value::Null
    };
    let story = if !v["narrative"].is_null() {
        types.insert("narrative".to_owned());
        json!(narrative(c, pid, &v["narrative"])?)
    } else {
        Value::Null
    };
    if types != categories(&r["needs"])? {
        return Err(bad(
            "Include every requested type and only the requested types. Ask billing to revise the request if needed.",
        ));
    }
    let lines = r["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| json!({"code":l["code"],"tooth":l["tooth"],"surfaces":l["surfaces"]}))
        .collect::<Vec<_>>();
    let manifest = json!({"claim_id":r["claim_id"],"service_date":r["service_date"],"patient":p["name"],"dob":p["dob"],
 "procedures":lines,"documents":docs,"perio":perio,"narrative":story});
    let digest = sha256_hex(&json!([v, manifest]).to_string());
    Ok(Packet {
        manifest,
        files,
        digest,
    })
}
