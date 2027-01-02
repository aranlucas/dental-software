use super::*;
use std::collections::BTreeMap;

struct Range {
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
}
impl Range {
    fn parse(set: &Value) -> ApiResult<Self> {
        let parse = |key: &str| match optional(set, key)? {
            "" => Ok(None),
            s => canonical_day(s).map(Some),
        };
        let range = Self {
            start: parse("from")?,
            end: parse("to")?,
        };
        if range.start.zip(range.end).is_some_and(|(s, e)| s > e) {
            return Err(bad("Check the order of the two dates"));
        }
        Ok(range)
    }
    fn includes(&self, day: NaiveDate) -> bool {
        self.start.is_none_or(|d| d <= day) && self.end.is_none_or(|d| day <= d)
    }
}
fn fields(source: &Value, keys: &[&str]) -> Value {
    let mut map = serde_json::Map::new();
    for key in keys {
        if let Some(value) = source.get(key).filter(|x| !x.is_null() && *x != "") {
            map.insert(key.to_string(), value.clone());
        }
    }
    Value::Object(map)
}
fn ids(set: &Value, key: &str) -> ApiResult<BTreeSet<i64>> {
    let values = set[key]
        .as_array()
        .filter(|a| a.len() <= 10000)
        .ok_or_else(|| bad("Choose a list of record identifiers"))?;
    let mut ids = BTreeSet::new();
    for value in values {
        if !value.as_i64().is_some_and(|n| n > 0 && ids.insert(n)) {
            return Err(bad("Use each valid record identifier once"));
        }
    }
    Ok(ids)
}

