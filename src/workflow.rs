//! Shared boundaries for patient workflows that only accept server-built records.
use super::*;

/// Extra collections have dedicated write handlers. Including them in the
/// read projection must never opt them into the generic create/update API.
pub(super) fn kinds() -> impl Iterator<Item = &'static &'static str> {
    // Keep the iterator type flat as additional workflows join the state projection.
    const GROUPS: &[&[&str]] = &[
        recovery::planning::RECORDS,
        care::RECORDS,
        team::RECORDS,
        revenue::RECORDS,
        cashier::RECORDS,
        books::RECORDS,
        supplies::RECORDS,
        office::RECORDS,
        &[recurring::copy::COPIES, recurring::copy::UNDOS],
        insights::RECORDS,
        chairside::RECORDS,
        notes::RECORDS,
        series::RECORDS,
        &[arch_model::presentation::RECORD],
        &[virtual_visits::EVENT, virtual_visits::REVIEW],
        overlays::RECORDS,
        intake::RECORDS,
        medical::RECORDS,
        calendar::RECORDS,
        insurance_cards::RECORDS,
        coverage_intake::RECORDS,
        translations::RECORDS,
        consents::RECORDS,
        screenings::RECORDS,
        payers::RECORDS,
        tasklists::RECORDS,
        tissue::RECORDS,
        pathology::RECORDS,
        callbacks::RECORDS,
        surgery::RECORDS,
        endo::RECORDS,
        summaries::RECORDS,
        instruments::RECORDS,
        campaigns::RECORDS,
        feedback::RECORDS,
        consults::RECORDS,
        prospects::RECORDS,
        sources::RECORDS,
        evidence::RECORDS,
        &[income::credits::RUN],
        income::compensation::RECORDS,
        income::marketing::PRIVATE,
        cycles::RECORDS,
        sequences::RECORDS,
        preparation::RECORDS,
        mailbox::RECORDS,
        uploads::RECORDS,
        sharing::RECORDS,
        letters::RECORDS,
        unbooked::RECORDS,
        benefits::RECORDS,
        discounts::RECORDS,
        dicom::RECORDS,
        memberships::RECORDS,
        payment_requests::RECORDS,
        installments::RECORDS,
        financing::RECORDS,
        departures::RECORDS,
        aftercare::RECORDS,
        predet::RECORDS,
        diagnosis::RECORDS,
        dentition::RECORDS,
        prostheses::RECORDS,
        labwork::RECORDS,
        rx::RECORDS,
        vitals::RECORDS,
        notices::RECORDS,
        implants::RECORDS,
        ortho_claims::RECORDS,
        ortho_billing::RECORDS,
        ortho::RECORDS,
        retention::RECORDS,
        copies::RECORDS,
        prior::RECORDS,
        migration::RECORDS,
        eligibility::RECORDS,
        acknowledge::RECORDS,
        exchange::RECORDS,
        era::RECORDS,
        cob::RECORDS,
        recare::RECORDS,
        reminders::RECORDS,
        groups::RECORDS,
        openings::RECORDS,
        relatives::RECORDS,
        &[portal::representatives::GRANT],
        packets::RECORDS,
    ];
    GROUPS.iter().flat_map(|kinds| kinds.iter())
}
pub(super) fn global(kind: &str) -> bool {
    recovery::planning::RECORDS.contains(&kind)
        || revenue::GLOBAL.contains(&kind)
        || cashier::GLOBAL.contains(&kind)
        || kind == surgery::PANEL
        || kind == surgery::QUESTIONS
        || kind == preparation::RULE
        || kind == consents::rules::RULE
        || calendar::RECORDS.contains(&kind)
        || kind == translations::KIND
        || payers::RECORDS.contains(&kind)
        || tasklists::RECORDS.contains(&kind)
        || households::PRIVATE.contains(&kind)
        || duplicates::PRIVATE.contains(&kind)
        || office_calls::PRIVATE.contains(&kind)
        || kind == tasklists::PRIVATE
        || kind == tissue::TERM
        || kind == callbacks::RULE
        || kind == callbacks::RUN
        || instruments::GLOBAL.contains(&kind)
        || feedback::GLOBAL.contains(&kind)
        || campaigns::GLOBAL.contains(&kind)
        || income::marketing::PRIVATE.contains(&kind)
        || kind == prospects::INQUIRY
        || consults::incoming::PRIVATE.contains(&kind)
        || kind == prospects::HOLD
        || kind == prospects::routing::POLICY
        || kind == sources::SOURCE
        || kind == evidence::POLICY
        || kind == income::credits::RUN
        || income::compensation::RECORDS.contains(&kind)
        || matches!(
            kind,
            cycles::BATCH
                | cycles::LOG
                | cycles::ASSIGN
                | cycles::MESSAGE
                | cycles::late::RULE
                | cycles::late::RUN
        )
        || letters::GLOBAL.contains(&kind)
        || kind == unbooked::BATCH
        || kind == benefits::contracts::VERSION
        || kind == benefits::substitutions::VERSION
        || kind == benefits::categories::VERSION
        || kind == benefits::limits::EDITION
        || kind == benefits::POLICY
        || kind == memberships::PLAN
        || kind == installments::BATCH
        || kind == "plan_task_runs"
        || kind == aftercare::TEMPLATE
        || diagnosis::GLOBAL.contains(&kind)
        || labwork::GLOBAL.contains(&kind)
        || rx::GLOBAL.contains(&kind)
        || notices::RECORDS.contains(&kind)
        || ortho_claims::GLOBAL.contains(&kind)
        || retention::GLOBAL.contains(&kind)
        || migration::RECORDS.contains(&kind)
        || acknowledge::RECORDS.contains(&kind)
        || exchange::GLOBAL.contains(&kind)
        || era::RECORDS.contains(&kind)
        || recare::GLOBAL.contains(&kind)
        || reminders::GLOBAL.contains(&kind)
        || books::RECORDS.contains(&kind)
        || supplies::RECORDS.contains(&kind)
        || kind == office::SETUP
        || kind == office::picker::PREFERENCE
        || kind == perio_paths::KIND
        || kind == notation::KIND
        || auth::permissions::PRIVATE.contains(&kind)
        || workforce::PRIVATE.contains(&kind)
        || office::GLOBAL.contains(&kind)
        || matches!(kind, recurring::copy::COPIES | recurring::copy::UNDOS)
        || insights::RECORDS.contains(&kind)
        || patient_lists::PRIVATE.contains(&kind)
        || matches!(kind, "report_views" | "analysis_views")
        || kind == "chart_buttons"
        || matches!(kind, notes::RULES | notes::ASSIGNMENTS)
        || kind == "progress_templates"
        || kind == "image_mounts"
        || kind == "medical_terms"
        || matches!(kind, "form_packets" | packets::BATCH)
        || kind == "intake_mappings"
}

