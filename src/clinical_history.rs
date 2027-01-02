//! Patient-isolated, date-filtered clinical timeline.
use super::*;
use axum::extract::Query;
use serde::Deserialize;
mod sites;

#[derive(Deserialize)]
pub(super) struct HistoryQuery {
    date_from: Option<String>,
    date_to: Option<String>,
    kind: Option<String>,
    teeth: Option<String>,
    q: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}
fn filter_date(value: &Option<String>) -> ApiResult<Option<NaiveDate>> {
    value
        .as_ref()
        .map(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| bad("Invalid history date")))
        .transpose()
}
/// Entered dates are already local. Recorded times are stored in UTC.
pub(super) fn clinical_day(value: &str) -> Option<NaiveDate> {
    if let Ok(at) = chrono::DateTime::parse_from_rfc3339(value) {
        return Some(at.with_timezone(&Local).date_naive());
    }
    NaiveDate::parse_from_str(value.get(..10)?, "%Y-%m-%d").ok()
}
pub(super) async fn history(
    State(db): State<Db>,
    Path(id): Path<i64>,
    Query(q): Query<HistoryQuery>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let events = collect(&c, id, &q)?;
    audit(&c, "read_history", "patients", id)?;
    let total = events.len();
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(100);
    Ok(Json(
        json!({"patient_id":id,"total":total,"offset":offset,"limit":limit,"events":events.into_iter().skip(offset).take(limit).collect::<Vec<_>>()}),
    ))
}

