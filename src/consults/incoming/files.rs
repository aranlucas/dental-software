//! Keep original bytes separate from normal chart and patient file access
//! until a clinician confirms which chart is entitled to receive them.
use super::*;
pub(crate) const FILE: &str = "professional_attachments";

pub(super) fn stage(c: &Connection, form: &Value, input: &Value) -> ApiResult<()> {
    if input.is_null() {
        return Ok(());
    }
    let files = input
        .as_array()
        .filter(|f| f.len() <= 5)
        .ok_or_else(|| bad("Attach up to five images or documents."))?;
    let mut room = 5 * 1024 * 1024;
    let mut seen = BTreeSet::new();
    for f in files {
        object(f, &["title", "media_type", "content_base64", "taken_on"])?;
        let name = short(f, "title", 100)?;
        let day = if f["taken_on"].is_null() {
            Value::Null
        } else {
            json!(past_day(f, "taken_on")?)
        };
        let bytes = uploads::decode(f)?;
        if bytes.len() > room {
            return Err(bad("Keep the combined attachments within 5 MiB."));
        }
        room -= bytes.len();
        let digest = sha256_bytes(&bytes);
        if !seen.insert(digest.clone()) {
            return Err(bad("Remove duplicate copies of the same file."));
        }
        let r = create(
            c,
            FILE,
            json!({"form_id":form["id"],"title":name,"media_type":text(f,"media_type")?,"taken_on":day,"byte_count":bytes.len(),"digest":digest}),
        )?;
        c.execute(
            "INSERT INTO staged_uploads(id,content) VALUES(?,?)",
            params![integer(&r, "id")?, bytes],
        )?;
    }
    Ok(())
}
pub(super) fn grouped(c: &Connection) -> ApiResult<BTreeMap<i64, Vec<Value>>> {
    let mut map: BTreeMap<i64, Vec<Value>> = BTreeMap::new();
    for r in list(c, FILE)? {
        map.entry(integer(&r, "form_id")?).or_default().push(r);
    }
    Ok(map)
}

/// Make selected attachments available for ordinary patient-specific File
/// intake. Omitted files are discarded, preserving their metadata and action.
pub(super) fn resolve(
    c: &Connection,
    row: &Value,
    v: &Value,
    referral: &Value,
) -> ApiResult<Vec<Value>> {
    let files = row["files"]
        .as_array()
        .ok_or_else(|| bad("Check these files again."))?;
    let ids = match v.get("include") {
        Some(array) => array
            .as_array()
            .ok_or_else(|| bad("Review each file."))?
            .as_slice(),
        None => &[],
    };
    if !files.is_empty() && v["confirm_files"] != true {
        return Err(bad("Confirm which incoming files to keep or discard."));
    }
    if !ids.is_empty() && referral.is_null() {
        return Err(bad("A dismissed referral cannot forward files to a chart."));
    }
    let mut keep = ids
        .iter()
        .map(|id| {
            id.as_i64()
                .ok_or_else(|| bad("Choose an available attachment."))
        })
        .collect::<ApiResult<BTreeSet<_>>>()?;
    if keep.len() != ids.len() {
        return Err(bad("Choose each attachment once."));
    }
    let mut actions = vec![];
    for f in files {
        let id = integer(f, "id")?;
        let original = uploads::content(c, f)?;
        let entry = if keep.remove(&id) {
            let p = record(c, "patients", integer(referral, "patient_id")?)?;
            let link = json!({"referral_id":referral["id"],"form_id":f["form_id"],"file_id":id,"taken_on":f["taken_on"]});
            let uploaded = uploads::from_office(c, &p, f, &original, link)?;
            json!({"file_id":id,"upload_id":uploaded,"outcome":"intake"})
        } else {
            json!({"file_id":id,"outcome":"discarded"})
        };
        actions.push(entry);
        c.execute("DELETE FROM staged_uploads WHERE id=?", [id])?;
    }
    if !keep.is_empty() {
        return Err(bad("Choose only files from this referral."));
    }
    Ok(actions)
}
pub(crate) fn pending(c: &Connection, id: i64) -> ApiResult<bool> {
    let done = list(c, uploads::REVIEW)?
        .iter()
        .filter_map(|r| r["upload_id"].as_i64())
        .collect::<BTreeSet<_>>();
    Ok(list(c, uploads::UPLOAD)?.iter().any(|r| {
        r["intake"]["referral_id"] == id && r["id"].as_i64().is_some_and(|key| !done.contains(&key))
    }))
}

fn mismatch() -> ApiError {
    conflict("An incoming referral attachment does not match its intake history.")
}
pub(crate) fn verify(c: &Connection) -> ApiResult<i64> {
    let forms = list(c, FORM)?
        .iter()
        .filter_map(|f| f["id"].as_i64())
        .collect::<BTreeSet<_>>();
    let mut done = BTreeMap::new();
    for review in list(c, DECISION)? {
        let form = integer(&review, "form_id")?;
        if !forms.contains(&form) {
            return Err(mismatch());
        }
        for entry in review["files"].as_array().into_iter().flatten() {
            let id = integer(entry, "file_id")?;
            if done.insert(id, form).is_some() {
                return Err(mismatch());
            }
            if entry["outcome"] == "intake" {
                let upload = record(c, uploads::UPLOAD, integer(entry, "upload_id")?)?;
                let referral = record(c, "referrals", integer(&review, "referral_id")?)?;
                let file = record(c, FILE, id)?;
                if upload["intake"]["file_id"] != id
                    || upload["intake"]["form_id"] != form
                    || upload["digest"] != file["digest"]
                    || upload["intake"]["referral_id"] != referral["id"]
                    || upload["patient_id"] != referral["patient_id"]
                    || referral["origin"]["form_id"] != form
                {
                    return Err(mismatch());
                }
            } else if entry["outcome"] != "discarded" || !entry["upload_id"].is_null() {
                return Err(mismatch());
            }
        }
    }
    let reviewed = list(c, DECISION)?
        .iter()
        .filter_map(|s| s["form_id"].as_i64())
        .collect::<BTreeSet<_>>();
    let mut count = 0;
    for f in list(c, FILE)? {
        let form = integer(&f, "form_id")?;
        if !forms.contains(&form) {
            return Err(mismatch());
        }
        if reviewed.contains(&form) {
            if done.remove(&integer(&f, "id")?) != Some(form) {
                return Err(mismatch());
            }
        } else {
            uploads::content(c, &f)?;
            count += 1;
        }
    }
    if !done.is_empty() {
        return Err(mismatch());
    }
    Ok(count)
}
