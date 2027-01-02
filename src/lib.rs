mod accounts;
mod acknowledge;
mod activity;
mod aftercare;
mod answers;
mod appointment_history;
mod appointment_queue;
mod arch_model;
mod archive;
mod attendance;
mod auth;
mod benefits;
mod billed_fees;
mod booking;
mod books;
mod calendar;
mod callbacks;
mod campaigns;
mod care;
mod case_estimates;
mod cases;
mod cashier;
mod chairside;
mod changes;
mod chart_annotations;
mod claim_outcomes;
mod claim_receipts;
mod clinical;
mod clinical_history;
mod clinical_links;
mod cob;
mod code_rules;
mod confirmations;
mod consents;
mod consults;
mod coordination;
mod copies;
mod coverage_intake;
mod cycles;
mod dentition;
mod departures;
mod diagnosis;
mod dicom;
mod discounts;
mod duplicates;
mod eligibility;
mod endo;
mod enrollments;
mod era;
mod evidence;
mod exchange;
mod fee_schedules;
mod feedback;
mod finance;
mod financing;
mod forms;
mod groups;
mod households;
mod imaging;
mod implants;
mod income;
mod insights;
mod installments;
mod instruments;
mod insurance;
mod insurance_benefits;
mod insurance_cards;
mod insurance_exclusions;
mod insurance_verification;
mod intake;
mod interchange;
mod labs;
mod labwork;
mod languages;
mod letters;
mod lookups;
mod mailbox;
mod medical;
mod notation;
mod payers;
mod perio_paths;
mod screenings;
mod translations;
use lookups::{list, patient_records, record};
mod memberships;
mod migration;
mod notes;
mod notices;
mod office;
mod office_calls;
mod openings;
mod ortho;
mod ortho_billing;
mod ortho_claims;
mod overlays;
mod packets;
mod pathology;
mod patient_lists;
mod patient_matches;
mod patients;
mod payment_plans;
mod payment_requests;
mod photos;
mod pivot;
mod portal;
mod predet;
mod preparation;
mod pricing_preferences;
mod prior;
mod procedure_catalog;
mod procedure_timing;
mod prospects;
mod prostheses;
mod provider_timing;
mod recalls;
mod recare;
pub mod recovery;
mod recurring;
mod refunds;
mod relatives;
mod reminders;
mod remit;
mod reports;
mod retention;
mod revenue;
mod rx;
mod scheduling;
mod sequences;
mod series;
mod sharing;
mod sources;
mod staff_chat;
mod statements;
mod storage;
mod summaries;
mod supplies;
mod surgery;
mod tasklists;
mod team;
mod teeth;
mod tissue;
mod tooth_positions;
mod tooth_visibility;
mod transfer;
mod unbooked;
mod uploads;
mod virtual_visits;
mod vitals;
mod web_assets;
mod workflow;
mod workforce;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post, put},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{Local, NaiveDate, NaiveDateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use storage::initialize as init;

type Db = Arc<Mutex<Connection>>;
type ApiResult<T> = Result<T, ApiError>;
struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        eprintln!("Database error: {e}");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Database operation failed".into(),
        )
    }
}
fn bad(s: &str) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, s.into())
}
fn conflict(s: &str) -> ApiError {
    ApiError(StatusCode::CONFLICT, s.into())
}
fn lock(db: &Db) -> ApiResult<std::sync::MutexGuard<'_, Connection>> {
    db.lock().map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Database unavailable".into(),
        )
    })
}
const KINDS: &[&str] = &[
    "patients",
    "appointments",
    "attendance_events",
    "confirmation_events",
    "appointment_queue",
    "procedures",
    "notes",
    "ledger",
    "tasks",
    "recalls",
    "documents",
    "insurance_benefit_versions",
    "insurance_exclusion_versions",
    "insurance_plan_classifications",
    "procedure_catalog_versions",
    "provider_timing_versions",
    "pricing_preference_versions",
    "claim_outcomes",
    "claim_supplemental_receipts",
    "fee_schedules",
    "fee_schedule_versions",
    "fee_schedule_assignments",
    "billed_fee_assignments",
    "billed_fee_refreshes",
    "initial_fee_prices",
    "clinics",
    "insurance_verifications",
    "insurance_plans",
    "enrollments",
    "enrollment_revisions",
    "enrollment_priority_changes",
    "claims",
    "treatment_plans",
    "providers",
    "operatories",
    "schedules",
    "recurring_schedules",
    "form_templates",
    "form_template_versions",
    "patient_forms",
    "allocations",
    "statements",
    "tooth_findings",
    "tooth_positions",
    "tooth_visibility",
    "chart_annotations",
    "perio_exams",
    "laboratories",
    "lab_cases",
    "refunds",
    "image_edits",
    "document_revisions",
    "payment_plans",
    "payment_plan_payments",
];
fn kind_ok(k: &str) -> ApiResult<()> {
    if KINDS.contains(&k) {
        Ok(())
    } else {
        Err(ApiError(StatusCode::NOT_FOUND, "Unknown collection".into()))
    }
}
fn text<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    v[k].as_str()
        .map(str::trim)
        .filter(|x| !x.is_empty() && x.len() <= 20000)
        .ok_or_else(|| bad(&format!("{k} is required (maximum 20,000 characters)")))
}
fn integer(v: &Value, k: &str) -> ApiResult<i64> {
    v[k].as_i64()
        .ok_or_else(|| bad(&format!("{k} must be an integer")))
}
fn choice(v: &Value, k: &str, options: &[&str]) -> ApiResult<()> {
    if options.contains(&text(v, k)?) {
        Ok(())
    } else {
        Err(bad(&format!("Invalid {k}")))
    }
}
fn date(v: &Value, k: &str) -> ApiResult<NaiveDate> {
    NaiveDate::parse_from_str(text(v, k)?, "%Y-%m-%d")
        .map_err(|_| bad(&format!("{k} must be a valid YYYY-MM-DD date")))
}
fn canonical_day(s: &str) -> ApiResult<NaiveDate> {
    let d = date(&json!({"date":s}), "date")?;
    if d.to_string() != s {
        return Err(bad("Use canonical YYYY-MM-DD dates"));
    }
    Ok(d)
}
/// Tells an explicit `null` (rejected) from an absent optional boolean.
fn present_bool<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<bool>, D::Error> {
    <bool as serde::Deserialize>::deserialize(deserializer).map(Some)
}
fn timestamp(v: &Value, k: &str) -> ApiResult<NaiveDateTime> {
    let s = text(v, k)?;
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .map_err(|_| bad(&format!("{k} must be a local ISO date and time")))
}
fn reference(c: &Connection, v: &Value, k: &str, collection: &str) -> ApiResult<()> {
    let id = integer(v, k)?;
    record(c, collection, id).map_err(|_| {
        bad(&format!(
            "{k} does not reference an existing {collection} record"
        ))
    })?;
    Ok(())
}
fn defaults(k: &str, v: &mut Value) {
    finance::defaults(k, v);
    clinical::defaults(k, v);
    scheduling::defaults(k, v);
    labs::defaults(k, v);
    imaging::defaults(k, v);
    if k == "recalls" {
        recalls::defaults(v);
    }
    if k == "patients" {
        patients::defaults(v);
        patients::normalize(v);
    }
    if k == "appointments" && v["status"] == "confirmed" {
        v["status"] = json!("scheduled");
        v["confirmation"] = json!("confirmed");
    }
    let fields = match k {
        "patients" => {
            json!({"dob":"","phone":"","email":"","guarantor_id":null,"medical_alerts":"","notes":""})
        }
        "appointments" => {
            json!({"status":"scheduled","provider":"Dr. Morgan","operatory":"Room 1","reason":"Dental visit","procedure_ids":[],"confirmation":"unconfirmed","priority":"normal"})
        }
        "procedures" => {
            json!({"status":"planned","priority":1,"tooth":"","surfaces":"","provider":"","medical_code":""})
        }
        "tasks" => json!({"status":"open","due_date":""}),
        "ledger" => json!({"service_date": Local::now().date_naive().to_string(),"provider":""}),
        _ => json!({}),
    };
    for (k, x) in fields.as_object().unwrap() {
        if v.get(k).is_none() {
            v[k] = x.clone();
        }
    }
}
fn normalize(v: &mut Value) {
    if let Some(fields) = v.as_object_mut() {
        for (key, value) in fields.iter_mut() {
            if matches!(
                key.as_str(),
                "pattern" | "pattern_secondary" | "time_pattern"
            ) {
                continue;
            }
            if let Some(text) = value.as_str() {
                *value = json!(text.trim());
            }
        }
    }
}
fn optional_text(v: &Value, key: &str) -> ApiResult<()> {
    if !v[key].as_str().is_some_and(|s| s.len() <= 20000) {
        return Err(bad(&format!(
            "{key} must be text (maximum 20,000 characters)"
        )));
    }
    Ok(())
}
fn validate(c: &Connection, k: &str, v: &Value, id: i64) -> ApiResult<()> {
    if !v.is_object() {
        return Err(bad("Expected a JSON object"));
    }
    if ![
        "patients",
        "tasks",
        "insurance_benefit_versions",
        "insurance_exclusion_versions",
        "insurance_plan_classifications",
        "procedure_catalog_versions",
        "provider_timing_versions",
        "pricing_preference_versions",
        "insurance_verifications",
        "fee_schedules",
        "fee_schedule_versions",
        "fee_schedule_assignments",
        "billed_fee_assignments",
        "clinics",
        "insurance_plans",
        "providers",
        "operatories",
        "schedules",
        "recurring_schedules",
        "form_templates",
        "form_template_versions",
        "laboratories",
    ]
    .contains(&k)
        && !workflow::global(k)
    {
        reference(c, v, "patient_id", "patients")?;
    }
    if matches!(k, "procedures" | "ledger") {
        optional_text(v, "provider")?;
        if !v["provider"].as_str().unwrap().is_empty() {
            let providers = list(c, "providers")?;
            if !providers.is_empty() && !providers.iter().any(|p| p["name"] == v["provider"]) {
                return Err(bad("Provider must match an existing catalog name"));
            }
        }
    }
    match k {
        k if k == office::SETUP
            || k == office::picker::PREFERENCE
            || k == perio_paths::KIND
            || k == notation::KIND
            || auth::permissions::PRIVATE.contains(&k)
            || consults::incoming::PRIVATE.contains(&k)
            || workforce::PRIVATE.contains(&k)
            || patient_lists::PRIVATE.contains(&k)
            || households::PRIVATE.contains(&k)
            || duplicates::PRIVATE.contains(&k)
            || office_calls::PRIVATE.contains(&k)
            || k == photos::CHANGE
            || k == tasklists::PRIVATE
            || matches!(k, "report_views" | "analysis_views")
            || workflow::kinds().any(|kind| *kind == k) =>
        {
            // Constructed only by the dedicated endpoints, never by generic writes.
            integer(v, "revision")?;
        }
        "form_templates" | "form_template_versions" | "patient_forms" => forms::validate(c, k, v)?,
        "recurring_schedules" => recurring::validate(c, v, id)?,
        "image_edits" | "document_revisions" => imaging::validate(c, k, v)?,
        "refunds" => refunds::validate(c, v)?,
        "billed_fee_assignments" | "billed_fee_refreshes" | "initial_fee_prices" => {
            billed_fees::validate(c, k, v)?
        }
        "clinics" => {
            text(v, "name")?;
        }
        "fee_schedules" | "fee_schedule_versions" | "fee_schedule_assignments" => {
            fee_schedules::validate(c, k, v)?
        }
        "payment_plans" | "payment_plan_payments" => payment_plans::validate(c, k, v)?,
        "laboratories" | "lab_cases" => labs::validate(c, k, v, id)?,
        "tooth_findings" | "perio_exams" => clinical::validate(c, k, v, id)?,
        "allocations" => accounts::validate(c, v)?,
        "statements" => statements::validate(v)?,
        "providers" | "operatories" | "schedules" => scheduling::validate(c, k, v, id)?,
        "patients" => {
            patients::validate(c, v, id)?;
            text(v, "name")?;
            for key in ["dob", "phone", "email", "medical_alerts", "notes"] {
                optional_text(v, key)?;
            }
            if v["dob"].as_str().is_some_and(|x| !x.is_empty())
                && date(v, "dob")? > Local::now().date_naive()
            {
                return Err(bad("Birth date cannot be in the future"));
            }
            if !v["guarantor_id"].is_null() {
                reference(c, v, "guarantor_id", "patients")?;
            }
        }
        "appointments" => {
            appointment_queue::validate_link(c, v, id)?;
            if active(v) {
                sequences::guard_assignment(c, v, v["queue_id"].as_i64())?;
            }
            choice(v, "priority", &["normal", "asap"])?;
            scheduling::validate_appointment(c, v)?;
            if id > 0 && !v["recall_id"].is_null() {
                let recall = record(c, "recalls", integer(v, "recall_id")?)?;
                if active(v) && recall["appointment_id"] != id {
                    return Err(conflict(
                        "This appointment is no longer linked to the active recall",
                    ));
                }
                if active(v)
                    && recall["procedure_ids"].as_array().is_some_and(|ids| {
                        ids.iter().any(|pid| {
                            !v["procedure_ids"]
                                .as_array()
                                .is_some_and(|attached| attached.contains(pid))
                        })
                    })
                {
                    return Err(bad("Recall procedures must remain attached"));
                }
            }
            let start = timestamp(v, "start")?;
            let end = timestamp(v, "end")?;
            if start >= end {
                return Err(bad("Appointment end must follow start"));
            }
            text(v, "provider")?;
            text(v, "operatory")?;
            text(v, "reason")?;
            choice(
                v,
                "status",
                &[
                    "scheduled",
                    "arrived",
                    "seated",
                    "completed",
                    "cancelled",
                    "broken",
                ],
            )?;
            choice(
                v,
                "confirmation",
                &["unconfirmed", "contacted", "confirmed", "declined"],
            )?;
            let ids = v["procedure_ids"]
                .as_array()
                .ok_or_else(|| bad("procedure_ids must be an array"))?;
            let mut unique = std::collections::HashSet::new();
            for proc_id in ids {
                let proc_id = proc_id
                    .as_i64()
                    .ok_or_else(|| bad("Procedure IDs must be integers"))?;
                if !unique.insert(proc_id) {
                    return Err(bad("Duplicate procedure attachment"));
                }
                let procedure = record(c, "procedures", proc_id)?;
                if procedure["patient_id"] != v["patient_id"] {
                    return Err(bad("Attached procedure belongs to another patient"));
                }
                if active(v) && matches!(procedure["status"].as_str(), Some("planned" | "accepted"))
                {
                    for other in list(c, "appointments")? {
                        if other["id"] != id
                            && active(&other)
                            && other["procedure_ids"]
                                .as_array()
                                .is_some_and(|ids| ids.contains(&json!(proc_id)))
                        {
                            return Err(conflict(
                                "Unfinished treatment is already attached to another active visit",
                            ));
                        }
                    }
                }
                if !matches!(
                    procedure["status"].as_str(),
                    Some("planned" | "accepted" | "completed")
                ) {
                    return Err(bad(
                        "Only planned, accepted or completed procedures may be attached",
                    ));
                }
            }
            if active(v) {
                check_occupancy(c, v, id)?;
            }
        }
        "procedures" => {
            if let Some(pattern) = v.get("time_pattern") {
                procedure_timing::validate_pattern(pattern)?;
            }
            if v.get("is_hygiene").is_some_and(|value| !value.is_boolean()) {
                return Err(bad("Procedure hygiene classification must be a boolean"));
            }
            text(v, "code")?;
            if let Some(code) = v.get("medical_code") {
                let code = code
                    .as_str()
                    .ok_or_else(|| bad("Medical code must be text"))?;
                if code.len() > 24
                    || !code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                {
                    return Err(bad(
                        "Medical code must be at most 24 letters, digits, dots or hyphens",
                    ));
                }
            }
            text(v, "description")?;
            let fee = integer(v, "fee_cents")?;
            if !(0..=100_000_000).contains(&fee) {
                return Err(bad("Fee must be between 0 and 1,000,000 dollars"));
            }
            choice(
                v,
                "status",
                &["planned", "accepted", "completed", "existing", "referred"],
            )?;
            let p = integer(v, "priority")?;
            if !(1..=9).contains(&p) {
                return Err(bad("Priority must be 1–9"));
            }
            let tooth = v["tooth"]
                .as_str()
                .ok_or_else(|| bad("Tooth must be text"))?;
            if !tooth.is_empty() && !teeth::universal(tooth) {
                return Err(bad(
                    "Tooth must be empty or canonical Universal 1–32, 51–82, A–T, AS–TS",
                ));
            }
            let surfaces = v["surfaces"]
                .as_str()
                .ok_or_else(|| bad("Surfaces must be text"))?;
            if !surfaces.chars().all(|x| "MODBLFI".contains(x)) {
                return Err(bad("Invalid tooth surface"));
            }
        }
        "tooth_positions" => tooth_positions::validate(v)?,
        "tooth_visibility" => tooth_visibility::validate(v)?,
        "chart_annotations" => chart_annotations::validate(v)?,
        "appointment_queue" => appointment_queue::validate(c, v)?,
        "insurance_verifications" => insurance_verification::validate(v)?,
        "insurance_benefit_versions" => insurance_benefits::validate(v)?,
        "insurance_exclusion_versions" => insurance_exclusions::validate(v)?,
        "pricing_preference_versions" => {
            text(v, "fee_mode")?;
        }
        "procedure_catalog_versions" => {
            text(v, "code")?;
            text(v, "description")?;
        }
        "provider_timing_versions" => provider_timing::validate(c, v)?,
        "insurance_plan_classifications" => {
            reference(c, v, "plan_id", "insurance_plans")?;
        }
        "claim_outcomes" => claim_outcomes::validate(v)?,
        "claim_supplemental_receipts" => claim_receipts::validate(c, v)?,
        "enrollment_revisions" => enrollments::validate(v)?,
        "enrollment_priority_changes" => enrollments::validate_priority_change(v)?,
        "confirmation_events" | "attendance_events" => {
            record(c, "appointments", integer(v, "appointment_id")?)?;
            if integer(v, "revision")? < 1 {
                return Err(bad("Invalid attendance revision"));
            }
        }
        "notes" => {
            text(v, "body")?;
        }
        "ledger" => {
            if date(v, "service_date")? > Local::now().date_naive() {
                return Err(bad("Ledger service date cannot be in the future"));
            }
            choice(
                v,
                "kind",
                &["payment", "charge", "adjustment", "refund", "opening"],
            )?;
            if accounts::opening(v) && date(v, "aging_date")? > date(v, "service_date")? {
                return Err(bad("Opening age cannot start after the service date"));
            }
            if v.get("payment_method").is_some() {
                choice(v, "payment_method", cashier::METHODS)?;
            }
            text(v, "description")?;
            let n = integer(v, "amount_cents")?;
            if n == 0 || !(-100_000_000..=100_000_000).contains(&n) {
                return Err(bad("Amount must be nonzero and within 1,000,000 dollars"));
            }
            if matches!(v["kind"].as_str(), Some("charge" | "refund")) && n < 0 {
                return Err(bad("Charge must be positive"));
            }
        }
        "tasks" => {
            text(v, "title")?;
            optional_text(v, "due_date")?;
            choice(v, "status", &["open", "done"])?;
            if v["due_date"].as_str().is_some_and(|x| !x.is_empty()) {
                date(v, "due_date")?;
            }
        }
        "recalls" => recalls::validate(c, v, id)?,
        "documents" => {
            imaging::validate(c, k, v)?;
            choice(
                v,
                "media_type",
                &[
                    "image/png",
                    "image/jpeg",
                    "application/pdf",
                    "application/dicom",
                ],
            )?;
        }
        "insurance_plans" | "enrollments" | "claims" | "treatment_plans" => {
            finance::validate(c, k, v, id)?
        }
        _ => return Err(bad("Unknown collection")),
    }
    Ok(())
}
/// Check a potential appointment or a reservation without a patient chart.
fn check_occupancy(c: &Connection, v: &Value, id: i64) -> ApiResult<()> {
    let start = timestamp(v, "start")?;
    let end = timestamp(v, "end")?;
    openings::check_holds(c, v)?;
    let visits = list(c, "appointments")?;
    scheduling::travel::check(c, v, &visits, id)?;
    scheduling::closures::check(c, v, &visits, id)?;
    for other in visits {
        if other["id"] == id || !active(&other) {
            continue;
        }
        if start < timestamp(&other, "end")?
            && end > timestamp(&other, "start")?
            && (scheduling::providers_overlap(v, &other)?
                || v["operatory"] == other["operatory"]
                || v["patient_id"].is_i64() && v["patient_id"] == other["patient_id"])
        {
            return Err(conflict(
                "Patient, provider, or operatory already booked during this time",
            ));
        }
    }
    Ok(())
}
fn active(v: &Value) -> bool {
    !matches!(v["status"].as_str(), Some("cancelled" | "broken"))
}
fn audit(c: &Connection, action: &str, k: &str, id: i64) -> ApiResult<()> {
    let actor = auth::current_actor();
    c.execute(
        "INSERT INTO audit(action,entity,entity_id,created_at,actor_id,actor_name,actor_role,station,patient_id)
          VALUES(?1,?2,?3,?4,?5,?6,?7,NULLIF(?8,''),CASE WHEN ?2='patients' THEN ?3 ELSE
            (SELECT json_extract(data,'$.patient_id') FROM records WHERE kind=?2 AND id=?3 AND json_type(data,'$.patient_id')='integer') END)",
        params![action, k, id, Utc::now().to_rfc3339(), actor.as_ref().map(|a|a.id), actor.as_ref().map(|a|a.name.as_str()),actor.as_ref().map(|a|a.role.as_str()),actor.as_ref().map(|a|a.station.as_str())],
    )?;
    Ok(())
}
fn insert(c: &Connection, k: &str, mut v: Value) -> ApiResult<Value> {
    if !v.is_object() {
        return Err(bad("Expected JSON object"));
    }
    normalize(&mut v);
    if k == "enrollments" {
        v["revision"] = json!(0);
        v.as_object_mut().unwrap().remove("updated_at");
    }
    defaults(k, &mut v);
    for key in [
        "id",
        "arrived_at",
        "seated_at",
        "completed_at",
        "completed_visit_id",
        "confirmation_updated_at",
        "confirmation_revision",
        "dismissed_at",
        "attendance_revision",
    ] {
        v.as_object_mut().unwrap().remove(key);
    }
    if k == "appointments" {
        office::apply_visit_type(c, &mut v, None)?;
    }
    validate(c, k, &v, 0)?;
    if k == "appointments"
        && ["completed", "arrived", "seated"].contains(&v["status"].as_str().unwrap_or(""))
    {
        return Err(bad(
            "Create a scheduled appointment before recording attendance or completing it",
        ));
    }
    if k == "procedures" && v["status"] == "completed" {
        return Err(bad(
            "Create planned treatment, then complete it to post the charge",
        ));
    }
    if k == "ledger" {
        office::tag_ledger(c, &mut v)?;
    }
    if k == "ledger" && v["kind"] == "payment" {
        v["amount_cents"] = json!(-integer(&v, "amount_cents")?.abs());
    }
    persist_new(c, k, v)
}
/// Only for validated records, including recurring hours checked as one set.
fn persist_new(c: &Connection, k: &str, mut v: Value) -> ApiResult<Value> {
    v["created_at"] = json!(Utc::now().to_rfc3339());
    duplicates::consolidation::guard(c, k, None, &v)?;
    auth::permissions::guard(c, k, None, &v)?;
    c.execute(
        "INSERT INTO records(kind,data) VALUES(?,?)",
        params![k, v.to_string()],
    )?;
    let id = c.last_insert_rowid();
    v["id"] = json!(id);
    persist_record(c, k, id, &v)?;
    audit(c, "create", k, id)?;
    Ok(v)
}
fn save(c: &Connection, k: &str, id: i64, v: &Value) -> ApiResult<()> {
    if k == "procedures" {
        discounts::guard_service(c, id, v)?;
    }
    duplicates::consolidation::guard(c, k, Some(id), v)?;
    auth::permissions::guard(c, k, Some(id), v)?;
    if k == "patients" {
        campaigns::on_change(c, id, v)?;
    }
    persist_record(c, k, id, v)
}
fn persist_record(c: &Connection, k: &str, id: i64, v: &Value) -> ApiResult<()> {
    if k == "appointments" {
        let before = record(c, k, id)?;
        if before.get("id").is_some() {
            instruments::visits::guard(c, id, &before, v)?;
            surgery::timeline::guard(c, id, &before, v)?;
            pathology::guard_visit(c, id, &before, v)?;
        }
        appointment_history::record_change(c, id, &before, v)?;
    }
    c.execute(
        "UPDATE records SET data=? WHERE kind=? AND id=?",
        params![v.to_string(), k, id],
    )?;
    Ok(())
}