fn collect(c: &Connection, id: i64, q: &HistoryQuery) -> ApiResult<Vec<Value>> {
    let from = filter_date(&q.date_from)?;
    let to = filter_date(&q.date_to)?;
    if from.zip(to).is_some_and(|(a, b)| a > b) {
        return Err(bad("History start must not follow end"));
    }
    let kinds = [
        "procedures",
        prior::ENTRY,
        prior::REVIEW,
        "notes",
        "signed_notes",
        cases::decisions::RECEIPT,
        cases::decisions::REVIEW,
        consents::coverage::HISTORY,
        aftercare::LETTER,
        summaries::COPY,
        diagnosis::REVIEW,
        "note_endorsements",
        "image_series",
        "tooth_findings",
        "perio_exams",
        "health_reviews",
        "medical_entries",
        "list_reviews",
        "examinations",
        "exam_addenda",
        "referrals",
        consults::REVIEW,
        "specialty_records",
        instruments::visits::EVENT,
        screenings::EXAM,
        tissue::EXAM,
        tissue::TRACK,
        pathology::EVENT,
        surgery::EVENT,
        surgery::FOLLOW,
        callbacks::ENTRY,
        endo::EVENT,
        "implant_events",
        "prosthetic_events",
        "vital_signs",
        "rx_history",
        "ortho_plans",
        "ortho_visits",
    ];
    if q.kind
        .as_ref()
        .is_some_and(|k| !kinds.contains(&k.as_str()))
    {
        return Err(bad("Unknown clinical history kind"));
    }
    let limit = q.limit.unwrap_or(100);
    if !(1..=200).contains(&limit) {
        return Err(bad("History limit must be 1–200"));
    }
    let mut scope = sites::Filter::parse(q.teeth.as_deref())?;
    let needle = q.q.as_deref().unwrap_or_default().trim().to_lowercase();
    if needle.len() > 500 {
        return Err(bad("History search must be at most 500 bytes"));
    }
    record(c, "patients", id)?;
    let mut events = Vec::new();
    let reviewed = prior::latest(c, id)?;
    let replacements = patient_records(c, "vital_signs", id)?
        .into_iter()
        .filter(|v| v["patient_id"] == id)
        .filter_map(|r| Some((r["supersedes_id"].as_i64()?, r["id"].clone())))
        .collect::<std::collections::BTreeMap<_, _>>();
    let rx_changes = patient_records(c, "rx_history", id)?
        .into_iter()
        .filter(|r| r["patient_id"] == id)
        .filter_map(|r| Some((r["previous_id"].as_i64()?, r["id"].clone())))
        .collect::<std::collections::BTreeMap<_, _>>();
    for kind in kinds {
        let requested = q.kind.as_deref().is_none_or(|k| k == kind);
        if !requested && !scope.parent(kind, q.kind.as_deref()) {
            continue;
        }
        let items = if kind == consents::coverage::HISTORY {
            consents::coverage::Index::load(c, id)?.timeline()?
        } else {
            patient_records(c, kind, id)?
        };
        let retracted: std::collections::BTreeMap<_, _> = items
            .iter()
            .filter(|v| {
                kind == instruments::visits::EVENT
                    && v["patient_id"] == id
                    && v["action"] == "retracted"
            })
            .filter_map(|r| Some((r["prior_id"].as_i64()?, r["id"].clone())))
            .collect();
        let signed_events = matches!(
            kind,
            "prosthetic_events"
                | "implant_events"
                | endo::EVENT
                | surgery::EVENT
                | surgery::FOLLOW
                | pathology::EVENT
                | tissue::EXAM
                | screenings::EXAM
        );
        let changes = items
            .iter()
            .filter(|i| signed_events && i["patient_id"] == id)
            .filter_map(|i| Some((i["supersedes_id"].as_i64()?, i["id"].clone())))
            .collect::<std::collections::BTreeMap<_, _>>();
        let replaced_findings = items
            .iter()
            .filter(|f| kind == "tooth_findings" && f["patient_id"] == id)
            .flat_map(|f| dentition::previous(f).map(move |prior| (prior, f["id"].clone())))
            .collect::<std::collections::BTreeMap<_, _>>();
        for mut item in items {
            if item["patient_id"] != id || kind == "image_series" && item["status"] != "final" {
                continue;
            }
            let matched = scope.index(kind, &item);
            if !requested || (scope.enabled() && matched.is_empty()) {
                continue;
            }
            if kind == summaries::COPY {
                item.as_object_mut().unwrap().retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "id" | "patient_id"
                            | "title"
                            | "provider"
                            | "service_date"
                            | "appointment_id"
                            | "created_at"
                            | "recorded_by"
                            | "document"
                            | "status"
                            | "previous_id"
                            | "replacement_id"
                    )
                });
            }
            if kind == cases::decisions::RECEIPT {
                cases::decisions::project(&mut item);
            }
            if kind == prior::ENTRY {
                let last = reviewed.get(&integer(&item, "id")?);
                item["status"] = last
                    .map(|r| r["status"].clone())
                    .unwrap_or(json!("needs_review"));
                item["display_on_chart"] =
                    json!(last.is_some_and(|r| r["display_on_chart"] == true));
                for key in ["import_key", "import_source", "request"] {
                    item.as_object_mut().unwrap().remove(key);
                }
            } else if kind == prior::REVIEW {
                item.as_object_mut().unwrap().remove("request");
            }
            if matches!(
                kind,
                diagnosis::REVIEW
                    | aftercare::LETTER
                    | "ortho_plans"
                    | "ortho_visits"
                    | surgery::EVENT
                    | pathology::EVENT
                    | tissue::EXAM
                    | screenings::EXAM
                    | tissue::TRACK
                    | surgery::FOLLOW
                    | endo::EVENT
                    | "implant_events"
                    | "prosthetic_events"
                    | "vital_signs"
                    | "rx_history"
            ) {
                for key in ["request_id", "fingerprint"] {
                    item.as_object_mut().unwrap().remove(key);
                }
            }
            if kind == "tooth_findings"
                && let Some(replacement) = replaced_findings.get(&integer(&item, "id")?)
            {
                item["status"] = json!("superseded");
                item["replacement_id"] = replacement.clone();
            }
            if kind == instruments::visits::EVENT {
                let mut status = "signed";
                if item["action"] == "retracted" {
                    status = "retracted"
                } else if let Some(r) = retracted.get(&integer(&item, "id")?) {
                    status = "superseded";
                    item["replacement_id"] = r.clone();
                }
                item["status"] = json!(status);
                for field in [
                    "prior_id",
                    "batch_id",
                    "reason",
                    "request_id",
                    "fingerprint",
                ] {
                    item.as_object_mut().unwrap().remove(field);
                }
            }
            if signed_events {
                if let Some(next) = changes.get(&integer(&item, "id")?) {
                    item["status"] = json!("superseded");
                    item["replacement_id"] = next.clone();
                } else {
                    item["status"] = json!(if item["void"] == true {
                        "void"
                    } else {
                        "signed"
                    });
                }
            }
            if kind == "rx_history" {
                if let Some(next) = rx_changes.get(&integer(&item, "id")?) {
                    item["status"] = json!("superseded");
                    item["replacement_id"] = next.clone();
                }
                item["record_type"] = json!("Fictional history only · Invalid for dispensing");
                item["pharmacy_name"] = item["pharmacy"]["name"].clone();
                for k in ["directions", "days", "quantity", "refills", "substitution"] {
                    item[k] = item["medication"][k].clone();
                }
            }
            if kind == "vital_signs"
                && let Some(next) = replacements.get(&integer(&item, "id")?)
            {
                item["status"] = json!("superseded");
                item["replacement_id"] = next.clone();
            }
            if kind == "examinations"
                && let Some(next) = item["vital_id"].as_i64().and_then(|i| replacements.get(&i))
            {
                item["vital_correction_id"] = next.clone();
            }
            let value = match kind {
                prior::ENTRY => &item["service_date"],
                "tooth_findings" => &item["observed_date"],
                "perio_exams" | "examinations" => &item["exam_date"],
                "health_reviews" => &item["reviewed_on"],
                diagnosis::REVIEW
                | "rx_history"
                | "vital_signs"
                | instruments::visits::EVENT
                | surgery::EVENT
                | surgery::FOLLOW
                | callbacks::ENTRY
                | screenings::EXAM
                | tissue::TRACK
                | tissue::EXAM
                | pathology::EVENT
                | endo::EVENT
                | "implant_events"
                | "prosthetic_events"
                | "ortho_plans"
                | "ortho_visits"
                | "specialty_records"
                | "signed_notes"
                | summaries::COPY
                | aftercare::LETTER
                | "image_series"
                | "medical_entries"
                | "list_reviews" => &item["service_date"],
                "procedures" if item["status"] == "completed" => &item["completed_at"],
                _ => &item["created_at"],
            };
            let day = value
                .as_str()
                .and_then(clinical_day)
                .ok_or_else(|| bad("Stored clinical date is invalid"))?;
            if from.is_some_and(|x| day < x) || to.is_some_and(|x| day > x) {
                continue;
            }
            let search = [
                "title",
                "canal_summary",
                "test_summary",
                "surgery_summary",
                "service_summary",
                "form_summary",
                "endo_details",
                "selected",
                "reaction",
                "severity",
                "component",
                "label",
                "arch",
                "coverage",
                "material",
                "shade",
                "maker",
                "replacement_reason",
                "laboratory",
                "manufacturer",
                "system",
                "serial",
                "batch",
                "udi",
                "supplier",
                "action",
                "goals",
                "assistant",
                "visit_type",
                "upper",
                "lower",
                "appliance",
                "elastics",
                "hygiene",
                "cooperation",
                "aligners",
                "pharmacy_name",
                "directions",
                "review_note",
                "purpose",
                "measurements",
                "vital_reading",
                "context",
                "arm",
                "position",
                "route",
                "follow_up",
                "next_steps",
                "transfer_from",
                "exam_type",
                "subjective",
                "objective",
                "assessment",
                "plan",
                "allergies",
                "conditions",
                "medications",
                "contact",
                "specialty",
                "reason",
                "record_type",
                "source",
                "reference",
                "description",
                "body",
                "note",
                "notes",
                "provider",
                "secondary_provider",
                "tooth",
                "finding",
                "code",
            ]
            .iter()
            .filter_map(|key| item[*key].as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
            if !needle.is_empty() && !search.contains(&needle) {
                continue;
            }
            let mut event = json!({"kind":kind,"id":item["id"],"date":day.to_string(),"recorded_at":item["created_at"],"record":item});
            if scope.enabled() {
                event["matched_teeth"] = json!(matched);
            }
            events.push(event);
        }
    }
    events.sort_by(|a, b| {
        b["date"]
            .as_str()
            .cmp(&a["date"].as_str())
            .then(b["id"].as_i64().cmp(&a["id"].as_i64()))
    });
    Ok(events)
}