fn original(
    c: &Connection,
    doc: &Value,
    budget: &mut usize,
    files: &mut Vec<File>,
) -> ApiResult<Value> {
    let id = integer(doc, "id")?;
    let ext = match text(doc, "media_type")? {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "application/dicom" => "dcm",
        _ => return Err(bad("Unsupported original file type")),
    };
    let data=c.query_row("SELECT content FROM files WHERE id=? AND media_type=? AND length(content) BETWEEN 1 AND ?",params![id,text(doc,"media_type")?,*budget as i64],|r|r.get::<_,Vec<u8>>(0)).optional()?.ok_or_else(||bad("Original unavailable or over the 48 MiB limit. Review the files or make smaller copies."))?;
    if doc["byte_count"]
        .as_u64()
        .is_some_and(|n| n != data.len() as u64)
    {
        return Err(conflict("File size changed. Check the original."));
    }
    *budget -= data.len();
    let path = format!("originals/record-{id}.{ext}");
    let mut meta = fields(
        doc,
        &[
            "name",
            "category",
            "media_type",
            "tooth",
            "description",
            "notes",
        ],
    );
    meta["file"] = json!(path);
    meta["bytes"] = json!(data.len());
    meta["sha256"] = json!(sha256_bytes(&data));
    files.push((path, data));
    Ok(meta)
}
pub(super) fn build(c: &Connection, set: &Value) -> ApiResult<Packet> {
    object(
        set,
        &[
            "patient_id",
            "recipient",
            "purpose",
            "from",
            "to",
            "sections",
            "document_ids",
            "exclude",
        ],
    )?;
    for k in ["recipient", "purpose"] {
        let value = text(set, k)?;
        if value.len() > 240 || value.chars().any(char::is_control) {
            return Err(bad("Use a short recipient and reason"));
        }
    }
    let pid = integer(set, "patient_id")?;
    let patient = record(c, "patients", pid)?;
    let mut groups = BTreeSet::new();
    for group in set["sections"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Select at least one section"))?
    {
        if !group
            .as_str()
            .is_some_and(|label| GROUPS.contains(&label) && groups.insert(label))
        {
            return Err(bad("Select each available section once"));
        }
    }
    let range = Range::parse(set)?;
    let mut docs = ids(set, "document_ids")?;
    if docs.is_empty() == groups.contains("originals") || docs.len() > 100 {
        return Err(bad("Choose 1–100 originals only when including files"));
    }
    let mut exclude = ids(set, "exclude")?;
    let mut entries = vec![];
    let mut files = vec![];
    let mut budget = LIMIT;
    let mut counts = BTreeMap::new();
    for group in &groups {
        counts.insert(*group, 0_usize);
    }
    let mut add = |group: &str, id: i64, date: &str, kind: &str, value: Value| {
        if let Some(n) = counts.get_mut(group) {
            *n += 1;
            entries.push(json!({"section":group,"id":id,"kind":kind,"date":date,"record":value}));
        }
    };
    if groups.contains("details") {
        add(
            "details",
            pid,
            "Current",
            "contact_details",
            fields(
                &patient,
                &[
                    "preferred_name",
                    "phone",
                    "mobile_phone",
                    "home_phone",
                    "work_phone",
                    "email",
                    "address",
                    "address2",
                    "city",
                    "region",
                    "postal_code",
                    "language",
                    "contact_preference",
                    "primary_provider",
                    "secondary_provider",
                ],
            ),
        );
    }
    if groups.contains("medical") {
        add(
            "medical",
            pid,
            "Current",
            "medical_alerts",
            fields(&patient, &["medical_alerts"]),
        );
    }
    if ["medical", "clinical", "periodontal"]
        .iter()
        .any(|x| groups.contains(x))
    {
        for mut event in clinical_history::copy_events(
            c,
            pid,
            range.start.map(|d| d.to_string()),
            range.end.map(|d| d.to_string()),
        )? {
            let id = integer(&event, "id")?;
            let kind = text(&event, "kind")?.to_owned();
            // A procedure consent belongs only to the separately selected Forms
            // section. Each signature is attached to its form there.
            if kind == consents::coverage::HISTORY {
                continue;
            }
            let group = match kind.as_str() {
                "health_reviews" | "list_reviews" | "medical_entries" => "medical",
                "perio_exams" => "periodontal",
                _ => "clinical",
            };
            if !groups.contains(group) || exclude.remove(&id) {
                continue;
            }
            if let Some(record) = event["record"].as_object_mut() {
                if kind == "examinations" {
                    record.remove("medical_snapshot");
                }
                if kind == consults::REVIEW
                    && let Some(detail) = record.get_mut("detail").and_then(Value::as_object_mut)
                {
                    detail.remove("document");
                }
                if kind == prior::ENTRY {
                    record.remove("document_name");
                    record.remove("referral_contact");
                }
            }
            add(
                group,
                id,
                text(&event, "date")?,
                &kind,
                event["record"].clone(),
            );
        }
    }
    for (group, kind, day_key) in [
        ("forms", "patient_forms", "finalized_at"),
        ("visits", "appointments", "start"),
        ("messages", "communications", "created_at"),
        ("account", "ledger", "service_date"),
        ("originals", "documents", "service_date"),
    ] {
        if !groups.contains(group) {
            continue;
        }
        for record in patient_records(c, kind, pid)? {
            if record["patient_id"] != pid {
                continue;
            }
            let id = integer(&record, "id")?;
            if kind == "patient_forms" && record["status"] != "final"
                || kind == "communications" && record["channel"] != "portal"
                || kind == "documents" && !docs.contains(&id)
            {
                continue;
            }
            let day = record[day_key]
                .as_str()
                .or_else(|| record["created_at"].as_str())
                .and_then(clinical_history::clinical_day)
                .ok_or_else(|| bad("Invalid date in the selected record"))?;
            if !range.includes(day) {
                continue;
            }
            if kind != "documents" && exclude.remove(&id) {
                continue;
            }
            let line = match kind {
                "patient_forms" => {
                    forms::verify(&record)?;
                    let mut selected = fields(
                        &record,
                        &[
                            "template_snapshot",
                            "translation",
                            "consent",
                            "answers",
                            "signature",
                            "finalized_at",
                            "sha256",
                            "status",
                            "correction",
                            "patient_snapshot",
                        ],
                    );
                    if record.get("consent").is_some() {
                        selected["consent_history"] =
                            json!(consents::signatures::history(c, &record)?);
                    }
                    selected
                }
                "appointments" => fields(
                    &record,
                    &[
                        "start",
                        "end",
                        "status",
                        "provider",
                        "reason",
                        "operatory",
                        "confirmation",
                    ],
                ),
                "communications" => {
                    fields(&record, &["subject", "direction", "body", "created_at"])
                }
                // Free-text ledger descriptions can identify the other party in a
                // household transfer. Never include that text or payment references.
                "ledger" => fields(
                    &record,
                    &[
                        "kind",
                        "amount_cents",
                        "payment_method",
                        "service_date",
                        "procedure_id",
                        "provider",
                    ],
                ),
                "documents" => {
                    docs.remove(&id);
                    original(c, &record, &mut budget, &mut files)?
                }
                _ => unreachable!(),
            };
            add(group, id, &day.to_string(), kind, line);
        }
    }
    if !docs.is_empty() {
        return Err(bad(
            "Each selected original must belong to this patient and date range",
        ));
    }
    if !exclude.is_empty() {
        return Err(bad(
            "Check each omitted record against this patient, date range and sections",
        ));
    }
    if entries.is_empty() || entries.len() > 10000 {
        return Err(bad(
            "Choose from 1 to 10,000 records. Review the dates and sections.",
        ));
    }
    entries.sort_by(|a, b| {
        a["section"]
            .as_str()
            .cmp(&b["section"].as_str())
            .then(b["date"].as_str().cmp(&a["date"].as_str()))
            .then(b["id"].as_i64().cmp(&a["id"].as_i64()))
    });
    let office = list(c, "office_profiles")?
        .pop()
        .map(|p| fields(&p, &["name", "phone", "address", "email"]))
        .unwrap_or_else(|| json!({"name":"Northstar Dental"}));
    let view = json!({"format":"enamel-patient-record-v1","office":office,"patient":fields(&patient,&["id","name","dob"]),"sections":set["sections"],"omitted_count":set["exclude"].as_array().map(Vec::len),"from":range.start,"to":range.end,"original_bytes":LIMIT-budget,"counts":counts,"entries":entries});
    let encoded = view.to_string();
    if encoded.len() > 8 * 1024 * 1024 {
        return Err(bad("Narrow the selection. Record details exceed 8 MiB."));
    }
    let digest = sha256_hex(&format!("{}\n{encoded}", set));
    Ok(Packet {
        view,
        files,
        digest,
    })
}