async fn state(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let mut connection = lock(&db)?;
    let c = connection.transaction()?;
    let mut v = json!({});
    let actor = auth::current_actor();
    v["team"] = json!(team::directory(&c)?);
    v["photo_directory"] = photos::directory(&c)?;
    v["duplicate_charts"] = json!(duplicates::consolidation::links(&c)?);
    v["first_visit_times"] = json!(prospects::holds::reservations(&c)?);
    if actor
        .as_ref()
        .is_some_and(|a| matches!(a.role.as_str(), "admin" | "receptionist"))
    {
        v["inquiry_policy"] = prospects::routing::summary(&c)?;
        v["first_visit_access"] = json!(prospects::welcome::issued(&c)?);
    }
    if actor
        .as_ref()
        .is_some_and(|a| matches!(a.role.as_str(), "clinician" | "admin" | "read_only"))
    {
        v["specialist_access"] = json!(consults::specialist::issued(&c)?);
        v["tissue_regions"] = tissue::areas::catalog().clone();
        v["case_estimates"] = case_estimates::offers(&c)?;
        v["case_memberships"] = memberships::estimates::terms(&c)?;
        v["case_discount_updates"] = discounts::updates(&c)?;
    }
    v["vital_measures"] = vitals::catalog();
    v["operative_measures"] = vitals::operative_catalog();
    if let Some(a) = actor.as_ref() {
        if a.role == "admin" {
            v["recovery_epoch"] = json!(recovery::planning::epoch(&c)?);
        }
        v["my_permissions"] = auth::permissions::personal(&c, a)?;
        v["my_office"] = office::picker::mine(&c, a)?;
        if matches!(a.role.as_str(), "admin" | "clinician") {
            v["my_perio_paths"] = perio_paths::mine(&c, a)?;
            v["my_tooth_numbering"] = notation::mine(&c, a)?;
        }
        v["workspace_token"] = json!(changes::marker(&c, a)?);
        v["task_inbox"] = tasklists::mine(&c, a)?;
        v["patient_list_views"] = json!(patient_lists::personal(&c, a)?);
        pivot::project(&c, a, &mut v)?;
    }
    if let Some(a) = actor
        .as_ref()
        .filter(|a| matches!(a.role.as_str(), "admin" | "billing" | "read_only"))
    {
        v["report_views"] = json!(insights::personal(&c, a.id)?);
    }
    if actor.as_ref().is_some_and(|a| a.role == "billing") {
        v["billable_services"] = revenue::billable_services(&c)?;
        let mut projections = Vec::new();
        benefits::projections::offers(&c, &mut projections)?;
        v["current_projection_ids"] =
            json!(projections.iter().map(|r| &r["id"]).collect::<Vec<_>>());
    }
    for k in KINDS.iter().chain(workflow::kinds()) {
        if actor
            .as_ref()
            .is_some_and(|a| !auth::can_read_kind(&a.role, k))
        {
            v[*k] = json!([]);
            continue;
        }
        let mut records = list(&c, k)?;
        for record in &mut records {
            defaults(k, record);
            if *k == cases::decisions::RECEIPT {
                cases::decisions::project(record);
            }
            if *k == "appointment_queue" {
                record["treatment_progress"] = appointment_queue::progress(&c, record)?;
            }
            if *k == "patients" {
                redact_patient(record);
            }
        }
        if *k == "treatment_cases" {
            let mut stale_discounts = Vec::new();
            let mut stale = vec![];
            for item in records
                .iter()
                .filter(|x| matches!(x["status"].as_str(), Some("presented" | "deferred")))
            {
                if let Some(o) = item["options"]
                    .as_array()
                    .and_then(|opts| opts.iter().find(|o| o.get("discount").is_some()))
                    && !discounts::fresh(&c, integer(item, "patient_id")?, o)?
                {
                    stale_discounts.push(&item["id"]);
                }
                for option in item["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| o["membership"].is_object())
                {
                    if !memberships::estimates::fresh(&c, integer(item, "patient_id")?, option)? {
                        stale.push(&option["membership"]["digest"])
                    }
                }
            }
            v["stale_membership_quotes"] = json!(stale);
            v["stale_discount_cases"] = json!(stale_discounts);
        }
        if *k == "procedures"
            && actor
                .as_ref()
                .is_some_and(|a| auth::can_read_kind(&a.role, aftercare::LETTER))
        {
            v["completion_days"] = json!(
                records
                    .iter()
                    .filter_map(|p| Some((
                        p["id"].as_i64()?,
                        clinical_history::clinical_day(p["completed_at"].as_str()?)?
                    )))
                    .collect::<std::collections::BTreeMap<_, _>>()
            );
        }
        v[*k] = Value::Array(records);
    }
    {
        let mut q = c.prepare(
        "SELECT id,action,entity,entity_id,created_at,actor_id,actor_name FROM audit ORDER BY id DESC LIMIT 200",
    )?;
        let rows=q.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"action":r.get::<_,String>(1)?,"entity":r.get::<_,String>(2)?,"entity_id":r.get::<_,i64>(3)?,"created_at":r.get::<_,String>(4)?,"actor_id":r.get::<_,Option<i64>>(5)?,"actor_name":r.get::<_,Option<String>>(6)?})))?;
        v["schema_version"] = json!(storage::SCHEMA_VERSION);
        v["audit"] = if actor.as_ref().is_some_and(|a| a.role != "admin") {
            json!([])
        } else {
            Value::Array(rows.collect::<Result<Vec<_>, _>>()?)
        };
    }
    c.commit()?;
    Ok(Json(v))
}
/// Port of the browser development server when `ENAMEL_PORT` is not set.
pub const DEFAULT_PORT: u16 = 3000;
tokio::task_local! {static SERVER_PORT:u16;}
/// Write requests from a browser must come from this server's own loopback origin.
fn origin(headers: &HeaderMap) -> ApiResult<()> {
    if let Some(value) = headers.get(header::ORIGIN) {
        let origin = value.to_str().unwrap_or("");
        let port = SERVER_PORT.try_with(|port| *port).unwrap_or(DEFAULT_PORT);
        if origin != format!("http://127.0.0.1:{port}")
            && origin != format!("http://localhost:{port}")
        {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Cross-origin writes are disabled".into(),
            ));
        }
    }
    Ok(())
}
fn authorize_fields(kind: &str, value: &Value) -> ApiResult<()> {
    if kind == "tooth_findings"
        && ([
            "additional_status_ids",
            "exclude_claim",
            "status_procedure_id",
        ]
        .iter()
        .any(|k| value.get(*k).is_some())
            || matches!(
                value["finding"].as_str().map(str::trim),
                Some("extraction_planned" | "undetermined")
            ))
    {
        return Err(bad("Use the dentition review to sign this status"));
    }
    if matches!(kind, "ledger" | "procedures" | "appointments")
        && value.get("service_location").is_some()
    {
        return Err(bad("Service location is assigned by the practice"));
    }
    if kind == "procedures"
        && [
            "declined_case_id",
            "billed_fee_source",
            "catalog_source",
            "time_pattern_source",
            "timing_revision",
            "timing_history",
        ]
        .iter()
        .any(|key| value.get(*key).is_some())
    {
        return Err(bad(
            "Procedure provenance is assigned by the dedicated workflow",
        ));
    }
    if kind == "insurance_plans" && value.get("fee_schedule_version_id").is_some() {
        return Err(bad("Use the fee schedule assignment workflow"));
    }
    if let Some(actor) = auth::current_actor() {
        if kind == "patients"
            && matches!(actor.role.as_str(), "billing" | "receptionist")
            && ["medical_alerts", "notes"]
                .iter()
                .any(|key| value.get(*key).is_some())
        {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Clinical patient fields require clinical permission".into(),
            ));
        }
        if kind == "appointments"
            && actor.role == "receptionist"
            && value["status"].as_str().map(str::trim) == Some("completed")
        {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Completing treatment requires clinical permission".into(),
            ));
        }
    }
    Ok(())
}
fn redact_patient(value: &mut Value) {
    if auth::current_actor().is_some_and(|a| matches!(a.role.as_str(), "billing" | "receptionist"))
        && let Some(fields) = value.as_object_mut()
    {
        fields.remove("medical_alerts");
        fields.remove("notes");
    }
}
async fn create(
    State(db): State<Db>,
    Path(k): Path<String>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    kind_ok(&k)?;
    authorize_fields(&k, &v)?;
    if k == "documents" && v.is_object() {
        v["revision"] = json!(1);
    }
    if k == "recalls" {
        recalls::prepare_create(&mut v);
    }
    if k == "appointments" && (v.get("recall_id").is_some() || v.get("queue_id").is_some()) {
        return Err(bad(
            "Use dedicated scheduling to link a recall or queued visit",
        ));
    }
    if [
        "tooth_positions",
        "tooth_visibility",
        "chart_annotations",
        "attendance_events",
        "confirmation_events",
        "insurance_benefit_versions",
        "insurance_exclusion_versions",
        "insurance_plan_classifications",
        "procedure_catalog_versions",
        "provider_timing_versions",
        "pricing_preference_versions",
        "claim_outcomes",
        "claim_supplemental_receipts",
        "fee_schedules",
        "fee_schedule_versions",
        "fee_schedule_assignments",
        "billed_fee_assignments",
        "billed_fee_refreshes",
        "initial_fee_prices",
        "insurance_verifications",
        "enrollment_revisions",
        "enrollment_priority_changes",
        "appointment_queue",
        "claims",
        "treatment_plans",
        "allocations",
        "statements",
        "perio_exams",
        "lab_cases",
        "refunds",
        "image_edits",
        "document_revisions",
        "payment_plans",
        "payment_plan_payments",
        "recurring_schedules",
        "form_templates",
        "form_template_versions",
        "patient_forms",
    ]
    .contains(&k.as_str())
    {
        return Err(bad("Use the dedicated workflow for this collection"));
    }
    if k == "ledger"
        && v.as_object()
            .is_some_and(|m| m.keys().any(|k| k.starts_with("case_discount_")))
    {
        return Err(bad("Use the case discount workflow for these adjustments."));
    }
    if k == "ledger"
        && v.as_object()
            .is_some_and(|m| m.keys().any(|k| k.starts_with("membership_")))
    {
        return Err(bad(
            "Use the membership workflow for member charges and adjustments.",
        ));
    }
    if k == "ledger"
        && ["finance_plan_id", "finance_period", "finance_reversal_id"]
            .iter()
            .any(|key| v.get(*key).is_some())
    {
        return Err(bad(
            "Use the signed payment plan to review an interest adjustment.",
        ));
    }
    if k == "ledger"
        && (v.get("overdue_batch_id").is_some() || v.get("overdue_offset_id").is_some())
    {
        return Err(bad("Use the reviewed overdue charge workflow."));
    }
    if k == "ledger"
        && (v["kind"].as_str().map(str::trim) == Some("opening")
            || v.get("aging_date").is_some()
            || v.get("opening_adjustment_id").is_some())
    {
        return Err(bad("Use the reviewed opening balance workflow"));
    }
    if k == "ledger"
        && (v.get("procedure_id").is_some()
            || v.get("claim_id").is_some()
            || v.get("remittance_reference").is_some()
            || v.get("writeoff_procedure_id").is_some()
            || v.get("checkout_id").is_some()
            || v.get("transfer_id").is_some()
            || v.get("counterparty_id").is_some()
            || v.get("outcome_id").is_some()
            || v.get("refund_payment_id").is_some()
            || v["kind"].as_str().map(str::trim) == Some("refund"))
    {
        return Err(bad(
            "Procedure charges may only be created by treatment completion",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if k == "tasks" {
        let item = team::create_task(&tx, v)?;
        tx.commit()?;
        return Ok((StatusCode::CREATED, Json(item)));
    }
    if k == "procedures"
        && let Some(item) = billed_fees::replay_initial(&tx, &v)?
    {
        return Ok((StatusCode::CREATED, Json(item)));
    }
    if k == "documents" {
        let item = series::store_document(&tx, v, true)?;
        tx.commit()?;
        return Ok((StatusCode::CREATED, Json(item)));
    }
    let initial_price = if k == "procedures" {
        billed_fees::prepare_initial(&tx, &mut v)?
    } else {
        None
    };
    if k == "procedures" && initial_price.is_none() {
        procedure_catalog::prepare(&tx, &mut v)?;
    }
    if k == "appointments" {
        if !v.is_object() {
            return Err(bad("Expected JSON object"));
        }
        defaults(&k, &mut v);
        procedure_timing::validate_save(&tx, &mut v, None)?;
        scheduling::compare::recheck(&tx, &mut v)?;
    }
    let home = if k == "patients" {
        let location = v
            .as_object_mut()
            .and_then(|m| m.remove("registration_office"))
            .unwrap_or(Value::Null);
        office::picker::registration(&tx, &location)?
    } else {
        Value::Null
    };
    let mut item = insert(&tx, &k, v)?;
    if !home.is_null() {
        office::picker::place(&tx, integer(&item, "id")?, &home)?;
    }
    if let Some(preview) = initial_price {
        billed_fees::record_initial(&tx, &item, preview)?;
    }
    tx.commit()?;
    if k == "patients" {
        redact_patient(&mut item);
    }
    Ok((StatusCode::CREATED, Json(item)))
}
async fn edit_appointment(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    update(
        State(db),
        Path(("appointments".into(), id)),
        headers,
        Json(patch),
    )
    .await
}
async fn update(
    State(db): State<Db>,
    Path((k, id)): Path<(String, i64)>,
    headers: HeaderMap,
    Json(patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut v = apply_change(&tx, &k, id, patch)?;
    tx.commit()?;
    if k == "patients" {
        redact_patient(&mut v);
    }
    Ok(Json(v))
}

/// Shared by the normal editor and transactional multi-visit scheduling.
/// Keep authorization, stale-record checks and linked histories on one path.
fn apply_change(tx: &Connection, k: &str, id: i64, patch: Value) -> ApiResult<Value> {
    authorize_fields(k, &patch)?;
    if k == "patients" && patch.get("registration_office").is_some() {
        return Err(bad(
            "Use Home office for a patient who is already registered.",
        ));
    }
    if k == "procedures"
        && (patch.get("catalog_version_id").is_some()
            || patch.get("pricing").is_some()
            || patch.get("time_pattern").is_some()
            || patch.get("is_hygiene").is_some())
    {
        return Err(bad(
            "Use the dedicated timing editor; catalog and pricing selection are recorded at creation",
        ));
    }
    if ![
        "patients",
        "appointments",
        "procedures",
        "tasks",
        "providers",
        "operatories",
        "schedules",
        "laboratories",
    ]
    .contains(&k)
    {
        return Err(bad("This collection is append-only"));
    }
    if k == "appointments"
        && !patch
            .get("expected_appointment")
            .is_some_and(Value::is_object)
    {
        return Err(bad("Expected appointment snapshot is required"));
    }
    if k == "tasks" {
        let item = team::edit_task(tx, id, patch)?;
        return Ok(item);
    }
    let mut v = record(tx, k, id)?;
    if k == "appointments" {
        // Match the snapshot returned by /state, including defaults for older rows.
        defaults(k, &mut v);
    }
    if k == "appointments" && patch["expected_appointment"] != auth::visible_snapshot(&v) {
        return Err(conflict(
            "Appointment changed since it was opened. Reload the latest visit before saving.",
        ));
    }
    let prior_appointment = (k == "appointments").then(|| v.clone());
    if k == "procedures" && matches!(v["status"].as_str(), Some("proposed" | "declined")) {
        return Err(conflict(
            "Resolve the treatment case before changing this procedure",
        ));
    }
    if k == "procedures" && v["status"] == "completed" {
        return Err(conflict(
            "Completed treatment is immutable; add an adjustment to correct billing",
        ));
    }
    if k == "appointments" && v["status"] == "completed" {
        return Err(conflict("Completed appointments are immutable"));
    }
    if k == "appointments" && v.get("procedure_ids").is_none() {
        v["procedure_ids"] = json!([]);
    }
    if k == "procedures"
        && ["fee_cents", "code", "provider", "tooth", "medical_code"]
            .iter()
            .any(|key| patch.get(*key).is_some_and(|value| value != &v[*key]))
    {
        v["billed_fee_source"] = Value::Null;
    }
    if k == "procedures"
        && ["code", "medical_code"]
            .iter()
            .any(|key| patch.get(*key).is_some_and(|value| value != &v[*key]))
    {
        v["catalog_source"] = Value::Null;
    }
    if k == "procedures" && patch.get("code").is_some_and(|code| code != &v["code"]) {
        v["time_pattern_source"] = Value::Null;
        v["is_hygiene"] = json!(false);
    }
    let prior_start = v["start"].clone();
    let prior_status = v["status"].clone();
    let prior_confirmation = v
        .get("confirmation")
        .cloned()
        .unwrap_or(json!("unconfirmed"));
    for (key, value) in patch.as_object().ok_or_else(|| bad("Expected object"))? {
        if ![
            "id",
            "created_at",
            "expected_appointment",
            "patient_id",
            "recall_id",
            "queue_id",
            "arrived_at",
            "seated_at",
            "completed_at",
            "completed_visit_id",
            "confirmation_updated_at",
            "confirmation_revision",
            "dismissed_at",
            "attendance_revision",
        ]
        .contains(&key.as_str())
        {
            v[key] = value.clone();
        }
    }
    normalize(&mut v);
    defaults(k, &mut v);
    if k == "appointments" {
        office::apply_visit_type(tx, &mut v, prior_appointment.as_ref())?;
        procedure_timing::validate_save(tx, &mut v, prior_appointment.as_ref())?;
    }
    if k == "procedures" && v["status"] == "completed" {
        return Err(bad("Use the complete action to post a charge atomically"));
    }
    validate(tx, k, &v, id)?;
    if k == "appointments" {
        let moved = v["start"] != prior_start;
        if moved {
            v["confirmation"] = json!("unconfirmed");
        }
        if moved || v["confirmation"] != prior_confirmation {
            confirmations::record_change(
                tx,
                &mut v,
                &prior_confirmation,
                "status_only",
                if moved {
                    "Appointment start changed; confirmation reset"
                } else {
                    "Changed through appointment editor"
                },
            )?;
        }
        if v["status"] == "completed" {
            for proc_id in v["procedure_ids"].as_array().unwrap() {
                complete_procedure(tx, proc_id.as_i64().unwrap(), Some(&v))?;
            }
        }
        if v["arrived_at"].is_string()
            && prior_start.as_str().map(|s| &s[..10]) != v["start"].as_str().map(|s| &s[..10])
        {
            return Err(conflict(
                "Clear attendance with a correction before moving this visit to another date",
            ));
        }
        attendance::status_changed(tx, &mut v, &prior_status)?;
        if v["status"] == "completed" && v.get("completed_at").is_none() {
            v["completed_at"] = json!(Utc::now().to_rfc3339());
        }
    }
    save(tx, k, id, &v)?;
    if k == "appointments" {
        recalls::appointment_updated(tx, &v)?;
        appointment_queue::appointment_updated(tx, &v)?;
    }
    audit(tx, "update", k, id)?;
    Ok(v)
}
async fn complete(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let v = complete_procedure(&tx, id, None)?;
    tx.commit()?;
    Ok(Json(v))
}
fn complete_procedure(c: &Connection, id: i64, appointment: Option<&Value>) -> ApiResult<Value> {
    let mut v = record(c, "procedures", id)?;
    if v["status"] == "completed" {
        appointment_queue::treatment_completed(c, id)?;
        return Ok(v);
    }
    if !matches!(v["status"].as_str(), Some("planned" | "accepted")) {
        return Err(conflict(
            "Only planned or accepted procedures may be completed",
        ));
    }
    if v["provider"].as_str().is_none_or(str::is_empty) {
        v["provider"] = json!(
            appointment
                .and_then(|a| a["provider"].as_str())
                .unwrap_or("")
        );
    }
    if let Some(visit) = appointment
        && let Some(site) = office::visit_site(c, visit)?
    {
        v["service_location"] = office::tag(&site, "visit");
    } else if let Some(tag) = office::home_tag(c, &v["patient_id"], Local::now().date_naive())? {
        v["service_location"] = tag;
    }
    // Pin the originating visit during completion. Later links to a historical
    // service never move its production. Standalone completion can also have
    // one attached visit today (the chairside workflow).
    let now = Utc::now();
    let completed_visit = match appointment {
        Some(visit) => Some(integer(visit, "id")?),
        None => {
            let today = now.with_timezone(&Local).date_naive();
            let mut found = None;
            for a in list(c, "appointments")? {
                if active(&a)
                    && a["patient_id"] == v["patient_id"]
                    && a["procedure_ids"]
                        .as_array()
                        .is_some_and(|p| p.contains(&v["id"]))
                    && timestamp(&a, "start")?.date() == today
                {
                    if found.is_some() {
                        found = None;
                        break;
                    }
                    found = Some(integer(&a, "id")?);
                }
            }
            found
        }
    };
    if let Some(visit) = completed_visit {
        v["completed_visit_id"] = json!(visit);
    }
    v["status"] = json!("completed");
    v["completed_at"] = json!(now.to_rfc3339());
    save(c, "procedures", id, &v)?;
    if integer(&v, "fee_cents")? > 0 {
        let mut charge = json!({"patient_id":v["patient_id"],"kind":"charge","amount_cents":v["fee_cents"],"description":v["description"],"procedure_id":id,"provider":v["provider"]});
        if let Some(site) = v.get("service_location") {
            charge["service_location"] = site.clone();
        }
        let posted = insert(c, "ledger", charge)?;
        discounts::completed(c, &v, &posted)?;
        memberships::benefits::completed(c, &v, &posted)?;
    }
    audit(c, "complete", "procedures", id)?;
    appointment_queue::treatment_completed(c, id)?;
    recare::completed(c, &v)?;
    aftercare::completed(c, &v)?;
    Ok(v)
}

async fn file(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Response> {
    let c = lock(&db)?;
    let item: Option<(String, Vec<u8>)> = c
        .query_row(
            "SELECT media_type,content FROM files WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (mime, bytes) =
        item.ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "File not found".into()))?;
    audit(&c, "open_document", "documents", id)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CONTENT_SECURITY_POLICY, "sandbox".into()),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        bytes,
    )
        .into_response())
}
async fn backup(State(db): State<Db>) -> ApiResult<Response> {
    let (bytes, _) = recovery::snapshot(&db, false).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.sqlite3"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=enamel-backup.sqlite3",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}
fn asset(mime: &'static str, body: &'static str) -> axum::routing::MethodRouter<Db> {
    get(move || async move { ([(header::CONTENT_TYPE, mime)], body) })
}
fn app(db: Db) -> Router {
    Router::new()
        .merge(web_assets::routes())
        .route(
            "/form-conditions.js",
            asset(
                "text/javascript",
                include_str!("../static/form-conditions.js"),
            ),
        )
        .route(
            "/form-editor.js",
            asset("text/javascript", include_str!("../static/form-editor.js")),
        )
        .route(
            "/form-editor.css",
            asset("text/css", include_str!("../static/form-editor.css")),
        )
        .route(
            "/app.js",
            asset("text/javascript", include_str!("../static/app.js")),
        )
        .route(
            "/style.css",
            asset("text/css", include_str!("../static/style.css")),
        )
        .route(
            "/desktop.js",
            asset("text/javascript", include_str!("../static/desktop.js")),
        )
        .route(
            "/auth.js",
            asset("text/javascript", include_str!("../static/auth.js")),
        )
        .route(
            "/finder-model.js",
            asset("text/javascript", include_str!("../static/finder-model.js")),
        )
        .route(
            "/fee-model.js",
            asset("text/javascript", include_str!("../static/fee-model.js")),
        )
        .route(
            "/fee-tools.js",
            asset("text/javascript", include_str!("../static/fee-tools.js")),
        )
        .route(
            "/fee-tools.css",
            asset("text/css", include_str!("../static/fee-tools.css")),
        )
        .route(
            "/section-model.js",
            asset(
                "text/javascript",
                include_str!("../static/section-model.js"),
            ),
        )
        .route(
            "/sections.js",
            asset("text/javascript", include_str!("../static/sections.js")),
        )
        .route(
            "/sections.css",
            asset("text/css", include_str!("../static/sections.css")),
        )
        .route(
            "/finder.js",
            asset("text/javascript", include_str!("../static/finder.js")),
        )
        .route(
            "/directory.js",
            asset("text/javascript", include_str!("../static/directory.js")),
        )
        .route(
            "/chart-picker.js",
            asset("text/javascript", include_str!("../static/chart-picker.js")),
        )
        .route(
            "/directory.css",
            asset("text/css", include_str!("../static/directory.css")),
        )
        .route(
            "/finder.css",
            asset("text/css", include_str!("../static/finder.css")),
        )
        .route(
            "/overview.js",
            asset("text/javascript", include_str!("../static/overview.js")),
        )
        .route(
            "/workspace.js",
            asset("text/javascript", include_str!("../static/workspace.js")),
        )
        .route(
            "/care.js",
            asset("text/javascript", include_str!("../static/care.js")),
        )
        .route(
            "/workspace.css",
            asset("text/css", include_str!("../static/workspace.css")),
        )
        .route(
            "/team.js",
            asset("text/javascript", include_str!("../static/team.js")),
        )
        .route(
            "/team.css",
            asset("text/css", include_str!("../static/team.css")),
        )
        .route("/api/team/contacts", post(team::contact))
        .merge(books::routes())
        .merge(supplies::routes())
        .merge(workforce::routes())
        .merge(perio_paths::routes())
        .merge(notation::routes())
        .merge(arch_model::routes())
        .merge(virtual_visits::routes())
        .merge(office::routes())
        .merge(scheduling::compare::routes())
        .merge(scheduling::travel::routes())
        .merge(scheduling::closures::routes())
        .merge(recurring::copy::routes())
        .merge(openings::routes())
        .merge(insights::routes())
        .merge(chairside::routes())
        .merge(notes::routes())
        .merge(series::routes())
        .merge(overlays::routes())
        .route(
            "/workday-model.js",
            asset(
                "text/javascript",
                include_str!("../static/workday-model.js"),
            ),
        )
        .route(
            "/workday.js",
            asset("text/javascript", include_str!("../static/workday.js")),
        )
        .route(
            "/workday.css",
            asset("text/css", include_str!("../static/workday.css")),
        )
        .merge(calendar::routes())
        .merge(insurance_cards::routes())
        .merge(coverage_intake::routes())
        .merge(translations::routes())
        .merge(consents::routes())
        .merge(screenings::routes())
        .merge(payers::routes())
        .merge(households::routes())
        .merge(duplicates::routes())
        .merge(office_calls::routes())
        .merge(photos::routes())
        .merge(staff_chat::routes())
        .merge(tasklists::routes())
        .merge(tissue::routes())
        .merge(pathology::routes())
        .merge(callbacks::routes())
        .merge(surgery::routes())
        .merge(endo::routes())
        .merge(summaries::routes())
        .merge(instruments::routes())
        .merge(campaigns::routes())
        .merge(feedback::routes())
        .merge(consults::routes())
        .merge(prospects::routes())
        .merge(sources::routes())
        .merge(income::routes())
        .merge(evidence::routes())
        .merge(cycles::routes())
        .merge(sequences::routes())
        .merge(preparation::routes())
        .merge(mailbox::routes())
        .merge(uploads::routes())
        .merge(sharing::routes())
        .merge(letters::routes())
        .merge(unbooked::routes())
        .merge(benefits::routes())
        .merge(discounts::routes())
        .merge(dicom::routes())
        .merge(memberships::routes())
        .merge(payment_requests::routes())
        .merge(installments::routes())
        .merge(financing::routes())
        .merge(departures::routes())
        .merge(aftercare::routes())
        .merge(predet::routes())
        .merge(diagnosis::routes())
        .merge(dentition::routes())
        .merge(prostheses::routes())
        .merge(labwork::routes())
        .merge(rx::routes())
        .merge(vitals::routes())
        .merge(notices::routes())
        .merge(implants::routes())
        .merge(ortho_claims::routes())
        .merge(ortho_billing::routes())
        .merge(ortho::routes())
        .merge(pivot::routes())
        .merge(activity::routes())
        .merge(retention::routes())
        .merge(patient_lists::routes())
        .merge(transfer::routes())
        .merge(copies::routes())
        .merge(recovery::routes())
        .merge(prior::routes())
        .merge(migration::routes())
        .merge(eligibility::routes())
        .merge(acknowledge::routes())
        .merge(exchange::routes())
        .merge(era::routes())
        .merge(cob::routes())
        .merge(recare::routes())
        .merge(reminders::routes())
        .merge(cashier::routes())
        .merge(revenue::routes())
        .merge(portal::routes())
        .merge(booking::routes())
        .merge(intake::routes())
        .merge(medical::routes())
        .merge(groups::routes())
        .merge(relatives::routes())
        .merge(answers::routes())
        .merge(packets::routes())
        .merge(care::routes())
        .route("/api/state", get(auth::workspace))
        .route("/api/form-templates/create", post(forms::create_template))
        .route(
            "/api/form-templates/{id}/versions",
            post(forms::version_template),
        )
        .route("/api/form-templates/{id}", put(forms::update_template))
        .merge(forms::prefill::routes())
        .route("/api/patient-forms/create", post(forms::create_form))
        .route("/api/patient-forms/{id}", put(forms::update_form))
        .route(
            "/api/patient-forms/{id}/finalize",
            post(forms::finalize_form),
        )
        .route("/api/patient-forms/{id}/export", get(forms::export))
        .route("/api/patient-forms/{id}/correct", post(forms::correct_form))
        .route("/api/reports/{name}", get(reports::run))
        .route(
            "/api/documents/{id}/metadata",
            put(imaging::update_metadata),
        )
        .route("/api/documents/{id}/image-edits", post(imaging::save_edit))
        .route("/api/payment-plans/create", post(payment_plans::create))
        .route("/api/payment-plans/{id}", get(payment_plans::detail))
        .route(
            "/api/payment-plans/{id}/payments",
            post(payment_plans::apply_payment),
        )
        .route("/api/payment-plans/{id}/close", post(payment_plans::close))
        .route("/api/refunds/create", post(refunds::create_refund))
        .route(
            "/api/insurance/billed-fees/assign",
            post(billed_fees::assign),
        )
        .route(
            "/api/insurance/billed-fees/preview",
            post(billed_fees::preview),
        )
        .route(
            "/api/procedures/pricing-context",
            get(billed_fees::draft_catalog),
        )
        .route(
            "/api/procedures/price-preview",
            post(billed_fees::preview_draft),
        )
        .route(
            "/api/pricing-preferences",
            post(pricing_preferences::publish),
        )
        .route("/api/procedure-catalog", post(procedure_catalog::publish))
        .route(
            "/api/procedure-catalog/preview",
            post(procedure_catalog::tools::preview),
        )
        .route(
            "/api/procedure-catalog/publish",
            post(procedure_catalog::tools::commit),
        )
        .route(
            "/catalog-model.js",
            asset(
                "text/javascript",
                include_str!("../static/catalog-model.js"),
            ),
        )
        .route(
            "/catalog.js",
            asset("text/javascript", include_str!("../static/catalog.js")),
        )
        .route(
            "/catalog.css",
            asset("text/css", include_str!("../static/catalog.css")),
        )
        .route("/api/provider-timing", post(provider_timing::publish))
        .route(
            "/api/procedures/time-preview",
            post(procedure_timing::preview),
        )
        .route("/api/procedures/{id}/timing", post(procedure_timing::edit))
        .route("/api/insurance/billed-fees/apply", post(billed_fees::apply))
        .route(
            "/api/insurance/plan-classification",
            post(billed_fees::classify_plan),
        )
        .route(
            "/api/insurance/fee-schedules",
            get(fee_schedules::catalog).post(fee_schedules::save_schedule),
        )
        .route(
            "/api/insurance/fee-schedules/assign",
            post(fee_schedules::assign),
        )
        .route(
            "/api/insurance/fee-schedules/preview",
            post(fee_schedules::tools::preview),
        )
        .route(
            "/api/insurance/fee-schedules/publish",
            post(fee_schedules::tools::commit),
        )
        .route("/api/recalls/{id}", put(recalls::update_recall))
        .route("/api/recalls/{id}/schedule", post(recalls::schedule))
        .route("/api/lab-cases/create", post(labs::create_case))
        .route("/api/lab-cases/{id}", put(labs::update_case))
        .route("/api/lab-cases/{id}/status", post(labs::case_status))
        .route("/api/insurance/estimate", post(insurance::estimate))
        .route(
            "/api/insurance/coordination-context",
            get(coordination::context),
        )
        .route(
            "/api/insurance/coordinated-estimate",
            post(coordination::estimate),
        )
        .route(
            "/api/insurance/benefits",
            get(insurance_benefits::detail).post(insurance_benefits::save_rules),
        )
        .route(
            "/api/insurance/exclusions",
            get(insurance_exclusions::detail).post(insurance_exclusions::save_rules),
        )
        .route("/api/enrollments/reorder", post(enrollments::reorder))
        .route("/api/enrollments/{id}/revise", post(enrollments::revise))
        .route("/api/enrollments/{id}/history", get(enrollments::history))
        .route(
            "/api/insurance-verification/queue",
            get(insurance_verification::work_queue),
        )
        .route(
            "/api/insurance-verification/history",
            get(insurance_verification::history),
        )
        .route(
            "/api/insurance-verification/review",
            post(insurance_verification::review),
        )
        .route("/api/appointments/{id}/edit", post(edit_appointment))
        .route(
            "/api/patients/{patient_id}/appointment-history/{id}/changes",
            get(appointment_history::changes),
        )
        .route(
            "/api/patients/{id}/appointment-history",
            get(appointment_history::history),
        )
        .route(
            "/api/patients/{id}/clinical-history",
            get(clinical_history::history),
        )
        .route(
            "/api/patients/{id}/clinical-history/print",
            get(clinical_history::print_snapshot),
        )
        .route(
            "/perio-model.js",
            asset("text/javascript", include_str!("../static/perio-model.js")),
        )
        .route(
            "/desktop-speech.js",
            asset(
                "text/javascript",
                include_str!("../static/desktop-speech.js"),
            ),
        )
        .route(
            "/speech.js",
            asset("text/javascript", include_str!("../static/speech.js")),
        )
        .route(
            "/dictation-model.js",
            asset(
                "text/javascript",
                include_str!("../static/dictation-model.js"),
            ),
        )
        .route(
            "/dictation.js",
            asset("text/javascript", include_str!("../static/dictation.js")),
        )
        .route(
            "/dictation.css",
            asset("text/css", include_str!("../static/dictation.css")),
        )
        .route(
            "/perio-commands.js",
            asset(
                "text/javascript",
                include_str!("../static/perio-commands.js"),
            ),
        )
        .route(
            "/perio-voice.js",
            asset("text/javascript", include_str!("../static/perio-voice.js")),
        )
        .route(
            "/speech.css",
            asset("text/css", include_str!("../static/speech.css")),
        )
        .route(
            "/perio-graphic-model.js",
            asset(
                "text/javascript",
                include_str!("../static/perio-graphic-model.js"),
            ),
        )
        .route(
            "/perio-graphic.js",
            asset(
                "text/javascript",
                include_str!("../static/perio-graphic.js"),
            ),
        )
        .route(
            "/perio-graphic.css",
            asset("text/css", include_str!("../static/perio-graphic.css")),
        )
        .route(
            "/perio.js",
            asset("text/javascript", include_str!("../static/perio.js")),
        )
        .route(
            "/perio.css",
            asset("text/css", include_str!("../static/perio.css")),
        )
        .route("/api/perio-exams/create", post(clinical::create_exam))
        .route("/api/perio-exams/{id}", put(clinical::update_exam))
        .route(
            "/api/perio-exams/{id}/finalize",
            post(clinical::finalize_exam),
        )
        .route("/api/patients/{id}/account", get(accounts::account))
        .route("/api/allocations/create", post(accounts::allocate))
        .route("/api/allocations/{id}/reverse", post(accounts::reverse))
        .route("/api/statements/create", post(statements::create))
        .route("/api/recurring-schedules/create", post(recurring::create))
        .route("/api/recurring-schedules/{id}", put(recurring::update))
        .route("/api/scheduling/calendar", get(recurring::calendar))
        .route("/api/scheduling/slots", get(scheduling::slots))
        .route("/api/backup", get(backup))
        .route("/api/patients/{id}/family", get(patients::family))
        .route("/api/patients/matches", post(patient_matches::search))
        .route("/api/tooth-positions/change", post(tooth_positions::change))
        .route(
            "/api/tooth-visibility/change",
            post(tooth_visibility::change),
        )
        .route(
            "/api/appointment-queue/{id}/slots",
            get(appointment_queue::slots),
        )
        .route("/api/appointment-queue", post(appointment_queue::create))
        .route("/api/appointment-queue/{id}", put(appointment_queue::edit))
        .route(
            "/api/appointment-queue/{id}/book",
            post(appointment_queue::book),
        )
        .route(
            "/api/appointment-queue/{id}/close",
            post(appointment_queue::close),
        )
        .route(
            "/api/appointments/{id}/unschedule",
            post(appointment_queue::unschedule),
        )
        .route(
            "/api/appointments/{id}/confirmation",
            post(confirmations::record_outcome),
        )
        .route(
            "/api/appointments/{id}/attendance",
            post(attendance::change),
        )
        .route(
            "/api/chart-annotations/{id}/export-context",
            get(chart_annotations::export_context),
        )
        .route(
            "/api/chart-annotations/capture",
            post(chart_annotations::capture),
        )
        .route(
            "/api/chart-annotations/{id}/revise",
            post(chart_annotations::revise),
        )
        .route(
            "/api/chart-annotations/save",
            post(chart_annotations::save_annotation),
        )
        .route("/api/claims/create", post(finance::create_claim))
        .route("/api/claims/{id}/status", put(finance::claim_status))
        .route("/api/claims/{id}/receive", post(finance::receive_claim))
        .route(
            "/api/claims/{id}/supplemental-receipt",
            post(claim_receipts::supplemental),
        )
        .route(
            "/api/claims/{id}/outcomes",
            get(claim_outcomes::detail).post(claim_outcomes::record_outcome),
        )
        .route("/api/treatment-plans/save", post(finance::save_plan))
        .route("/api/{kind}", post(create))
        .route("/api/{kind}/{id}", put(update))
        .route("/api/procedures/{id}/complete", post(complete))
        .route("/api/documents/{id}/file", get(file))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .with_state(db)
}
fn seed(c: &Connection) -> ApiResult<()> {
    if !list(c, "patients")?.is_empty() {
        return Ok(());
    }
    let day = Local::now().date_naive();
    for (i, name) in ["Alex Rivera", "Jamie Chen", "Sam Taylor", "Robin Patel"]
        .iter()
        .enumerate()
    {
        let p = insert(
            c,
            "patients",
            json!({"name":name,"dob":format!("199{}-04-12",i),"phone":format!("202-555-01{:02}",10+i),"email":format!("demo{}@example.com",i),"medical_alerts":if i==0{"Demo allergy: penicillin"}else{""}}),
        )?;
        insert(
            c,
            "appointments",
            json!({"patient_id":p["id"],"start":format!("{day}T{:02}:00",9+i),"end":format!("{day}T{:02}:45",9+i),"reason":(["New patient examination","Hygiene visit","Restorative consultation","Follow-up visit"][i]),"operatory":format!("Room {}",i%2+1)}),
        )?;
        insert(
            c,
            "procedures",
            json!({"patient_id":p["id"],"code":"DEMO-EXAM","description":"Demonstration examination","fee_cents":8500,"tooth":""}),
        )?;
    }
    insert(
        c,
        "tasks",
        json!({"title":"Review tomorrow’s schedule","due_date":day.to_string()}),
    )?;
    Ok(())
}
/// Open a local practice database and return the shared HTTP/desktop application router.
pub fn open_app(path: &std::path::Path, demo: bool) -> Result<Router, String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut c = Connection::open(path).map_err(|e| e.to_string())?;
    c.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    init(&c).map_err(|e| e.1)?;
    if demo {
        let tx = c.transaction().map_err(|e| e.to_string())?;
        seed(&tx).map_err(|e| e.1)?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    let db = Arc::new(Mutex::new(c));
    Ok(auth::protect(app(db.clone()), db))
}
/// Open the application for an HTTP server on `port`, which becomes its only trusted browser origin.
pub fn open_app_on_port(path: &std::path::Path, demo: bool, port: u16) -> Result<Router, String> {
    Ok(trust_port(open_app(path, demo)?, port))
}
fn trust_port(router: Router, port: u16) -> Router {
    router.layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            SERVER_PORT.scope(port, next.run(request))
        },
    ))
}

#[cfg(test)]
mod tests;

fn sha256_hex(payload: &str) -> String {
    sha256_bytes(payload.as_bytes())
}
fn sha256_bytes(payload: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(payload)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