pub(super) fn object(v: &Value, keys: &[&str]) -> ApiResult<()> {
    let map = v.as_object().ok_or_else(|| bad("Expected a JSON object"))?;
    if map.keys().any(|key| !keys.contains(&key.as_str())) {
        return Err(bad("Unexpected field in this request"));
    }
    Ok(())
}

pub(super) fn optional<'a>(v: &'a Value, field: &str) -> ApiResult<&'a str> {
    if v.get(field).is_none() {
        return Ok("");
    }
    optional_text(v, field)?;
    Ok(v[field].as_str().unwrap().trim())
}

pub(super) fn on_patient(c: &Connection, patient_id: i64, kind: &str, id: i64) -> ApiResult<Value> {
    let item = record(c, kind, id)?;
    if item["patient_id"] != patient_id {
        return Err(bad("The selected record belongs to another patient"));
    }
    Ok(item)
}

pub(super) fn linked(
    c: &Connection,
    v: &Value,
    field: &str,
    kind: &str,
) -> ApiResult<Option<Value>> {
    if v[field].is_null() {
        return Ok(None);
    }
    on_patient(c, integer(v, "patient_id")?, kind, integer(v, field)?).map(Some)
}

pub(super) fn past_day(v: &Value, key: &str) -> ApiResult<NaiveDate> {
    let day = canonical_day(text(v, key)?)?;
    if day > Local::now().date_naive() {
        return Err(bad("The recorded date cannot be in the future"));
    }
    Ok(day)
}

/// The caller supplies only domain fields. Identity, timestamps and revision
/// numbers come from the session and the current row inside the transaction.
pub(super) fn create(c: &Connection, kind: &str, mut item: Value) -> ApiResult<Value> {
    item["recorded_by"] = json!(auth::actor_snapshot());
    item["revision"] = json!(1);
    insert(c, kind, item)
}

pub(super) fn check_revision(item: &Value, input: &Value) -> ApiResult<()> {
    if integer(input, "revision")? != integer(item, "revision")? {
        return Err(conflict(
            "This record changed. Refresh and review before saving.",
        ));
    }
    Ok(())
}

pub(super) fn transition(
    c: &Connection,
    kind: &str,
    item: &mut Value,
    mut event: Value,
) -> ApiResult<()> {
    let id = integer(item, "id")?;
    let status = text(&event, "status")?.to_owned();
    event["recorded_by"] = json!(auth::actor_snapshot());
    event["recorded_at"] = json!(Utc::now().to_rfc3339());
    item["status"] = json!(status);
    item["revision"] = json!(integer(item, "revision")? + 1);
    item["events"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid event history"))?
        .push(event);
    save(c, kind, id, item)?;
    audit(c, &status, kind, id)
}

/// Bind retries of a confirmed record to the original request and staff member.
pub(super) fn signed_attempt(
    c: &Connection,
    kind: &str,
    v: &Value,
) -> ApiResult<(String, Option<Value>)> {
    if v["confirm"] != true {
        return Err(bad("Review and confirm before saving this record"));
    }
    let id = text(v, "request_id")?;
    if !(16..=128).contains(&id.len()) {
        return Err(bad("Missing request identifier"));
    }
    let fingerprint = sha256_hex(&json!([v, auth::actor_snapshot()]).to_string());
    let prior = lookups::request(c, kind, id)?;
    if prior
        .as_ref()
        .is_some_and(|x| x["fingerprint"] != fingerprint)
    {
        return Err(conflict("This request already signed a different record"));
    }
    Ok((fingerprint, prior))
}