/// One locked read, with no pagination or financial provenance in the print snapshot.
pub(super) async fn print_snapshot(
    State(db): State<Db>,
    Path(id): Path<i64>,
    Query(q): Query<HistoryQuery>,
) -> ApiResult<Json<Value>> {
    if q.offset.is_some() || q.limit.is_some() {
        return Err(bad("Print snapshots do not accept pagination"));
    }
    let c = lock(&db)?;
    let patient = record(&c, "patients", id)?;
    let events = projected(&c, id, &q)?;
    audit(&c, "prepare_history_print", "patients", id)?;
    Ok(Json(json!({
        "patient":{"id":id,"name":patient["name"],"dob":patient["dob"]},
        "generated_at":Utc::now().to_rfc3339(),
        "filters":{"date_from":q.date_from,"date_to":q.date_to,"kind":q.kind,"q":q.q,"teeth":q.teeth},
        "total":events.len(),"events":events
    })))
}

fn projected(c: &Connection, id: i64, q: &HistoryQuery) -> ApiResult<Vec<Value>> {
    let mut events = collect(c, id, q)?;
    if events.len() > 10000 {
        return Err(bad(
            "More than 10000 matching records; narrow the print filters",
        ));
    }
    for event in &mut events {
        let item = &event["record"];
        let fields: &[&str] = match event["kind"].as_str().unwrap_or_default() {
            consents::coverage::HISTORY => &[
                "form_id",
                "title",
                "version",
                "action",
                "status",
                "source",
                "service_summary",
                "tooth_numbers",
                "case_id",
                "appointment_id",
                "correction_of",
                "retracts",
                "created_at",
            ],
            cases::decisions::RECEIPT | cases::decisions::REVIEW => &[
                "case_id",
                "title",
                "status",
                "decision_status",
                "source",
                "selected",
                "method",
                "signed_at",
                "recorded_by",
            ],
            prior::ENTRY => &[
                "service_date",
                "record_type",
                "code",
                "tooth",
                "surfaces",
                "description",
                "body",
                "provider",
                "source",
                "reference",
                "status",
                "display_on_chart",
                "document_id",
                "document_name",
                "referral_id",
                "referral_contact",
                "replaces_id",
                "correction_reason",
                "recorded_by",
            ],
            prior::REVIEW => &[
                "prior_id",
                "status",
                "display_on_chart",
                "reason",
                "replacement_id",
                "recorded_by",
            ],
            "procedures" => &[
                "code",
                "description",
                "tooth",
                "surfaces",
                "provider",
                "status",
                "completed_at",
            ],
            "notes" => &["body"],
            "image_series" => &[
                "title",
                "provider",
                "service_date",
                "appointment_id",
                "body",
                "recorded_by",
                "document_ids",
                "previous_id",
                "reason",
            ],
            diagnosis::REVIEW => &[
                "service_date",
                "codes",
                "services",
                "action",
                "provider",
                "notes",
                "reason",
                "exam_id",
                "note_id",
                "description",
                "recorded_by",
            ],
            summaries::COPY => &[
                "title",
                "provider",
                "service_date",
                "appointment_id",
                "previous_id",
                "replacement_id",
                "status",
                "document",
                "recorded_by",
            ],
            aftercare::LETTER => &[
                "title",
                "language",
                "body",
                "provider",
                "service_date",
                "status",
                "procedure_ids",
                "previous_id",
                "replacement_id",
                "recorded_by",
            ],
            "signed_notes" => &[
                "tooth_numbers",
                "secondary_provider",
                "title",
                "body",
                "procedure_ids",
                "provider",
                "recorded_by",
                "appointment_id",
                "service_date",
            ],
            "note_endorsements" => &["body", "signed_note_id", "recorded_by", "action"],
            "medical_entries" => &[
                "rx_history_id",
                "title",
                "description",
                "code",
                "status",
                "body",
                "severity",
                "reaction",
                "reason",
                "provider",
                "started_on",
                "source",
                "health_review_id",
                "recorded_by",
                "previous_id",
                "flag",
            ],
            "list_reviews" => &[
                "description",
                "notes",
                "next_date",
                "appointment_id",
                "entry_ids",
                "recorded_by",
                "health_review_id",
            ],
            "health_reviews" => &[
                "allergies",
                "medications",
                "conditions",
                "notes",
                "recorded_by",
            ],
            "examinations" => &[
                "exam_type",
                "vital_reading",
                "vital_id",
                "vital_correction_id",
                "subjective",
                "objective",
                "assessment",
                "plan",
                "finding_ids",
                "medical_snapshot",
                "health_review_id",
                "status",
                "recorded_by",
            ],
            "exam_addenda" => &["exam_id", "body", "recorded_by"],
            consults::REVIEW => &[
                "referral_id",
                "reply_id",
                "action",
                "status",
                "due_date",
                "detail",
                "note",
                "recorded_by",
            ],
            "referrals" => &[
                "direction",
                "origin",
                "contact",
                "specialty",
                "reason",
                "tooth",
                "status",
                "recorded_by",
            ],
            "prosthetic_events" => &[
                "status",
                "replacement_id",
                "prosthesis_id",
                "sequence",
                "label",
                "kind",
                "arch",
                "coverage",
                "source",
                "action",
                "service_date",
                "void",
                "serial",
                "maker",
                "reference",
                "material",
                "shade",
                "warranty_end",
                "laboratory",
                "lab_case_id",
                "placed_on",
                "placement",
                "prior_date",
                "previous_id",
                "replacement_reason",
                "review_date",
                "notes",
                "provider",
                "appointment_id",
                "code",
                "procedure_ids",
                "implant_ids",
                "document_id",
                "document_name",
                "legacy_id",
                "reason",
                "supersedes_id",
                "recorded_by",
            ],
            instruments::visits::EVENT => &[
                "appointment_id",
                "code",
                "reference",
                "label",
                "title",
                "action",
                "used_at",
                "provider",
                "service_date",
                "status",
                "replacement_id",
                "recorded_by",
            ],
            "implant_events" => &[
                "status",
                "replacement_id",
                "device_id",
                "sequence",
                "action",
                "service_date",
                "void",
                "tooth",
                "component",
                "fixture_id",
                "legacy_id",
                "source",
                "manufacturer",
                "system",
                "reference",
                "serial",
                "udi",
                "diameter",
                "length",
                "supplier",
                "batch",
                "expiry",
                "sku",
                "use_id",
                "notes",
                "provider",
                "next_date",
                "supersedes_id",
                "reason",
                "appointment_id",
                "procedure_id",
                "code",
                "document_id",
                "document_name",
                "recorded_by",
            ],
            tissue::TRACK => &[
                "thread_id",
                "previous_id",
                "source",
                "title",
                "description",
                "status",
                "owner",
                "priority",
                "next_date",
                "action",
                "links",
                "recorded_by",
            ],
            screenings::EXAM => &[
                "appointment_id",
                "original_id",
                "title",
                "provider",
                "description",
                "action",
                "status",
                "reason",
                "scheme",
                "scores",
                "summary",
                "supersedes_id",
                "replacement_id",
                "next_date",
                "chart",
                "owner",
                "recorded_by",
            ],
            tissue::EXAM => &[
                "appointment_id",
                "original_id",
                "health_review_id",
                "title",
                "provider",
                "description",
                "action",
                "status",
                "reason",
                "supersedes_id",
                "replacement_id",
                "next_date",
                "recorded_by",
                "reviewed",
                "findings",
                "photos",
            ],
            pathology::EVENT => &[
                "contact_id",
                "closure_id",
                "contact",
                "followup",
                "channel",
                "result_id",
                "review_id",
                "previous_review_id",
                "receipt_id",
                "previous_contact_id",
                "accession",
                "document",
                "at",
                "case_id",
                "order_id",
                "appointment_id",
                "reference",
                "title",
                "provider",
                "description",
                "stage",
                "action",
                "status",
                "owner",
                "priority",
                "due_date",
                "reason",
                "supersedes_id",
                "replacement_id",
                "recorded_by",
            ],
            callbacks::ENTRY => &[
                "appointment_id",
                "previous_id",
                "title",
                "description",
                "provider",
                "action",
                "recorded_by",
                "due_date",
            ],
            surgery::EVENT | surgery::FOLLOW => &[
                "at",
                "until",
                "evaluation_id",
                "case_id",
                "title",
                "action",
                "provider",
                "stage",
                "description",
                "surgery_summary",
                "service_summary",
                "form_summary",
                "medical_snapshot",
                "health_review_id",
                "vital_id",
                "vital_reading",
                "appointment_start",
                "appointment_id",
                "procedure_ids",
                "form_ids",
                "referral_id",
                "supersedes_id",
                "replacement_id",
                "status",
                "reason",
                "recorded_by",
            ],
            endo::EVENT => &[
                "case_id",
                "title",
                "tooth",
                "action",
                "provider",
                "stage",
                "description",
                "endo_details",
                "test_summary",
                "canal_summary",
                "medical_snapshot",
                "health_review_id",
                "notes",
                "plan",
                "next_date",
                "appointment_id",
                "procedure_id",
                "referral_id",
                "signed_note_id",
                "series_ids",
                "supersedes_id",
                "replacement_id",
                "status",
                "reason",
                "recorded_by",
            ],
            "ortho_plans" => &[
                "case_id",
                "plan_number",
                "previous_id",
                "title",
                "appliance",
                "provider",
                "status",
                "transfer_from",
                "opened_on",
                "start_date",
                "expected_end",
                "target_visits",
                "procedure_id",
                "goals",
                "next_date",
                "reason",
                "recorded_by",
            ],
            "ortho_visits" => &[
                "appointment_start",
                "room",
                "code",
                "description",
                "case_id",
                "plan_id",
                "visit_type",
                "provider",
                "assistant",
                "appliance",
                "upper",
                "lower",
                "hygiene",
                "elastics",
                "cooperation",
                "aligners",
                "tray_number",
                "tray_total",
                "notes",
                "next_steps",
                "next_date",
                "status",
                "appointment_id",
                "procedure_id",
                "series_id",
                "signed_note_id",
                "supersedes_id",
                "reason",
                "recorded_by",
            ],
            "rx_history" => &[
                "record_type",
                "service_date",
                "previous_id",
                "replacement_id",
                "status",
                "purpose",
                "source",
                "provider",
                "description",
                "directions",
                "days",
                "quantity",
                "refills",
                "substitution",
                "pharmacy_name",
                "legacy_id",
                "appointment_id",
                "procedure_id",
                "health_review_id",
                "medical_snapshot",
                "notes",
                "review_note",
                "reason",
                "recorded_by",
            ],
            "vital_signs" => &[
                "replacement_id",
                "appointment_id",
                "appointment_start",
                "document_id",
                "document_name",
                "legacy_id",
                "time",
                "provider",
                "context",
                "measurements",
                "position",
                "arm",
                "route",
                "notes",
                "follow_up",
                "reason",
                "supersedes_id",
                "status",
                "recorded_by",
            ],
            "specialty_records" => &[
                "record_type",
                "description",
                "reference",
                "tooth",
                "notes",
                "supersedes_id",
                "recorded_by",
            ],
            "tooth_findings" => &[
                "tooth",
                "surfaces",
                "finding",
                "note",
                "supersedes_id",
                "additional_status_ids",
                "exclude_claim",
                "status_procedure_id",
                "provider",
                "recorded_by",
                "status",
                "replacement_id",
            ],
            "perio_exams" => &[
                "provider",
                "status",
                "revision",
                "notes",
                "teeth",
                "corrects_id",
                "correction_reason",
                "margin_convention",
                "initial_statuses",
                "recorded_by",
                "finalized_at",
                "finalized_by",
            ],
            _ => &[],
        };
        let projection = fields
            .iter()
            .filter_map(|key| item.get(*key).map(|v| ((*key).to_owned(), v.clone())))
            .collect::<serde_json::Map<_, _>>();
        event["record"] = Value::Object(projection);
    }
    Ok(events)
}
pub(super) fn copy_events(
    c: &Connection,
    id: i64,
    from: Option<String>,
    to: Option<String>,
) -> ApiResult<Vec<Value>> {
    projected(
        c,
        id,
        &HistoryQuery {
            date_from: from,
            date_to: to,
            kind: None,
            teeth: None,
            q: None,
            offset: None,
            limit: None,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    #[test]
    fn recorded_times_are_filed_under_the_practice_local_day() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Evening visit"})));
        let pid = p["id"].as_i64().unwrap();
        // In any time zone, the local day of at least one of these differs from its text.
        for stamp in ["2026-03-04T23:30:00-12:00", "2026-03-05T00:30:00+14:00"] {
            let mut note = ok(insert(
                &c,
                "notes",
                json!({"patient_id":pid,"body":"Late entry"}),
            ));
            let id = note["id"].as_i64().unwrap();
            note["created_at"] = json!(stamp);
            ok(save(&c, "notes", id, &note));
            let day = chrono::DateTime::parse_from_rfc3339(stamp)
                .unwrap()
                .with_timezone(&Local)
                .date_naive()
                .to_string();
            let found = ok(collect(
                &c,
                pid,
                &HistoryQuery {
                    date_from: Some(day.clone()),
                    date_to: Some(day.clone()),
                    kind: None,
                    teeth: None,
                    q: None,
                    offset: None,
                    limit: None,
                },
            ));
            let event = found.iter().find(|e| e["id"] == id);
            assert_eq!(event.map(|e| &e["date"]), Some(&json!(day)), "{stamp}");
        }
    }
}
