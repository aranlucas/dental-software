use super::*;
use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{
    extract::Request,
    middleware::{self, Next},
};
use rand::{TryRng, rngs::SysRng};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub(super) struct Actor {
    pub id: i64,
    pub name: String,
    pub role: String,
    pub station: String,
}
tokio::task_local! {static ACTOR:Actor;}
pub(super) fn current_actor() -> Option<Actor> {
    ACTOR.try_with(Clone::clone).ok()
}
/// The signed-in staff member as stored in history records.
pub(super) fn actor_snapshot() -> Option<Value> {
    current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}))
}
/// Long running exports must still have the original administrator session
/// when the response is ready. The recheck does not extend the idle window.
pub(super) fn recheck_admin(c: &Connection, headers: &HeaderMap) -> ApiResult<()> {
    let actor = access::identify(c, headers, false)?;
    if actor.role != "admin"
        || !current_actor().is_some_and(|before| before.role == "admin" && before.id == actor.id)
    {
        return Err(forbidden());
    }
    Ok(())
}
pub(crate) fn survey_scope<T>(f: impl FnOnce() -> T) -> T {
    ACTOR.sync_scope(
        Actor {
            id: 0,
            name: "Survey pass".into(),
            role: "survey".into(),
            station: String::new(),
        },
        f,
    )
}
pub(crate) fn specialist_scope<T>(f: impl FnOnce() -> T) -> T {
    ACTOR.sync_scope(
        Actor {
            id: 0,
            name: "Specialist pass".into(),
            role: "specialist".into(),
            station: String::new(),
        },
        f,
    )
}
/// A new visitor has no chart. Give the kiosk its own audit identity.
pub(crate) fn welcome_scope<T>(f: impl FnOnce() -> T) -> T {
    ACTOR.sync_scope(
        Actor {
            id: 0,
            name: "First visit kiosk".into(),
            role: "visitor".into(),
            station: String::new(),
        },
        f,
    )
}
/// Patient actions have a distinct non-staff attribution in record histories.
pub(super) fn patient_scope<T>(patient_id: i64, f: impl FnOnce() -> T) -> T {
    ACTOR.sync_scope(
        Actor {
            id: 0,
            name: format!("Patient portal #{patient_id}"),
            role: "patient_portal".into(),
            station: String::new(),
        },
        f,
    )
}

pub(super) fn schema(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS staff(id INTEGER PRIMARY KEY,username TEXT NOT NULL UNIQUE,display_name TEXT NOT NULL,password_hash TEXT NOT NULL,role TEXT NOT NULL,active INTEGER NOT NULL);CREATE TABLE IF NOT EXISTS sessions(token_hash TEXT PRIMARY KEY,staff_id INTEGER NOT NULL REFERENCES staff(id),expires_at INTEGER NOT NULL);CREATE TABLE IF NOT EXISTS auth_attempts(username TEXT PRIMARY KEY,failures INTEGER NOT NULL,locked_until INTEGER NOT NULL);")?;
    Ok(())
}
fn unauthorized() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        "Authentication required or credentials invalid".into(),
    )
}
fn forbidden() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Your role cannot perform this action".into(),
    )
}
fn username(v: &Value) -> ApiResult<String> {
    let name = text(v, "username")?.to_lowercase();
    if name.len() > 100
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-@".contains(c))
    {
        return Err(bad("Username must be 1–100 letters, digits, or ._-@"));
    }
    Ok(name)
}
fn hash_password(v: &Value) -> ApiResult<String> {
    let p = v["password"]
        .as_str()
        .ok_or_else(|| bad("Password required"))?;
    if p.len() < 12 || p.len() > 256 {
        return Err(bad("Password must be 12–256 bytes"));
    }
    Argon2::default()
        .hash_password(p.as_bytes())
        .map(|h| h.to_string())
        .map_err(|_| bad("Unable to hash password"))
}
fn staff(c: &Connection, id: i64) -> ApiResult<Value> {
    c.query_row("SELECT id,username,display_name,role,active FROM staff WHERE id=?",[id],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"username":r.get::<_,String>(1)?,"display_name":r.get::<_,String>(2)?,"role":r.get::<_,String>(3)?,"active":r.get::<_,bool>(4)?}))).optional()?.ok_or_else(||ApiError(StatusCode::NOT_FOUND,"Staff member not found".into()))
}
fn digest(token: &str) -> String {
    STANDARD.encode(Sha256::digest(token.as_bytes()))
}
pub(super) fn token(headers: &HeaderMap) -> ApiResult<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .filter(|t| t.len() <= 128)
        .ok_or_else(unauthorized)
}
use access::start as session;
pub(super) mod access;
pub(super) mod factor;
pub(super) mod permissions;
fn role(v: &Value) -> ApiResult<()> {
    choice(
        v,
        "role",
        &["admin", "clinician", "billing", "receptionist", "read_only"],
    )
}
fn administrator() -> ApiResult<()> {
    if current_actor().is_some_and(|a| a.role == "admin") {
        Ok(())
    } else {
        Err(forbidden())
    }
}

pub(super) fn can_read_kind(role: &str, k: &str) -> bool {
    if recovery::planning::RECORDS.contains(&k) || campaigns::RECORDS.contains(&k) {
        return role == "admin";
    }
    if feedback::RECORDS.contains(&k) {
        return role == "admin";
    }
    if k == prospects::routing::POLICY {
        return role == "admin";
    }
    if prospects::RECORDS.contains(&k) {
        return matches!(role, "admin" | "receptionist");
    }
    if matches!(k, recurring::copy::COPIES | recurring::copy::UNDOS)
        || k == portal::representatives::GRANT
        || income::compensation::RECORDS.contains(&k)
        || income::marketing::PRIVATE.contains(&k)
        || k == evidence::PROOF
        || migration::RECORDS.contains(&k)
        || copies::RECORDS.contains(&k)
    {
        return role == "admin";
    }
    if insurance_cards::RECORDS.contains(&k) {
        return role == "admin";
    }
    if coverage_intake::RECORDS.contains(&k) {
        return matches!(role, "admin" | "billing");
    }
    if role == "admin" || role == "read_only" {
        return true;
    }
    if matches!(k, "procedure_catalog_versions" | "provider_timing_versions") {
        return ["clinician", "billing"].contains(&role);
    }
    if supplies::RECORDS.contains(&k) {
        return if matches!(k, "supply_invoices" | "supply_settlements") {
            role == "billing"
        } else {
            role == "clinician"
                || (role == "billing"
                    && matches!(
                        k,
                        "suppliers" | "supply_receipts" | "supply_orders" | "supply_items"
                    ))
        };
    }
    if insights::RECORDS.contains(&k)
        || revenue::RECORDS.contains(&k)
        || cashier::RECORDS.contains(&k)
        || books::RECORDS.contains(&k)
    {
        return role == "billing";
    }
    if k == "contact_intakes" {
        return matches!(role, "clinician" | "receptionist");
    }
    if matches!(k, "health_intakes" | "intake_mappings") {
        return role == "clinician";
    }
    if care::RECORDS.contains(&k)
        || chairside::RECORDS.contains(&k)
        || notes::RECORDS.contains(&k)
        || k == arch_model::presentation::RECORD
        || k == virtual_visits::EVENT
        || k == virtual_visits::REVIEW
        || series::RECORDS.contains(&k)
        || overlays::RECORDS.contains(&k)
        || medical::RECORDS.contains(&k)
        || packets::RECORDS.contains(&k)
    {
        return role == "clinician";
    }
    let clinical = [
        "procedures",
        "notes",
        "tooth_findings",
        "tooth_positions",
        "tooth_visibility",
        "chart_annotations",
        "perio_exams",
        "treatment_plans",
        "documents",
        "laboratories",
        "lab_cases",
        "image_edits",
        "document_revisions",
        "form_templates",
        "form_template_versions",
        "patient_forms",
    ];
    let financial = [
        "ledger",
        "allocations",
        "refunds",
        "payment_plans",
        "payment_plan_payments",
        "claims",
        "statements",
        "insurance_benefit_versions",
        "insurance_exclusion_versions",
        "insurance_plan_classifications",
        "claim_outcomes",
        "claim_supplemental_receipts",
        "fee_schedules",
        "fee_schedule_versions",
        "fee_schedule_assignments",
        "billed_fee_assignments",
        "billed_fee_refreshes",
        "initial_fee_prices",
        "pricing_preference_versions",
        "clinics",
        "insurance_verifications",
        "insurance_plans",
        "enrollments",
        "enrollment_revisions",
        "enrollment_priority_changes",
    ];
    let common = [
        "patients",
        "appointments",
        "attendance_events",
        "confirmation_events",
        "appointment_queue",
        "tasks",
        "recalls",
        "providers",
        "operatories",
        "schedules",
        "recurring_schedules",
    ];
    team::RECORDS.contains(&k)
        || calendar::RECORDS.contains(&k)
        || translations::RECORDS.contains(&k) && role == "clinician"
        || consents::RECORDS.contains(&k) && role == "clinician"
        || screenings::RECORDS.contains(&k) && role == "clinician"
        || payers::RECORDS.contains(&k) && role == "billing"
        || tasklists::RECORDS.contains(&k)
        || tissue::RECORDS.contains(&k) && role == "clinician"
        || pathology::RECORDS.contains(&k) && role == "clinician"
        || callbacks::RECORDS.contains(&k) && role == "clinician"
        || surgery::RECORDS.contains(&k) && role == "clinician"
        || endo::RECORDS.contains(&k) && role == "clinician"
        || summaries::RECORDS.contains(&k) && role == "clinician"
        || instruments::RECORDS.contains(&k) && role == "clinician"
        || consults::RECORDS.contains(&k) && role == "clinician"
        || sources::RECORDS.contains(&k)
        || (evidence::RECORDS.contains(&k) || k == income::credits::RUN) && role == "billing"
        || cycles::RECORDS.contains(&k) && role == "billing"
        || sequences::RECORDS.contains(&k) && matches!(role, "receptionist" | "clinician")
        || mailbox::RECORDS.contains(&k)
        || uploads::RECORDS.contains(&k) && role == "clinician"
        || sharing::RECORDS.contains(&k) && role == "clinician"
        || letters::RECORDS.contains(&k)
        || unbooked::RECORDS.contains(&k) && role == "billing"
        || benefits::RECORDS.contains(&k) && role == "billing"
        || discounts::RECORDS.contains(&k) && role == "billing"
        || dicom::RECORDS.contains(&k) && role == "clinician"
        || memberships::RECORDS.contains(&k) && role == "billing"
        || payment_requests::RECORDS.contains(&k) && role == "billing"
        || installments::RECORDS.contains(&k) && role == "billing"
        || financing::RECORDS.contains(&k) && role == "billing"
        || k == departures::EVENT
        || k == departures::BILLING && role == "billing"
        || aftercare::RECORDS.contains(&k) && role == "clinician"
        || predet::RECORDS.contains(&k) && role == "billing"
        || diagnosis::RECORDS.contains(&k) && role == "clinician"
        || dentition::RECORDS.contains(&k) && role == "clinician"
        || prostheses::RECORDS.contains(&k) && role == "clinician"
        || labwork::RECORDS.contains(&k) && role == "clinician"
        || rx::RECORDS.contains(&k) && role == "clinician"
        || vitals::RECORDS.contains(&k) && role == "clinician"
        || notices::RECORDS.contains(&k) && role == "clinician"
        || implants::RECORDS.contains(&k) && role == "clinician"
        || ortho_claims::RECORDS.contains(&k) && role == "billing"
        || ortho_billing::RECORDS.contains(&k) && role == "billing"
        || ortho::RECORDS.contains(&k) && role == "clinician"
        || retention::RECORDS.contains(&k) && matches!(role, "clinician" | "receptionist")
        || prior::RECORDS.contains(&k) && role == "clinician"
        || eligibility::RECORDS.contains(&k) && matches!(role, "billing" | "receptionist")
        || acknowledge::RECORDS.contains(&k) && role == "billing"
        || exchange::RECORDS.contains(&k) && role == "billing"
        || era::RECORDS.contains(&k) && role == "billing"
        || cob::RECORDS.contains(&k) && role == "billing"
        || recare::RECORDS.contains(&k)
            && (role == "clinician" || (role == "receptionist" && k == "recare_types"))
        || reminders::RECORDS.contains(&k) && role != "billing"
        || groups::RECORDS.contains(&k)
        || openings::RECORDS.contains(&k)
        || relatives::RECORDS.contains(&k)
        || office::RECORDS.contains(&k) && (k != office::MOVE || role == "receptionist")
        || common.contains(&k)
        || (role == "clinician" && clinical.contains(&k))
        || (role == "billing" && financial.contains(&k))
}
fn allowed(role: &str, method: &str, path: &str) -> bool {
    if role == "admin" {
        return true;
    }
    if path == "/api/duplicates/timeline" {
        return method == "POST" && matches!(role, "clinician" | "read_only");
    }
    if path == "/api/payers/terms/compare" {
        return method == "POST" && matches!(role, "billing" | "read_only");
    }
    if path == "/api/scheduling/compare" {
        return method == "POST" && matches!(role, "clinician" | "receptionist" | "read_only");
    }
    if path == "/api/supplies/sites" {
        return method == "POST" && matches!(role, "clinician" | "read_only");
    }
    if path.starts_with("/api/photos/") {
        return (method == "GET"
            && matches!(role, "billing" | "clinician" | "receptionist" | "read_only"))
            || (method == "POST"
                && matches!(path, "/api/photos/change" | "/api/photos/access")
                && matches!(role, "clinician" | "receptionist"));
    }
    if path.starts_with("/api/households/") {
        return method == "POST"
            && match path {
                "/api/households/preview" | "/api/households/register" => role == "receptionist",
                "/api/households/move/preview"
                | "/api/households/move"
                | "/api/households/contact/preview"
                | "/api/households/contact" => {
                    matches!(role, "billing" | "receptionist")
                }
                "/api/households/history" | "/api/households/contact/log" => {
                    matches!(role, "billing" | "receptionist" | "read_only")
                }
                _ => false,
            };
    }
    if path.starts_with("/api/duplicates/") {
        return role == "receptionist"
            && method == "POST"
            && matches!(
                path,
                "/api/duplicates/board" | "/api/duplicates/compare" | "/api/duplicates/review"
            );
    }
    if path.starts_with("/api/office-calls/") {
        return matches!(role, "clinician" | "billing" | "receptionist")
            && match method {
                "GET" => matches!(path, "/api/office-calls/signal" | "/api/office-calls/board"),
                "POST" => matches!(
                    path,
                    "/api/office-calls/request" | "/api/office-calls/respond"
                ),
                _ => false,
            };
    }
    if path.starts_with("/api/staff-chat/") {
        return matches!(role, "clinician" | "billing" | "receptionist")
            && match method {
                "GET" => {
                    matches!(path, "/api/staff-chat/signal" | "/api/staff-chat/list")
                        || path.starts_with("/api/staff-chat/history/")
                }
                "POST" => matches!(path, "/api/staff-chat/mark" | "/api/staff-chat/send"),
                _ => false,
            };
    }
    if path.starts_with("/api/representatives/") {
        return false;
    }
    if path.starts_with("/api/factor/") {
        return method == "POST"
            && matches!(
                path,
                "/api/factor/begin" | "/api/factor/enable" | "/api/factor/change"
            );
    }
    if path.starts_with("/api/activity/") {
        return method == "POST" && path == "/api/activity/section";
    }
    if path == "/api/access/dictation" {
        return method == "GET" && role == "clinician";
    }
    if path.starts_with("/api/access/") {
        return matches!(
            (method, path),
            ("GET", "/api/access/sessions")
                | (
                    "POST",
                    "/api/access/activity"
                        | "/api/access/sign-out"
                        | "/api/access/label"
                        | "/api/access/password"
                )
        );
    }
    if path == "/api/auth/me" || path == "/api/auth/logout" {
        return true;
    }
    if path.starts_with("/api/care/documentation/") {
        return method == "POST"
            && match path {
                "/api/care/documentation/report" => matches!(role, "read_only" | "clinician"),
                "/api/care/documentation/assign" => role == "clinician",
                _ => false,
            };
    }
    if (path.starts_with("/api/surgery/report/") || path.starts_with("/api/pathology/requisition/"))
        && method == "GET"
    {
        return matches!(role, "clinician" | "read_only");
    }
    if matches!(path, "/api/notices/view" | "/api/instruments/trace") && method == "GET" {
        return matches!(role, "clinician" | "read_only");
    }
    if path.starts_with("/api/ortho-claims/") && method == "GET" {
        return matches!(role, "billing" | "read_only");
    }
    if path.starts_with("/api/ortho-billing/") && method == "GET" {
        return matches!(role, "billing" | "read_only");
    }
    if path.starts_with("/api/retention/") && method == "GET" {
        return matches!(role, "clinician" | "receptionist" | "read_only");
    }
    if path.starts_with("/api/marketing/") {
        return false;
    }
    if path.starts_with("/api/income/compensation/") {
        return false;
    }
    if matches!(path, "/api/income/receivables" | "/api/income/referrals") {
        return method == "POST" && matches!(role, "billing" | "read_only");
    }
    if path == "/api/income/credits" {
        return method == "GET" && matches!(role, "billing" | "read_only");
    }
    if path.starts_with("/api/income/") && path != "/api/income/report" {
        return role == "billing" && method == "POST";
    }
    if path == "/api/income/report" {
        return method == "POST" && matches!(role, "billing" | "read_only");
    }
    if path.starts_with("/api/analysis/") {
        return method == "POST" && role != "read_only";
    }
    if path.starts_with("/api/patient-lists/") {
        return method == "POST" && (path == "/api/patient-lists/run" || role != "read_only");
    }
    if path.starts_with("/api/eligibility/") && method == "GET" {
        return matches!(role, "billing" | "receptionist" | "read_only");
    }
    if (path.starts_with("/api/era/") || path.starts_with("/api/exchange/")) && method == "GET" {
        return matches!(role, "billing" | "read_only");
    }
    if (path == "/api/departures/day" || path == "/api/preparation/day") && method == "GET" {
        return true;
    }
    if path.starts_with("/api/evidence/") && method == "GET" {
        return path == "/api/evidence/work"
            && matches!(role, "billing" | "read_only" | "clinician");
    }
    if path.starts_with("/api/cycles/") && method == "GET" {
        return matches!(role, "billing" | "read_only");
    }
    if path.starts_with("/api/cashier/walkouts/") && method == "GET" {
        return matches!(role, "billing" | "read_only");
    }
    if path == "/api/cob/queue" && method == "GET" {
        return matches!(role, "billing" | "read_only");
    }
    if path.starts_with("/api/packets/") {
        return (role == "clinician"
            && matches!(
                path,
                "/api/packets/prepare" | "/api/packets/batch-preview" | "/api/packets/batch"
            )
            && method == "POST")
            || (matches!(role, "clinician" | "read_only")
                && path == "/api/packets/due"
                && method == "GET");
    }
    if path.starts_with("/api/insights/") {
        return (matches!(path, "/api/insights/capacity" | "/api/insights/providers")
            && method == "GET")
            || (role == "billing"
                && method == "POST"
                && matches!(path, "/api/insights/views" | "/api/insights/archive"));
    }
    if path.starts_with("/api/workforce/") {
        return (method == "GET" && path == "/api/workforce/view")
            || (role != "read_only"
                && method == "POST"
                && matches!(
                    path,
                    "/api/workforce/clock"
                        | "/api/workforce/corrections"
                        | "/api/workforce/leave"
                        | "/api/workforce/withdraw"
                        | "/api/workforce/submit"
                ));
    }
    if path == "/api/backup"
        || path.starts_with("/api/recovery/")
        || path.starts_with("/api/copies/")
        || path.starts_with("/api/transfer/")
        || path.starts_with("/api/staff")
    {
        return false;
    }
    if path.starts_with("/api/insurance-verification/") {
        return (method == "GET" && ["billing", "receptionist", "read_only"].contains(&role))
            || (method != "GET" && ["billing", "receptionist"].contains(&role));
    }
    if path == "/api/procedures/pricing-context" {
        return method == "GET" && role == "clinician";
    }
    if method == "GET" && path == "/api/insurance/coordination-context" {
        return role == "billing";
    }
    if method == "GET" && path.starts_with("/api/claims/") && path.ends_with("/outcomes") {
        return ["billing", "read_only"].contains(&role);
    }
    if method == "GET" && path == "/api/insurance/fee-schedules" {
        return ["billing", "read_only"].contains(&role);
    }
    if method == "GET" && ["/api/insurance/benefits", "/api/insurance/exclusions"].contains(&path) {
        return ["billing", "read_only"].contains(&role);
    }
    if method == "GET" && path.starts_with("/api/enrollments/") && path.ends_with("/history") {
        return ["billing", "read_only"].contains(&role);
    }
    if method == "GET" && path.starts_with("/api/dicom/") && path.ends_with("/samples") {
        return matches!(role, "clinician" | "read_only");
    }
    if path == "/api/unbooked/queue" {
        return method == "GET"
            && matches!(role, "billing" | "receptionist" | "clinician" | "read_only");
    }
    if method == "GET" && path == "/api/memberships/register" {
        return matches!(role, "billing" | "read_only");
    }
    if path == "/api/feedback/invitations" {
        return false;
    }
    if path == "/api/feedback/work" {
        return method == "GET" && role == "receptionist";
    }
    if path == "/api/consults/incoming" {
        return method == "GET" && role == "clinician";
    }
    if method == "GET" {
        if path.starts_with("/api/books/") {
            return matches!(role, "billing" | "read_only");
        }
        if path.starts_with("/api/reports/") {
            return path == "/api/reports/recalls" || ["billing", "read_only"].contains(&role);
        }
        if path.starts_with("/api/patients/")
            && (path.ends_with("/appointment-history")
                || (path.contains("/appointment-history/") && path.ends_with("/changes")))
        {
            return ["clinician", "billing", "receptionist", "read_only"].contains(&role);
        }
        if path.contains("clinical-history") {
            return ["clinician", "read_only"].contains(&role);
        }
        if path.starts_with("/api/installments/")
            || path.starts_with("/api/financing/")
            || path.starts_with("/api/payment-plans/")
            || path.ends_with("/account")
            || path.ends_with("/family")
        {
            return ["billing", "read_only"].contains(&role);
        }
        if path.starts_with("/api/documents/")
            || path.starts_with("/api/patient-forms/")
            || (path.starts_with("/api/chart-annotations/") && path.ends_with("/export-context"))
        {
            return ["clinician", "read_only"].contains(&role);
        }
        return path == "/api/state"
            || path == "/api/scheduling/slots"
            || path == "/api/scheduling/calendar"
            || (path.starts_with("/api/appointment-queue/") && path.ends_with("/slots"));
    }
    if path == "/api/consents/requirements" {
        return false;
    }
    if matches!(path, "/api/consents/document" | "/api/consents/requests")
        || path == "/api/care/images/sheet"
        || path.starts_with("/api/care/cases/") && path.ends_with("/handout")
        || path.starts_with("/api/care/decisions/") && path.ends_with("/evidence")
    {
        return method == "POST" && matches!(role, "clinician" | "read_only");
    }
    if path == "/api/benefits/visit" {
        return method == "POST" && role == "clinician";
    }
    if path == "/api/benefits/schedule" {
        return method == "POST"
            && matches!(role, "billing" | "clinician" | "receptionist" | "read_only");
    }
    if path == "/api/benefits/action" {
        return method == "POST" && matches!(role, "billing" | "clinician" | "receptionist");
    }
    if matches!(
        path,
        "/api/benefits/balance"
            | "/api/benefits/coordination"
            | "/api/benefits/estimate"
            | "/api/benefits/copy"
            | "/api/benefits/substitutions/check"
            | "/api/benefits/contracts/check"
    ) {
        return method == "POST" && matches!(role, "billing" | "read_only");
    }
    if path == "/api/memberships/simulate" {
        return method == "POST" && matches!(role, "billing" | "read_only");
    }
    if matches!(
        path,
        "/api/letters/check" | "/api/letters/word" | "/api/preparation/slips"
    ) {
        return method == "POST"
            && matches!(role, "billing" | "receptionist" | "clinician" | "read_only");
    }
    if path == "/api/summaries/check" && method == "POST" {
        return matches!(role, "clinician" | "read_only");
    }
    if role == "read_only" {
        return false;
    }
    let k = path
        .strip_prefix("/api/")
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("");
    if path.starts_with("/api/books/") {
        return role == "billing" && matches!(path, "/api/books/deposits" | "/api/books/close");
    }
    if path == "/api/office/preference" {
        return method == "POST" && matches!(role, "receptionist" | "clinician" | "billing");
    }
    if path.starts_with("/api/office/") {
        return (matches!(
            path,
            "/api/office/homes/preview" | "/api/office/homes/apply"
        ) && method == "POST"
            && role == "receptionist")
            || path == "/api/office/home"
                && matches!(role, "receptionist" | "clinician" | "billing");
    }
    if path.starts_with("/api/supplies/") {
        return role == "clinician"
            && method == "POST"
            && matches!(
                path,
                "/api/supplies/orders"
                    | "/api/supplies/use"
                    | "/api/supplies/holds"
                    | "/api/supplies/transfers"
                    | "/api/supplies/transfers/action"
                    | "/api/supplies/counts/step"
            );
    }
    if path.starts_with("/api/revenue/") || path.starts_with("/api/cashier/") {
        return role == "billing";
    }
    if path.starts_with("/api/reminders/") {
        return !path.starts_with("/api/reminders/rules")
            && method == "POST"
            && matches!(role, "clinician" | "receptionist");
    }
    if path.starts_with("/api/recare/") {
        return method == "POST"
            && (role == "clinician" && !path.starts_with("/api/recare/types")
                || role == "receptionist" && path == "/api/recare/enroll");
    }
    if path.starts_with("/api/cob/") {
        return role == "billing" && method == "POST";
    }
    if path.starts_with("/api/era/") {
        return role == "billing" && method == "POST";
    }
    if path.starts_with("/api/exchange/") {
        return role == "billing"
            && method == "POST"
            && !path.starts_with("/api/exchange/profiles");
    }
    if path.starts_with("/api/acknowledge/") {
        return role == "billing" && method == "POST";
    }
    if path.starts_with("/api/eligibility/") {
        return matches!(role, "billing" | "receptionist") && method == "POST";
    }
    if path.starts_with("/api/migration/") {
        return false;
    }
    if path.starts_with("/api/prior/") {
        return role == "clinician" && method == "POST";
    }
    if path.starts_with("/api/retention/") {
        return method == "POST"
            && path == "/api/retention/record"
            && matches!(role, "clinician" | "receptionist");
    }
    if path.starts_with("/api/ortho/") {
        return role == "clinician" && method == "POST";
    }
    if path.starts_with("/api/ortho-billing/") {
        return role == "billing" && method == "POST";
    }
    if path.starts_with("/api/ortho-claims/") {
        return role == "billing" && method == "POST";
    }
    if path.starts_with("/api/implants/") {
        return role == "clinician" && method == "POST";
    }
    if path.starts_with("/api/notices/") {
        return method == "POST"
            && role == "clinician"
            && matches!(
                path,
                "/api/notices/preview" | "/api/notices/open" | "/api/notices/review"
            );
    }
    if path.starts_with("/api/vitals/") {
        return role == "clinician" && method == "POST";
    }
    if path.starts_with("/api/rx/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/labwork/") {
        return method == "POST" && role == "clinician" && path != "/api/labwork/services";
    }
    if path.starts_with("/api/prostheses/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/dentition/") {
        return role == "clinician";
    }
    if path.starts_with("/api/diagnosis/") {
        return role == "clinician" && path == "/api/diagnosis/review";
    }
    if path.starts_with("/api/predet/") {
        return role == "billing" && method == "POST";
    }
    if path.starts_with("/api/aftercare/") {
        return role == "clinician";
    }
    if path.starts_with("/api/departures/") {
        return matches!(role, "clinician" | "receptionist" | "billing");
    }
    if path.starts_with("/api/financing/") {
        return role == "billing";
    }
    if path.starts_with("/api/installments/") {
        return role == "billing";
    }
    if path == "/api/memberships/estimate" {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/memberships/") {
        return method == "POST" && role == "billing" && path != "/api/memberships/publish";
    }
    if path.starts_with("/api/payment-requests/") {
        return role == "billing";
    }
    if path.starts_with("/api/dicom/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/discounts/") {
        return method == "POST" && role == "billing";
    }
    if path.starts_with("/api/benefits/") {
        return method == "POST" && role == "billing";
    }
    if path == "/api/unbooked/record" {
        return method == "POST" && matches!(role, "billing" | "receptionist" | "clinician");
    }
    if path == "/api/unbooked/tasks" {
        return method == "POST" && role == "billing";
    }
    if path.starts_with("/api/letters/") {
        return method == "POST"
            && path != "/api/letters/templates"
            && matches!(role, "billing" | "receptionist" | "clinician");
    }
    if path.starts_with("/api/sharing/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/uploads/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/mailbox/") {
        return method == "POST" && matches!(role, "clinician" | "receptionist" | "billing");
    }
    if path.starts_with("/api/preparation/") {
        return method == "POST"
            && path == "/api/preparation/update"
            && matches!(role, "clinician" | "billing" | "receptionist");
    }
    if path.starts_with("/api/sequences/") {
        return method == "POST" && role == "clinician";
    }
    if path == "/api/cycles/messages" || path == "/api/cycles/fees/rule" {
        return false;
    }
    if path.starts_with("/api/cycles/") {
        return method == "POST" && role == "billing";
    }
    if path.starts_with("/api/evidence/") {
        return method == "POST"
            && match path {
                "/api/evidence/event" => role == "billing",
                path if path.starts_with("/api/evidence/files/")
                    && (path.ends_with("/advice") || path.ends_with("/preview")) =>
                {
                    role == "billing"
                }
                "/api/evidence/preview" | "/api/evidence/propose" | "/api/evidence/review" => {
                    role == "clinician"
                }
                _ => false,
            };
    }
    if path.starts_with("/api/sources/") {
        return method == "POST" && role == "receptionist";
    }
    if path == "/api/prospects/policy" {
        return false;
    }
    if path.starts_with("/api/prospects/") {
        return method == "POST" && role == "receptionist";
    }
    if path.starts_with("/api/consults/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/feedback/") {
        return method == "POST"
            && role == "receptionist"
            && matches!(path, "/api/feedback/issue" | "/api/feedback/end");
    }
    if path.starts_with("/api/campaigns/") {
        return role == "receptionist"
            && method == "POST"
            && matches!(
                path,
                "/api/campaigns/settings" | "/api/campaigns/preference"
            );
    }
    if path.starts_with("/api/instruments/") {
        return method == "POST"
            && role == "clinician"
            && matches!(
                path,
                "/api/instruments/load"
                    | "/api/instruments/decision"
                    | "/api/instruments/labels"
                    | "/api/instruments/check-labels"
                    | "/api/instruments/use"
                    | "/api/instruments/correct"
                    | "/api/instruments/preview"
                    | "/api/instruments/trace/review"
            );
    }
    if path.starts_with("/api/summaries/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/endo/") {
        return role == "clinician" && method == "POST";
    }
    if matches!(path, "/api/surgery/panels" | "/api/surgery/questions") {
        return false;
    }
    if path.starts_with("/api/surgery/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/callbacks/") {
        return method == "POST" && role == "clinician" && path != "/api/callbacks/policy";
    }
    if path.starts_with("/api/pathology/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/tissue/") {
        return method == "POST"
            && role == "clinician"
            && matches!(path, "/api/tissue/sign" | "/api/tissue/follow");
    }
    if path.starts_with("/api/tasklists/") {
        return method == "POST"
            && matches!(
                path,
                "/api/tasklists/mark"
                    | "/api/tasklists/move"
                    | "/api/tasklists/dates"
                    | "/api/tasklists/start"
                    | "/api/tasklists/stop"
            )
            && matches!(role, "receptionist" | "clinician" | "billing");
    }
    if path.starts_with("/api/payers/") {
        return method == "POST" && role == "billing";
    }
    if path.starts_with("/api/screenings/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/consents/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/translations/") {
        return method == "POST" && role == "clinician" && path.ends_with("/use");
    }
    if path.starts_with("/api/coverage-intake/") {
        return method == "POST" && role == "billing";
    }
    if path.starts_with("/api/virtual/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/capture/") {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/arch-model/") {
        return method == "POST" && role == "clinician";
    }
    if path == "/api/tooth-numbering" {
        return method == "POST" && role == "clinician";
    }
    if path.starts_with("/api/insurance-cards/") {
        return method == "POST"
            && role == "billing"
            && matches!(
                path,
                "/api/insurance-cards/board" | "/api/insurance-cards/open"
            );
    }
    if path.starts_with("/api/calendar/") {
        return !path.starts_with("/api/calendar/views")
            && method == "POST"
            && matches!(role, "clinician" | "receptionist");
    }
    if path.starts_with("/api/groups/") || path.starts_with("/api/openings/") {
        return method == "POST" && matches!(role, "clinician" | "receptionist");
    }
    if path.starts_with("/api/people/") {
        return method == "POST" && matches!(role, "receptionist" | "billing" | "clinician");
    }
    if path.starts_with("/api/intake/contacts/") {
        return matches!(role, "clinician" | "receptionist");
    }
    if matches!(
        path,
        "/api/portal/issue" | "/api/portal/revoke" | "/api/booking/preview"
    ) {
        return ["clinician", "receptionist"].contains(&role);
    }
    if matches!(path, "/api/team/contacts" | "/api/portal/reply") {
        return ["clinician", "receptionist", "billing"].contains(&role);
    }
    match role {
        "clinician" => [
            "care",
            "patients",
            "appointments",
            "appointment-queue",
            "tasks",
            "recalls",
            "documents",
            "procedures",
            "notes",
            "tooth_findings",
            "tooth-positions",
            "tooth-visibility",
            "chart-annotations",
            "perio-exams",
            "treatment-plans",
            "lab-cases",
            "patient-forms",
        ]
        .contains(&k),
        "billing" => [
            "patients",
            "tasks",
            "ledger",
            "allocations",
            "refunds",
            "payment-plans",
            "claims",
            "statements",
            "insurance_plans",
            "enrollments",
            "insurance",
        ]
        .contains(&k),
        "receptionist" => [
            "patients",
            "appointments",
            "appointment-queue",
            "tasks",
            "recalls",
        ]
        .contains(&k),
        _ => false,
    }
}
// Only a response projected in memory by this module may skip the second
// JSON pass. Other routes, including errors, retain the boundary projection.
#[derive(Clone)]
struct ProjectedState;
pub(super) async fn workspace(db: State<Db>) -> ApiResult<Response> {
    // authenticate_inner checks access before calling the state handler.
    // A direct call to the inner router has no staff projection to certify.
    let Json(mut view) = super::state(db).await?;
    let Some(actor) = current_actor() else {
        return Ok(Json(view).into_response());
    };
    if !can_read_kind(&actor.role, "billed_fee_refreshes") {
        strip_billed_provenance(&mut view);
    }
    let mut response = Json(view).into_response();
    response.extensions_mut().insert(ProjectedState);
    Ok(response)
}
async fn authenticate_inner(State(db): State<Db>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/api/")
        || portal::PATIENT_ROUTES.contains(&path)
        || virtual_visits::PUBLIC.contains(&path)
        || prospects::welcome::ROUTES.contains(&path)
        || consults::specialist::PUBLIC.contains(&path)
        || feedback::access::PUBLIC.contains(&path)
        || ["/api/auth/status", "/api/auth/bootstrap", "/api/auth/login"].contains(&path)
    {
        return next.run(request).await;
    }
    let actor = {
        let c = match lock(&db) {
            Ok(c) => c,
            Err(e) => return e.into_response(),
        };
        let passive = path == virtual_visits::PASSIVE
            || matches!(path, "/api/capture/access" | "/api/photos/access")
            || matches!(path, "/api/access/activity" | "/api/access/dictation")
            || (request.method() == "GET"
                && (path.starts_with("/api/staff-chat/")
                    || path.starts_with("/api/office-calls/")));
        match access::identify(&c, request.headers(), !passive) {
            Ok(a) => a,
            Err(e) => return e.into_response(),
        }
    };
    if !allowed(&actor.role, request.method().as_str(), path) {
        // Log only fixed categories, never request bodies, identifiers or arbitrary URL text.
        let action = match request.method().as_str() {
            "GET" => "denied_get",
            "POST" => "denied_post",
            "PUT" => "denied_put",
            "PATCH" => "denied_patch",
            "DELETE" => "denied_delete",
            _ => "denied_request",
        };
        let id = actor.id;
        if let Ok(c) = lock(&db) {
            let _ = ACTOR.sync_scope(actor, || audit(&c, action, "access_denied", id));
        }
        return forbidden().into_response();
    }
    let financial = can_read_kind(&actor.role, "billed_fee_refreshes");
    let response = ACTOR.scope(actor.clone(), next.run(request)).await;
    // A denied operation may have rolled back its entire transaction.
    // Record the refusal only after the handler has returned.
    if response.status() == StatusCode::FORBIDDEN
        && let Ok(c) = lock(&db)
        && permissions::personal(&c, &actor).is_ok_and(|g| !g.is_null())
    {
        let id = actor.id;
        let _ = ACTOR.sync_scope(actor, || audit(&c, "denied_operation", "access_denied", id));
    }
    if financial
        || response.extensions().get::<ProjectedState>().is_some()
        || !response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes().starts_with(b"application/json"))
    {
        return response;
    }
    // Project at the response boundary so legacy and nested procedure snapshots
    // are protected too, without changing records used by internal workflows.
    let (mut parts, body) = response.into_parts();
    let projected = async {
        let bytes = axum::body::to_bytes(body, usize::MAX).await.ok()?;
        let mut value: Value = serde_json::from_slice(&bytes).ok()?;
        strip_billed_provenance(&mut value);
        serde_json::to_vec(&value).ok()
    }
    .await;
    match projected {
        Some(bytes) => {
            parts.headers.remove(header::CONTENT_LENGTH);
            Response::from_parts(parts, axum::body::Body::from(bytes))
        }
        None => ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Response projection failed".into(),
        )
        .into_response(),
    }
}
pub(super) fn visible_snapshot(value: &Value) -> Value {
    let mut projected = value.clone();
    if current_actor().is_some_and(|actor| !can_read_kind(&actor.role, "billed_fee_refreshes")) {
        strip_billed_provenance(&mut projected);
    }
    projected
}
fn strip_billed_provenance(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.remove("billed_fee_source");
            for child in fields.values_mut() {
                strip_billed_provenance(child);
            }
        }
        Value::Array(items) => {
            for child in items {
                strip_billed_provenance(child);
            }
        }
        _ => {}
    }
}
pub(super) async fn authenticate(state: State<Db>, request: Request, next: Next) -> Response {
    let api = request.uri().path().starts_with("/api/");
    let mut response = authenticate_inner(state, request, next).await;
    if api {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        );
    }
    response
}
fn audit_identity(c: &Connection, action: &str, id: i64) -> ApiResult<()> {
    let person = staff(c, id)?;
    let actor = Actor {
        id,
        name: text(&person, "display_name")?.to_string(),
        role: text(&person, "role")?.to_string(),
        station: String::new(),
    };
    ACTOR.sync_scope(actor, || audit(c, action, "staff", id))
}
pub(super) fn protect(router: Router, db: Db) -> Router {
    let auth = access::routes()
        .merge(factor::routes())
        .merge(permissions::routes())
        .route("/api/auth/status", get(status))
        .route("/api/auth/bootstrap", post(bootstrap))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/staff", get(staff_list).post(staff_create))
        .route("/api/staff/{id}", put(staff_update))
        .with_state(db.clone());
    router
        .merge(auth)
        .layer(middleware::from_fn_with_state(db, authenticate))
}
async fn status(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let count: i64 = c.query_row("SELECT count(*) FROM staff", [], |r| r.get(0))?;
    Ok(Json(json!({"bootstrap_required":count==0})))
}
async fn bootstrap(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let name = username(&v)?;
    let display = text(&v, "display_name")?;
    let password = hash_password(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let count: i64 = tx.query_row("SELECT count(*) FROM staff", [], |r| r.get(0))?;
    if count != 0 {
        return Err(conflict("Practice has already been initialized"));
    }
    tx.execute("INSERT INTO staff(username,display_name,password_hash,role,active) VALUES(?,?,?,'admin',1)",params![name,display,password])?;
    let id = tx.last_insert_rowid();
    let result = session(&tx, id)?;
    audit_identity(&tx, "bootstrap", id)?;
    tx.commit()?;
    Ok(Json(result))
}
async fn login(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let name = v["username"].as_str().unwrap_or("").trim().to_lowercase();
    let password = v["password"].as_str().unwrap_or("");
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let Some(id) = verify(&tx, &name, password)? else {
        tx.commit()?;
        return Err(unauthorized());
    };
    let proof = factor::check(&tx, id, password, &v)?;
    match proof {
        factor::Proof::Required => {
            tx.commit()?;
            return Ok(Json(json!({"factor_required":true})));
        }
        factor::Proof::Rejected => {
            tx.commit()?;
            return Err(unauthorized());
        }
        _ => {}
    }
    let replacements = if matches!(proof, factor::Proof::Recovered) {
        factor::recovered_sign_in(&tx, id)?
    } else {
        None
    };
    let mut result = session(&tx, id)?;
    if matches!(proof, factor::Proof::Recovered) {
        result["used_recovery_code"] = json!(true);
        if let Some(codes) = replacements {
            result["new_recovery_codes"] = json!(codes);
        }
    }
    audit_identity(&tx, "login", id)?;
    tx.commit()?;
    Ok(Json(result))
}
/// Recheck the same staff account inside the signing transaction. Use the
/// sign-in attempt counter and never accept an alternate user in this form.
pub(crate) fn check_consent_password(
    c: &Connection,
    h: &HeaderMap,
    expected: &Actor,
    password: &str,
) -> ApiResult<bool> {
    let current = access::identify(c, h, false)?;
    if current.id != expected.id
        || current.role != expected.role
        || current.name != expected.name
        || !matches!(current.role.as_str(), "admin" | "clinician")
    {
        return Err(unauthorized());
    }
    let person = staff(c, current.id)?;
    Ok(verify(c, text(&person, "username")?, password)? == Some(current.id))
}
/// Login and self-service credential checks share one attempt limit.
fn verify(c: &Connection, name: &str, password: &str) -> ApiResult<Option<i64>> {
    let found: Option<(i64, String, bool)> = c
        .query_row(
            "SELECT id,password_hash,active FROM staff WHERE username=?",
            [name],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let key = if found.is_some() { name } else { "*unknown*" };
    let now = Utc::now().timestamp();
    let attempts: Option<(i64, i64)> = c
        .query_row(
            "SELECT failures,locked_until FROM auth_attempts WHERE username=?",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if attempts.is_some_and(|(_, until)| until > now) {
        return Ok(None);
    }
    let valid = found.as_ref().is_some_and(|(_, hash, active)| {
        *active
            && password.len() <= 256
            && PasswordHash::new(hash).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &hash)
                    .is_ok()
            })
    });
    if !valid {
        let prior = attempts
            .filter(|(_, until)| *until == 0)
            .map(|(n, _)| n)
            .unwrap_or(0);
        let failures = prior + 1;
        let until = if failures >= 5 { now + 300 } else { 0 };
        c.execute("INSERT INTO auth_attempts(username,failures,locked_until) VALUES(?,?,?) ON CONFLICT(username) DO UPDATE SET failures=excluded.failures,locked_until=excluded.locked_until",params![key,failures,until])?;
        if failures == 5
            && let Some((id, _, _)) = found.as_ref()
        {
            audit(c, "temporary_login_block", "staff", *id)?;
        }
        return Ok(None);
    }
    c.execute("DELETE FROM auth_attempts WHERE username=?", [key])?;
    Ok(found.map(|item| item.0))
}
async fn logout(State(db): State<Db>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let actor = access::identify(&c, &headers, false)?;
    c.execute(
        "DELETE FROM sessions WHERE token_hash=?",
        [digest(token(&headers)?)],
    )?;
    audit(&c, "logout", "staff", actor.id)?;
    Ok(Json(json!({"ok":true})))
}
async fn me(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let actor = current_actor().ok_or_else(unauthorized)?;
    let c = lock(&db)?;
    Ok(Json(staff(&c, actor.id)?))
}
async fn staff_list(State(db): State<Db>) -> ApiResult<Json<Value>> {
    administrator()?;
    let c = lock(&db)?;
    let mut query = c.prepare("SELECT id FROM staff ORDER BY id")?;
    let ids = query
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!(
        ids.into_iter()
            .map(|id| staff(&c, id))
            .collect::<ApiResult<Vec<_>>>()?
    )))
}
async fn staff_create(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    administrator()?;
    role(&v)?;
    let name = username(&v)?;
    let display = text(&v, "display_name")?;
    let active = v
        .get("active")
        .unwrap_or(&Value::Bool(true))
        .as_bool()
        .ok_or_else(|| bad("Active must be boolean"))?;
    let hash = hash_password(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM staff WHERE username=?)",
        [&name],
        |r| r.get(0),
    )?;
    if exists {
        return Err(conflict("Username already exists"));
    }
    tx.execute(
        "INSERT INTO staff(username,display_name,password_hash,role,active) VALUES(?,?,?,?,?)",
        params![name, display, hash, text(&v, "role")?, active],
    )?;
    let id = tx.last_insert_rowid();
    audit(&tx, "create", "staff", id)?;
    let result = staff(&tx, id)?;
    if let Some(g) = v.get("permission_group") {
        permissions::initial(&tx, &result, g)?;
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
async fn staff_update(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    administrator()?;
    if !patch.is_object() {
        return Err(bad("Expected object"));
    }
    let password = if patch.get("password").is_some() {
        if current_actor().is_some_and(|a| a.id == id) {
            return Err(bad(
                "Use Change password in Sign-in & sessions to change your own password",
            ));
        }
        Some(hash_password(&patch)?)
    } else {
        None
    };
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut value = staff(&tx, id)?;
    let prior_role = value["role"].clone();
    for key in ["display_name", "role", "active"] {
        if let Some(v) = patch.get(key) {
            value[key] = v.clone();
        }
    }
    role(&value)?;
    let display = text(&value, "display_name")?;
    let active = value["active"]
        .as_bool()
        .ok_or_else(|| bad("Active must be boolean"))?;
    if !active || value["role"] != "admin" {
        let admins: i64 = tx.query_row(
            "SELECT count(*) FROM staff WHERE active=1 AND role='admin' AND id<>?",
            [id],
            |r| r.get(0),
        )?;
        if admins == 0 {
            return Err(conflict("At least one active administrator is required"));
        }
    }
    tx.execute(
        "UPDATE staff SET display_name=?,role=?,active=? WHERE id=?",
        params![display, text(&value, "role")?, active, id],
    )?;
    if value["role"] != prior_role {
        permissions::reset_for_role(&tx, &value)?;
    }
    if let Some(hash) = password {
        if factor::enabled(&tx, id)? {
            return Err(conflict(
                "Use Account recovery in Sign-in & sessions to reset another staff member’s authenticator and password together.",
            ));
        }
        tx.execute(
            "UPDATE staff SET password_hash=? WHERE id=?",
            params![hash, id],
        )?;
    }
    tx.execute("DELETE FROM sessions WHERE staff_id=?", [id])?;
    audit(&tx, "update", "staff", id)?;
    let result = staff(&tx, id)?;
    tx.commit()?;
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    #[test]
    fn coordinated_estimate_and_context_are_financial_only() {
        for role in ["admin", "billing", "clinician", "receptionist", "read_only"] {
            assert_eq!(
                super::allowed(role, "GET", "/api/insurance/exclusions"),
                ["admin", "billing", "read_only"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "POST", "/api/insurance/exclusions"),
                ["admin", "billing"].contains(&role)
            );
            assert_eq!(
                super::can_read_kind(role, "insurance_exclusion_versions"),
                ["admin", "billing", "read_only"].contains(&role)
            );

            assert_eq!(
                super::allowed(role, "POST", "/api/insurance/plan-classification"),
                ["admin", "billing"].contains(&role)
            );
            for action in ["assign", "preview", "apply"] {
                assert_eq!(
                    super::allowed(
                        role,
                        "POST",
                        &format!("/api/insurance/billed-fees/{action}")
                    ),
                    ["admin", "billing"].contains(&role)
                );
            }
            for kind in [
                "billed_fee_assignments",
                "billed_fee_refreshes",
                "clinics",
                "insurance_plan_classifications",
            ] {
                assert_eq!(
                    super::can_read_kind(role, kind),
                    ["admin", "billing", "read_only"].contains(&role)
                );
            }
            assert_eq!(
                super::allowed(role, "GET", "/api/insurance/fee-schedules"),
                ["admin", "billing", "read_only"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "POST", "/api/insurance/fee-schedules/assign"),
                ["admin", "billing"].contains(&role)
            );
            assert_eq!(
                super::can_read_kind(role, "fee_schedule_versions"),
                ["admin", "billing", "read_only"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "POST", "/api/refunds/create"),
                ["admin", "billing"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "POST", "/api/claims/1/supplemental-receipt"),
                ["admin", "billing"].contains(&role)
            );
            assert_eq!(
                super::can_read_kind(role, "claim_supplemental_receipts"),
                ["admin", "billing", "read_only"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "GET", "/api/claims/1/outcomes"),
                ["admin", "billing", "read_only"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "POST", "/api/claims/1/outcomes"),
                ["admin", "billing"].contains(&role)
            );
            assert_eq!(
                super::can_read_kind(role, "claim_outcomes"),
                ["admin", "billing", "read_only"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "GET", "/api/insurance/coordination-context"),
                ["admin", "billing"].contains(&role)
            );
            assert_eq!(
                super::allowed(role, "POST", "/api/insurance/coordinated-estimate"),
                ["admin", "billing"].contains(&role)
            );
        }
    }

    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;
    fn setup() -> (Router, Db) {
        let c = Connection::open_in_memory().unwrap();
        init(&c).unwrap_or_else(|e| panic!("{}", e.1));
        schema(&c).unwrap_or_else(|e| panic!("{}", e.1));
        let db = Arc::new(Mutex::new(c));
        (protect(app(db.clone()), db.clone()), db)
    }
    async fn call(
        app: &Router,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Value,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
    async fn bootstrap_admin(app: &Router) -> String {
        let(status,value)=call(app,"POST","/api/auth/bootstrap",None,json!({"username":"admin","display_name":"Admin","password":"sufficiently-long-password"})).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert!(value["staff"].get("password_hash").is_none());
        value["token"].as_str().unwrap().into()
    }
    #[tokio::test]
    async fn protected_routes_bootstrap_role_enforcement_logout_and_hash_secrecy() {
        let (app, db) = setup();
        assert_eq!(
            call(&app, "GET", "/api/state", None, json!(null)).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(&app, "GET", "/api/auth/status", None, json!(null))
                .await
                .1,
            json!({"bootstrap_required":true})
        );
        let token = bootstrap_admin(&app).await;
        let(staff_status,created)=call(&app,"POST","/api/staff",Some(&token),json!({"username":"front","display_name":"Reception","password":"sufficiently-long-password","role":"receptionist"})).await;
        assert_eq!(staff_status, StatusCode::CREATED, "{created}");
        assert!(created.get("password_hash").is_none());
        let (status, session) = call(
            &app,
            "POST",
            "/api/auth/login",
            None,
            json!({"username":"front","password":"sufficiently-long-password"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let front = session["token"].as_str().unwrap();
        assert_eq!(
            call(&app, "GET", "/api/state", Some(front), json!(null))
                .await
                .0,
            StatusCode::OK
        );
        assert_eq!(
            call(&app, "GET", "/api/backup", Some(front), json!(null))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(&app, "POST", "/api/ledger", Some(front), json!({}))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_ne!(call(&app,"GET","/api/scheduling/slots?date_from=2026-01-01&date_to=2026-01-01&provider=A&operatory=1&duration_minutes=30",Some(front),json!(null)).await.0,StatusCode::FORBIDDEN);
        {
            let c = db.lock().unwrap();
            let hash: String = c
                .query_row(
                    "SELECT password_hash FROM staff WHERE username='admin'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(hash.starts_with("$argon2id$"));
            let stored: String = c
                .query_row(
                    "SELECT token_hash FROM sessions WHERE staff_id=1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_ne!(stored, token);
        }
        assert_eq!(
            call(&app, "POST", "/api/auth/logout", Some(front), json!({}))
                .await
                .0,
            StatusCode::OK
        );
        assert_eq!(
            call(&app, "GET", "/api/state", Some(front), json!(null))
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        let c = db.lock().unwrap();
        let missing:i64=c.query_row("SELECT count(*) FROM audit WHERE action IN ('bootstrap','login','logout') AND actor_id IS NULL",[],|r|r.get(0)).unwrap();
        assert_eq!(missing, 0);
    }
    #[tokio::test]
    async fn clinical_responses_hide_legacy_pricing_without_erasing_stored_evidence() {
        let (app, db) = setup();
        let admin = bootstrap_admin(&app).await;
        let legacy = json!({"selection":{"pricing":{"ucr_version":{"fees":[{"code":"PRIVATE","cents":98765}]},"exclusion_decision":{"label":"Private benefit"}}}});
        let (patient_id, procedure_id) = {
            let c = db.lock().unwrap();
            let patient = insert(&c, "patients", json!({"name":"Projection fixture"}))
                .unwrap_or_else(|e| panic!("{}", e.1));
            let procedure = insert(&c, "procedures", json!({"patient_id":patient["id"],"code":"FIX","description":"Fixture","status":"planned","fee_cents":8000,"tooth":"4","billed_fee_source":legacy})).unwrap_or_else(|e| panic!("{}",e.1));
            (
                patient["id"].as_i64().unwrap(),
                procedure["id"].as_i64().unwrap(),
            )
        };
        let (status, _) = call(&app,"POST","/api/staff",Some(&admin),json!({"username":"clinician","display_name":"Clinician","password":"sufficiently-long-password","role":"clinician"})).await;
        assert_eq!(status, StatusCode::CREATED);
        let (_, session) = call(
            &app,
            "POST",
            "/api/auth/login",
            None,
            json!({"username":"clinician","password":"sufficiently-long-password"}),
        )
        .await;
        let token = session["token"].as_str().unwrap();
        for (method, path, body) in [
            ("GET", "/api/state".to_string(), json!(null)),
            (
                "GET",
                format!("/api/patients/{patient_id}/clinical-history/print"),
                json!(null),
            ),
            (
                "GET",
                format!("/api/patients/{patient_id}/clinical-history"),
                json!(null),
            ),
            (
                "PUT",
                format!("/api/procedures/{procedure_id}"),
                json!({"description":"Updated fixture"}),
            ),
            (
                "POST",
                format!("/api/procedures/{procedure_id}/complete"),
                json!({}),
            ),
        ] {
            let (status, value) = call(&app, method, &path, Some(token), body).await;
            assert_eq!(status, StatusCode::OK, "{path}: {value}");
            assert!(
                !value.to_string().contains("billed_fee_source"),
                "{path}: {value}"
            );
            assert!(!value.to_string().contains("PRIVATE"));
        }
        let (_, state) = call(&app, "GET", "/api/state", Some(&admin), json!(null)).await;
        let procedure = state["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == procedure_id)
            .unwrap();
        assert_eq!(procedure["billed_fee_source"], legacy);
        let c = db.lock().unwrap();
        assert_eq!(
            record(&c, "procedures", procedure_id).unwrap_or_else(|e| panic!("{}", e.1))["billed_fee_source"],
            legacy
        );
    }

    #[tokio::test]
    async fn appointment_edit_snapshots_match_role_projection_and_preserve_hidden_evidence() {
        let (app, db) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, patient) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Appointment projection fixture"}),
        )
        .await;
        let legacy = json!({"procedures":[{"code":"FIX","billed_fee_source":{"label":"PRIVATE_APPOINTMENT_PRICING","fees":[98765]}}]});
        assert_eq!(visible_snapshot(&legacy), legacy);
        for (index, role) in ["clinician", "receptionist", "billing", "read_only"]
            .into_iter()
            .enumerate()
        {
            let (status, _) = call(
                &app,
                "POST",
                "/api/staff",
                Some(&admin),
                json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"}),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED);
            let (_, login) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = login["token"].as_str().unwrap();
            let (status, raw) = call(
                &app,
                "POST",
                "/api/appointments",
                Some(&admin),
                json!({"patient_id":patient["id"],"start":format!("2026-10-{:02}T09:00",index+1),"end":format!("2026-10-{:02}T10:00",index+1),"legacy_details":legacy}),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{raw}");
            let id = integer(&raw, "id").unwrap_or_else(|e| panic!("{}", e.1));
            let uri = format!("/api/appointments/{id}");
            let edit_uri = format!("{uri}/edit");
            let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
            let snapshot = state["appointments"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["id"] == id)
                .unwrap()
                .clone();
            if ["billing", "read_only"].contains(&role) {
                assert_eq!(snapshot["legacy_details"], legacy);
                for (method, path) in [("PUT", uri.as_str()), ("POST", edit_uri.as_str())] {
                    for body in [
                        json!({"priority":"asap"}),
                        json!({"expected_appointment":snapshot,"priority":"asap"}),
                    ] {
                        assert_eq!(
                            call(&app, method, path, Some(token), body).await.0,
                            StatusCode::FORBIDDEN,
                            "{role} {method} {path}"
                        );
                    }
                }
                continue;
            }
            assert!(!snapshot.to_string().contains("billed_fee_source"));
            assert!(!snapshot.to_string().contains("PRIVATE_APPOINTMENT_PRICING"));
            for (method, path) in [("PUT", uri.as_str()), ("POST", edit_uri.as_str())] {
                for body in [
                    json!({"reason":"Missing snapshot"}),
                    json!({"expected_appointment":null,"reason":"Null snapshot"}),
                    json!({"expected_appointment":[],"reason":"Array snapshot"}),
                    json!({"expected_appointment":"snapshot","reason":"String snapshot"}),
                ] {
                    assert_eq!(
                        call(&app, method, path, Some(token), body).await.0,
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "{role} {method} {path}"
                    );
                }
                assert_eq!(
                    call(
                        &app,
                        method,
                        path,
                        Some(token),
                        json!({"expected_appointment":{},"priority":"asap"})
                    )
                    .await
                    .0,
                    StatusCode::CONFLICT
                );
            }
            let (status, changed) = call(
                &app,
                "PUT",
                &uri,
                Some(token),
                json!({"expected_appointment":snapshot,"priority":"asap"}),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{role}: {changed}");
            assert_eq!(changed["priority"], "asap");
            let (status, latest) = call(
                &app,
                "POST",
                &edit_uri,
                Some(token),
                json!({"expected_appointment":changed,"reason":"Reviewed visit"}),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{role}: {latest}");
            assert_eq!(latest["reason"], "Reviewed visit");
            assert!(latest.get("expected_appointment").is_none());
            assert!(!latest.to_string().contains("PRIVATE_APPOINTMENT_PRICING"));
            let history_uri = format!(
                "/api/patients/{}/appointment-history/{id}/changes",
                patient["id"]
            );
            let (_, history) = call(&app, "GET", &history_uri, Some(token), json!(null)).await;
            for (method, path) in [("PUT", uri.as_str()), ("POST", edit_uri.as_str())] {
                assert_eq!(
                    call(
                        &app,
                        method,
                        path,
                        Some(token),
                        json!({"expected_appointment":snapshot,"reason":"Stale edit"})
                    )
                    .await
                    .0,
                    StatusCode::CONFLICT
                );
                if role == "receptionist" {
                    for body in [
                        json!({"status":" completed "}),
                        json!({"expected_appointment":latest,"status":" completed "}),
                    ] {
                        assert_eq!(
                            call(&app, method, path, Some(token), body).await.0,
                            StatusCode::FORBIDDEN
                        );
                    }
                }
            }
            assert_eq!(
                call(&app, "GET", &history_uri, Some(token), json!(null))
                    .await
                    .1,
                history
            );
            {
                let c = db.lock().unwrap();
                let stored = record(&c, "appointments", id).unwrap_or_else(|e| panic!("{}", e.1));
                assert_eq!(stored["legacy_details"], legacy);
                assert_eq!(stored["reason"], "Reviewed visit");
                assert!(stored.get("expected_appointment").is_none());
            }
            let (status, unscheduled) = call(
                &app,
                "POST",
                &format!("{uri}/unschedule"),
                Some(token),
                json!({"expected":latest,"reason":"Return reviewed visit to queue"}),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{role}: {unscheduled}");
            assert_eq!(unscheduled["appointment"]["status"], "cancelled");
            assert!(
                !unscheduled
                    .to_string()
                    .contains("PRIVATE_APPOINTMENT_PRICING")
            );
            let c = db.lock().unwrap();
            assert_eq!(
                record(&c, "appointments", id).unwrap_or_else(|e| panic!("{}", e.1))["legacy_details"],
                legacy
            );
        }
    }

    #[tokio::test]
    async fn automatic_timing_permission_covers_empty_selection_and_preserves_existing_intent() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        for malformed in [
            json!([]),
            json!(10),
            json!("visit"),
            json!(false),
            json!(null),
        ] {
            assert_eq!(
                call(&app, "POST", "/api/appointments", Some(&admin), malformed)
                    .await
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        // Malformed requests must not poison the database mutex or prevent subsequent work.
        assert_eq!(
            call(&app, "GET", "/api/state", Some(&admin), json!(null))
                .await
                .0,
            StatusCode::OK
        );
        let (_, patient) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Automatic role fixture"}),
        )
        .await;
        let payload = json!({"patient_id":patient["id"],"start":"2099-03-01T10:00","end":"2099-03-01T10:30","procedure_ids":[],"time_locked":false});
        let (status, visit) = call(
            &app,
            "POST",
            "/api/appointments",
            Some(&admin),
            payload.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{visit}");
        assert_eq!(call(&app,"POST","/api/staff",Some(&admin),json!({"username":"timing-reception","display_name":"Reception","role":"receptionist","password":"sufficiently-long-password"})).await.0,StatusCode::CREATED);
        let (_, session) = call(
            &app,
            "POST",
            "/api/auth/login",
            None,
            json!({"username":"timing-reception","password":"sufficiently-long-password"}),
        )
        .await;
        let token = session["token"].as_str().unwrap();
        assert_eq!(
            call(&app, "POST", "/api/appointments", Some(token), payload)
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(call(&app,"POST","/api/appointment-queue",Some(token),json!({"patient_id":patient["id"],"reason":"Waiting","duration_minutes":30,"procedure_ids":[],"time_locked":false,"provider":"Dr. Morgan","operatory":"Room 1","priority":"normal"})).await.0,StatusCode::FORBIDDEN);
        // Reception can retain an existing automatic mode when moving an unchanged timing shape.
        let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
        let visible = state["appointments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == visit["id"])
            .unwrap();
        let url = format!("/api/appointments/{}/edit", visit["id"]);
        let (status,moved)=call(&app,"POST",&url,Some(token),json!({"expected_appointment":visible,"start":"2099-03-02T11:00","end":"2099-03-02T11:30","reason":"Moved"})).await;
        assert_eq!(status, StatusCode::OK, "{moved}");
        assert_eq!(moved["time_locked"], false);
        let (status, manual) = call(
            &app,
            "POST",
            &url,
            Some(token),
            json!({"expected_appointment":moved,"time_locked":true,"end":"2099-03-02T11:45"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{manual}");
        assert_eq!(manual["time_locked"], true);
        assert_eq!(
            call(
                &app,
                "POST",
                &url,
                Some(token),
                json!({"expected_appointment":manual,"time_locked":false})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
    #[tokio::test]
    async fn procedure_catalog_roles_and_generic_mutation_protection() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, provider) = call(
            &app,
            "POST",
            "/api/providers",
            Some(&admin),
            json!({"name":"Timing Provider","abbreviation":"TP"}),
        )
        .await;
        let (status, override_version) = call(&app,"POST","/api/provider-timing",Some(&admin),json!({"provider_id":provider["id"],"code":"TIME","time_pattern":"/XX/","expected_version_id":null,"reason":"Provider-specific fixture"})).await;
        assert_eq!(status, StatusCode::OK, "{override_version}");
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/provider_timing_versions",
                Some(&admin),
                override_version.clone()
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "PUT",
                &format!("/api/provider_timing_versions/{}", override_version["id"]),
                Some(&admin),
                json!({"time_pattern":"X"})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let (status, version) = call(&app,"POST","/api/procedure-catalog",Some(&admin),json!({"code":"FIX","description":"Fixture","medical_code":"MED1","active":true,"reason":"Catalog setup"})).await;
        assert_eq!(status, StatusCode::OK, "{version}");
        let (_, patient) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Timing role fixture"}),
        )
        .await;
        let (_,procedure)=call(&app,"POST","/api/procedures",Some(&admin),json!({"patient_id":patient["id"],"code":"TIME","description":"Fixture timing","fee_cents":0,"time_pattern":"/X/"})).await;
        let (_, timing) = call(
            &app,
            "POST",
            "/api/procedures/time-preview",
            Some(&admin),
            json!({"patient_id":patient["id"],"procedure_ids":[procedure["id"]]}),
        )
        .await;
        for role in ["clinician", "billing", "receptionist", "read_only"] {
            let (status,_) = call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            assert_eq!(status, StatusCode::CREATED);
            let (_, session) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = session["token"].as_str().unwrap();
            assert_eq!(call(&app,"POST","/api/provider-timing",Some(token),json!({"provider_id":provider["id"],"code":"TIME","time_pattern":"X","expected_version_id":override_version["id"],"reason":"Unauthorized change"})).await.0,StatusCode::FORBIDDEN);
            assert_eq!(
                call(
                    &app,
                    "POST",
                    "/api/procedures/time-preview",
                    Some(token),
                    json!({"patient_id":patient["id"],"procedure_ids":[procedure["id"]]})
                )
                .await
                .0,
                if role == "clinician" {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            let (status, _) = call(
                &app,
                "POST",
                &format!("/api/procedures/{}/timing", procedure["id"]),
                Some(token),
                json!({"expected":procedure,"time_pattern":"/XX/"}),
            )
            .await;
            assert_eq!(
                status,
                if role == "clinician" {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            if role == "receptionist" {
                assert_eq!(call(&app,"POST","/api/appointments",Some(token),json!({"patient_id":patient["id"],"start":"2099-03-01T10:00","end":"2099-03-01T10:15","procedure_ids":[procedure["id"]],"pattern":"/X/","timing_token":timing["expected_token"]})).await.0,StatusCode::FORBIDDEN);
            }
            assert_eq!(
                call(
                    &app,
                    "POST",
                    "/api/procedure-catalog",
                    Some(token),
                    json!({})
                )
                .await
                .0,
                StatusCode::FORBIDDEN
            );
            let (status, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                state["provider_timing_versions"].as_array().unwrap().len(),
                usize::from(role != "receptionist")
            );
            assert_eq!(
                state["procedure_catalog_versions"]
                    .as_array()
                    .unwrap()
                    .len(),
                usize::from(role != "receptionist")
            );
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/procedure_catalog_versions",
                Some(&admin),
                version.clone()
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "PUT",
                &format!("/api/procedure_catalog_versions/{}", version["id"]),
                Some(&admin),
                json!({"active":false})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[tokio::test]
    async fn clinical_draft_pricing_exposes_only_fee_and_preserves_financial_history_boundary() {
        let (app, db) = setup();
        let admin = bootstrap_admin(&app).await;
        let (patient, provider) = {
            let c = db.lock().unwrap();
            (
                insert(&c, "patients", json!({"name":"Initial pricing"}))
                    .unwrap_or_else(|e| panic!("{}", e.1)),
                insert(
                    &c,
                    "providers",
                    json!({"name":"Pricing provider","abbreviation":"PP"}),
                )
                .unwrap_or_else(|e| panic!("{}", e.1)),
            )
        };
        let (status,version)=call(&app,"POST","/api/insurance/fee-schedules",Some(&admin),json!({"purpose":"billed","name":"Private schedule","reason":"Fixture","fees":[{"code":"FIX","cents":8000,"effective_from":"2020-01-01","effective_through":""},{"code":"SECRET","cents":99900,"effective_from":"2020-01-01","effective_through":""}]})).await;
        assert_eq!(status, StatusCode::OK, "{version}");
        assert_eq!(call(&app,"POST","/api/insurance/billed-fees/assign",Some(&admin),json!({"scope":"practice","target_id":0,"version_id":version["id"],"reason":"Fixture"})).await.0,StatusCode::OK);
        assert_eq!(call(&app,"POST","/api/staff",Some(&admin),json!({"username":"pricingclinician","display_name":"Clinician","role":"clinician","password":"sufficiently-long-password"})).await.0,StatusCode::CREATED);
        let (_, session) = call(
            &app,
            "POST",
            "/api/auth/login",
            None,
            json!({"username":"pricingclinician","password":"sufficiently-long-password"}),
        )
        .await;
        let token = session["token"].as_str().unwrap();
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/pricing-preferences",
                Some(token),
                json!({})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        let (status, preferences) = call(
            &app,
            "POST",
            "/api/pricing-preferences",
            Some(&admin),
            json!({
                "expected_version_id":null,"fee_mode":"schedule","use_medical_fees":true,
                "provider_source":"practice_default","default_provider_id":provider["id"],
                "default_clinic_id":null,"reason":"PRIVATE_DEFAULT_REASON"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{preferences}");
        let (status, projected) = call(
            &app,
            "GET",
            &format!(
                "/api/procedures/pricing-context?patient_id={}",
                patient["id"]
            ),
            Some(token),
            json!(null),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{projected}");
        assert_eq!(projected["defaults"]["fee_mode"], "schedule");
        assert_eq!(projected["defaults"]["provider_id"], provider["id"]);
        assert!(!projected.to_string().contains("PRIVATE_DEFAULT_REASON"));
        let draft =
            json!({"patient_id":patient["id"],"code":"FIX","description":"Draft treatment"});
        let context = json!({"provider_id":provider["id"],"clinic_id":null,"fee_date":"2026-10-13","use_medical_fees":false});
        assert_eq!(
            call(
                &app,
                "GET",
                "/api/procedures/pricing-context",
                Some(token),
                json!(null)
            )
            .await
            .0,
            StatusCode::OK
        );
        let (status, preview) = call(
            &app,
            "POST",
            "/api/procedures/price-preview",
            Some(token),
            json!({"procedure":draft,"context":context}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        assert_eq!(preview["fee_cents"], 8000);
        assert_eq!(preview.as_object().unwrap().len(), 4);
        assert!(!preview.to_string().contains("SECRET"));
        let mut body = draft;
        body["pricing"] = json!({"context":context,"expected_token":preview["expected_token"],"request_id":"clinical-initial-fee-fixture"});
        let (status, created) = call(&app, "POST", "/api/procedures", Some(token), body).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        assert_eq!(created["fee_cents"], 8000);
        assert!(created.get("billed_fee_source").is_none());
        let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
        assert!(state["initial_fee_prices"].as_array().unwrap().is_empty());
        assert!(
            state["pricing_preference_versions"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(!state.to_string().contains("PRIVATE_DEFAULT_REASON"));
        assert!(!state.to_string().contains("SECRET"));
        let (_, state) = call(&app, "GET", "/api/state", Some(&admin), json!(null)).await;
        assert_eq!(state["initial_fee_prices"].as_array().unwrap().len(), 1);
        for role in ["billing", "receptionist", "read_only"] {
            assert!(!allowed(role, "POST", "/api/procedures/price-preview"));
        }
    }

    #[tokio::test]
    async fn expiry_revocation_and_last_admin_protection() {
        let (app, db) = setup();
        let token = bootstrap_admin(&app).await;
        for patch in [json!({"active":false}), json!({"role":"billing"})] {
            assert_eq!(
                call(&app, "PUT", "/api/staff/1", Some(&token), patch)
                    .await
                    .0,
                StatusCode::CONFLICT
            );
        }
        assert_eq!(
            call(
                &app,
                "PUT",
                "/api/staff/1",
                Some(&token),
                json!({"display_name":"Renamed"})
            )
            .await
            .0,
            StatusCode::OK
        );
        assert_eq!(
            call(&app, "GET", "/api/auth/me", Some(&token), json!(null))
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        let (_, session) = call(
            &app,
            "POST",
            "/api/auth/login",
            None,
            json!({"username":"admin","password":"sufficiently-long-password"}),
        )
        .await;
        let token = session["token"].as_str().unwrap();
        db.lock()
            .unwrap()
            .execute("UPDATE sessions SET expires_at=0", [])
            .unwrap();
        assert_eq!(
            call(&app, "GET", "/api/state", Some(token), json!(null))
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
    }
    #[tokio::test]
    async fn rate_limit_blocks_correct_password_after_five_failures() {
        let (app, db) = setup();
        bootstrap_admin(&app).await;
        for _ in 0..5 {
            assert_eq!(
                call(
                    &app,
                    "POST",
                    "/api/auth/login",
                    None,
                    json!({"username":"admin","password":"wrong"})
                )
                .await
                .0,
                StatusCode::UNAUTHORIZED
            );
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":"admin","password":"sufficiently-long-password"})
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        db.lock()
            .unwrap()
            .execute("UPDATE auth_attempts SET locked_until=1", [])
            .unwrap();
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":"admin","password":"sufficiently-long-password"})
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    #[tokio::test]
    async fn authenticated_imaging_routes_enforce_role_boundaries() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, patient) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Imaging patient"}),
        )
        .await;
        let(_,doc)=call(&app,"POST","/api/documents",Some(&admin),json!({"patient_id":patient["id"],"name":"Original.png","media_type":"image/png","content_base64":STANDARD.encode(b"\x89PNG\r\n\x1a\noriginal")})).await;
        let id = doc["id"].as_i64().unwrap();
        let metadata = format!("/api/documents/{id}/metadata");
        let edits = format!("/api/documents/{id}/image-edits");
        let file = format!("/api/documents/{id}/file");
        let settings = json!({"rotation":90,"flip_x":false,"flip_y":false,"brightness":1,"contrast":1,"crop":{"x":0,"y":0,"width":1,"height":1},"annotations":[]});
        for role in ["clinician", "read_only", "receptionist", "billing"] {
            let(status,body)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            assert_eq!(status, StatusCode::CREATED, "{body}");
            let (_, session) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = session["token"].as_str().unwrap();
            if role == "clinician" {
                assert_eq!(
                    call(
                        &app,
                        "PUT",
                        &metadata,
                        Some(token),
                        json!({"revision":1,"name":"Renamed.png"})
                    )
                    .await
                    .0,
                    StatusCode::OK
                );
                assert_eq!(
                    call(
                        &app,
                        "POST",
                        &edits,
                        Some(token),
                        json!({"expected_version":0,"settings":settings})
                    )
                    .await
                    .0,
                    StatusCode::CREATED
                );
            } else {
                assert_eq!(
                    call(
                        &app,
                        "PUT",
                        &metadata,
                        Some(token),
                        json!({"revision":2,"name":"Denied.png"})
                    )
                    .await
                    .0,
                    StatusCode::FORBIDDEN
                );
                assert_eq!(
                    call(
                        &app,
                        "POST",
                        &edits,
                        Some(token),
                        json!({"expected_version":1,"settings":settings})
                    )
                    .await
                    .0,
                    StatusCode::FORBIDDEN
                );
            }
            let clinical = role == "clinician" || role == "read_only";
            assert_eq!(
                call(&app, "GET", &file, Some(token), json!(null)).await.0,
                if clinical {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            let (status, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
            assert_eq!(status, StatusCode::OK);
            for kind in ["documents", "image_edits", "document_revisions"] {
                if clinical {
                    assert_eq!(
                        state[kind].as_array().unwrap().len(),
                        1,
                        "{role} should read {kind}"
                    );
                } else {
                    assert!(
                        state
                            .get(kind)
                            .is_none_or(|value| value.as_array().is_some_and(Vec::is_empty)),
                        "{role} leaked {kind}"
                    );
                }
            }
        }
    }
    #[tokio::test]
    async fn payment_plan_roles_and_protected_collections() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, patient) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Plan test"}),
        )
        .await;
        let (status, charge) = call(&app,"POST","/api/ledger",Some(&admin),json!({"patient_id":patient["id"],"kind":"adjustment","amount_cents":10000,"description":"Fictional charge"})).await;
        assert_eq!(status, StatusCode::CREATED, "{charge}");
        let payload = json!({"patient_id":patient["id"],"charge_ids":[charge["id"]],"title":"Test installments","first_due_date":Local::now().date_naive().to_string(),"frequency":"monthly","installment_count":3,"down_payment_cents":0});
        let (status, plan) = call(
            &app,
            "POST",
            "/api/payment-plans/create",
            Some(&admin),
            payload.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{plan}");
        let plan_id = plan["id"].as_i64().unwrap();
        for kind in ["payment_plans", "payment_plan_payments"] {
            assert_eq!(
                call(
                    &app,
                    "POST",
                    &format!("/api/{kind}"),
                    Some(&admin),
                    plan.clone()
                )
                .await
                .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
            assert_eq!(
                call(
                    &app,
                    "PUT",
                    &format!("/api/{kind}/{plan_id}"),
                    Some(&admin),
                    json!({"status":"closed"})
                )
                .await
                .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        for role in ["billing", "read_only", "clinician", "receptionist"] {
            let (status, staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            assert_eq!(status, StatusCode::CREATED, "{staff}");
            let (_, session) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = session["token"].as_str().unwrap();
            let financial = ["billing", "read_only"].contains(&role);
            assert_eq!(
                call(
                    &app,
                    "GET",
                    &format!("/api/payment-plans/{plan_id}"),
                    Some(token),
                    json!(null)
                )
                .await
                .0,
                if financial {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
            assert_eq!(
                state["payment_plans"].as_array().unwrap().len(),
                if financial { 1 } else { 0 }
            );
            if role != "billing" {
                for path in [
                    "/api/payment-plans/create".to_string(),
                    format!("/api/payment-plans/{plan_id}/payments"),
                    format!("/api/payment-plans/{plan_id}/close"),
                ] {
                    assert_eq!(
                        call(&app, "POST", &path, Some(token), payload.clone())
                            .await
                            .0,
                        StatusCode::FORBIDDEN
                    );
                }
            } else {
                let (_, credit)=call(&app,"POST","/api/ledger",Some(token),json!({"patient_id":patient["id"],"kind":"payment","amount_cents":-1000,"description":"Fictional payment"})).await;
                let (status,receipt)=call(&app,"POST",&format!("/api/payment-plans/{plan_id}/payments"),Some(token),json!({"payment_id":credit["id"],"amount_cents":1000,"request_id":"payment-plan-auth-test-001"})).await;
                assert_eq!(status, StatusCode::CREATED, "{receipt}");
            }
        }
    }
    #[tokio::test]
    async fn report_permissions_cover_json_and_csv_without_clinical_leaks() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, patient)=call(&app,"POST","/api/patients",Some(&admin),json!({"name":"Reports test","medical_alerts":"SECRET-CLINICAL-ALERT","notes":"SECRET-CLINICAL-NOTE","phone":"555-0100"})).await;
        let today = Local::now().date_naive().to_string();
        let (status, recall) = call(
            &app,
            "POST",
            "/api/recalls",
            Some(&admin),
            json!({"patient_id":patient["id"],"kind":"Routine recall","due_date":today}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{recall}");
        let (_, ledger)=call(&app,"POST","/api/ledger",Some(&admin),json!({"patient_id":patient["id"],"kind":"charge","amount_cents":1000,"description":"Test charge"})).await;
        assert!(ledger["id"].is_number());
        for role in ["billing", "read_only", "clinician", "receptionist"] {
            let (status, created)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            assert_eq!(status, StatusCode::CREATED, "{created}");
            let (_, session) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = session["token"].as_str().unwrap();
            for name in ["production", "aging", "payment-plans", "recalls"] {
                let allowed = name == "recalls" || ["billing", "read_only"].contains(&role);
                for suffix in ["", "?format=csv"] {
                    let (status, body) = call(
                        &app,
                        "GET",
                        &format!("/api/reports/{name}{suffix}"),
                        Some(token),
                        json!(null),
                    )
                    .await;
                    assert_eq!(
                        status,
                        if allowed {
                            StatusCode::OK
                        } else {
                            StatusCode::FORBIDDEN
                        },
                        "{role} {name}: {body}"
                    );
                    assert!(!body.to_string().contains("SECRET-CLINICAL"));
                    if name == "recalls" && suffix == "?format=csv" {
                        let response = app
                            .clone()
                            .oneshot(
                                Request::builder()
                                    .uri("/api/reports/recalls?format=csv")
                                    .header("authorization", format!("Bearer {token}"))
                                    .body(Body::empty())
                                    .unwrap(),
                            )
                            .await
                            .unwrap();
                        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
                        let csv = String::from_utf8(bytes.to_vec()).unwrap();
                        assert!(csv.contains("Reports test"));
                        assert!(!csv.contains("SECRET-CLINICAL"));
                    }
                    if name == "recalls" && suffix.is_empty() {
                        assert_eq!(body["rows"].as_array().unwrap().len(), 1);
                    }
                }
            }
        }
    }
    #[tokio::test]
    async fn recurring_calendar_is_readable_but_only_admin_can_change_rules() {
        use chrono::Datelike;
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let today = Local::now().date_naive();
        let rule = json!({"provider":"Dr Calendar","operatory":"Room Calendar","kind":"working","status":"active","reason":"Weekly availability","date_from":today.to_string(),"date_to":(today+chrono::Duration::days(28)).to_string(),"weekdays":[today.weekday().number_from_monday()],"interval_weeks":1,"start_time":"08:00","end_time":"17:00","excluded_dates":[]});
        let (status, created) = call(
            &app,
            "POST",
            "/api/recurring-schedules/create",
            Some(&admin),
            rule.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        assert_eq!(created["revision"], 1);
        let id = created["id"].as_i64().unwrap();
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/recurring_schedules",
                Some(&admin),
                rule.clone()
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "PUT",
                &format!("/api/recurring_schedules/{id}"),
                Some(&admin),
                json!({"status":"inactive"})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let calendar = format!("/api/scheduling/calendar?date_from={today}&date_to={today}");
        for role in ["billing", "read_only", "clinician", "receptionist"] {
            let (status, staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            assert_eq!(status, StatusCode::CREATED, "{staff}");
            let (_, session) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = session["token"].as_str().unwrap();
            let (status, body) = call(&app, "GET", &calendar, Some(token), json!(null)).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["entries"].as_array().unwrap().len(), 1);
            let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
            assert_eq!(state["recurring_schedules"].as_array().unwrap().len(), 1);
            assert_eq!(
                call(
                    &app,
                    "POST",
                    "/api/recurring-schedules/create",
                    Some(token),
                    rule.clone()
                )
                .await
                .0,
                StatusCode::FORBIDDEN
            );
            assert_eq!(
                call(
                    &app,
                    "PUT",
                    &format!("/api/recurring-schedules/{id}"),
                    Some(token),
                    json!({"revision":1,"status":"inactive"})
                )
                .await
                .0,
                StatusCode::FORBIDDEN
            );
        }
        let (status, changed) = call(
            &app,
            "PUT",
            &format!("/api/recurring-schedules/{id}"),
            Some(&admin),
            json!({"revision":1,"reason":"Updated hours"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{changed}");
        assert_eq!(changed["revision"], 2);
        assert_eq!(
            call(
                &app,
                "PUT",
                &format!("/api/recurring-schedules/{id}"),
                Some(&admin),
                json!({"revision":1,"reason":"Stale change"})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
    }
    #[tokio::test]
    async fn patient_forms_bind_staff_capture_and_enforce_clinical_roles() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, patient) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Fictional form patient","dob":"1990-01-01"}),
        )
        .await;
        let schema = json!({"title":"Fictional test form","kind":"intake","body":"Test content for software verification.","fields":[{"key":"ack","label":"Reviewed test content","type":"checkbox","required":true}]});
        let (status, template) = call(
            &app,
            "POST",
            "/api/form-templates/create",
            Some(&admin),
            schema.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{template}");
        let template_id = template["id"].as_i64().unwrap();
        let (status, form) = call(
            &app,
            "POST",
            "/api/patient-forms/create",
            Some(&admin),
            json!({"patient_id":patient["id"],"template_id":template_id}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{form}");
        let id = form["id"].as_i64().unwrap();
        for kind in ["form_templates", "form_template_versions", "patient_forms"] {
            assert_eq!(
                call(
                    &app,
                    "POST",
                    &format!("/api/{kind}"),
                    Some(&admin),
                    form.clone()
                )
                .await
                .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
            assert_eq!(
                call(
                    &app,
                    "PUT",
                    &format!("/api/{kind}/{id}"),
                    Some(&admin),
                    json!({"status":"final"})
                )
                .await
                .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        for role in ["clinician", "read_only", "billing", "receptionist"] {
            let (status, staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":format!("Captured by {role}"),"role":role,"password":"sufficiently-long-password"})).await;
            assert_eq!(status, StatusCode::CREATED, "{staff}");
            let (_, session) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = session["token"].as_str().unwrap();
            assert_eq!(
                call(
                    &app,
                    "POST",
                    "/api/form-templates/create",
                    Some(token),
                    schema.clone()
                )
                .await
                .0,
                StatusCode::FORBIDDEN
            );
            assert_eq!(
                call(
                    &app,
                    "PUT",
                    &format!("/api/form-templates/{template_id}"),
                    Some(token),
                    json!({"revision":1,"active":false})
                )
                .await
                .0,
                StatusCode::FORBIDDEN
            );
            let (status, updated) = call(
                &app,
                "PUT",
                &format!("/api/patient-forms/{id}"),
                Some(token),
                json!({"revision":1,"answers":{"ack":true}}),
            )
            .await;
            if role == "clinician" {
                assert_eq!(status, StatusCode::OK, "{updated}");
                let (status,signed)=call(&app,"POST",&format!("/api/patient-forms/{id}/finalize"),Some(token),json!({"revision":updated["revision"],"signer_name":"Declared fictional signer","signer_role":"patient","signature_method":"typed","strokes":[],"acknowledged":true,"captured_actor":{"id":999,"name":"Forged"},"finalized_at":"forged"})).await;
                assert_eq!(status, StatusCode::OK, "{signed}");
                assert_eq!(signed["captured_actor"]["id"], staff["id"]);
                assert_eq!(signed["captured_actor"]["name"], "Captured by clinician");
                assert_ne!(signed["finalized_at"], "forged");
                assert_eq!(
                    signed["signature"]["signer_name"],
                    "Declared fictional signer"
                );
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN);
            }
            let (correction_status, correction) = call(
                &app,
                "POST",
                &format!("/api/patient-forms/{id}/correct"),
                Some(token),
                json!({"revision":3,"reason":"Correct entered answer","actor":{"id":999}}),
            )
            .await;
            if role == "clinician" {
                assert_eq!(correction_status, StatusCode::CREATED, "{correction}");
                assert_eq!(correction["correction"]["actor"]["id"], staff["id"]);
                assert_eq!(correction["status"], "draft");
            } else {
                assert_eq!(correction_status, StatusCode::FORBIDDEN);
            }
            let clinical = ["clinician", "read_only"].contains(&role);
            let (status, export) = call(
                &app,
                "GET",
                &format!("/api/patient-forms/{id}/export"),
                Some(token),
                json!(null),
            )
            .await;
            assert_eq!(
                status,
                if clinical {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            if clinical {
                assert_eq!(export["valid"], true);
                assert!(
                    export["canonical_payload"]
                        .as_str()
                        .unwrap()
                        .contains("Declared fictional signer")
                );
            }
            let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
            for kind in ["form_templates", "form_template_versions", "patient_forms"] {
                assert_eq!(
                    state[kind].as_array().unwrap().len(),
                    if clinical {
                        if kind == "patient_forms" { 2 } else { 1 }
                    } else {
                        0
                    }
                );
            }
        }
    }
    #[tokio::test]
    async fn appointment_queue_roles_and_link_forgery_are_enforced() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, p) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Queue role fixture"}),
        )
        .await;
        let payload = json!({"patient_id":p["id"],"reason":"Restorative visit","duration_minutes":45,"provider":"Dr. Morgan","operatory":"Room 1","priority":"asap","procedure_ids":[]});
        let (_, search_entry) = call(
            &app,
            "POST",
            "/api/appointment-queue",
            Some(&admin),
            payload.clone(),
        )
        .await;
        for (index, role) in ["clinician", "receptionist", "billing", "read_only"]
            .iter()
            .enumerate()
        {
            let (_,staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            let (_, login) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = login["token"].as_str().unwrap();
            let search_url = format!(
                "/api/appointment-queue/{}/slots?revision=1&date_from=2026-10-12&date_to=2026-10-12",
                search_entry["id"]
            );
            let (search_status, result) =
                call(&app, "GET", &search_url, Some(token), json!(null)).await;
            assert_eq!(search_status, StatusCode::OK, "{result}");
            assert_eq!(result["entry"]["patient_id"], p["id"]);
            assert_eq!(
                call(
                    &app,
                    "GET",
                    &(search_url + "&patient_id=999"),
                    Some(token),
                    json!(null)
                )
                .await
                .0,
                StatusCode::BAD_REQUEST
            );
            let (status, entry) = call(
                &app,
                "POST",
                "/api/appointment-queue",
                Some(token),
                payload.clone(),
            )
            .await;
            if ["clinician", "receptionist"].contains(role) {
                assert_eq!(status, StatusCode::CREATED, "{entry}");
                assert_eq!(entry["history"][0]["actor"]["id"], staff["id"]);
                let (status,result)=call(&app,"POST",&format!("/api/appointment-queue/{}/book",entry["id"]),Some(token),json!({"revision":1,"start":format!("2026-10-{:02}T09:00",index+1),"provider":"Dr. Morgan","operatory":"Room 1"})).await;
                assert_eq!(status, StatusCode::OK, "{result}");
                let aid = result["appointment"]["id"].as_i64().unwrap();
                let (_, patched) = call(
                    &app,
                    "PUT",
                    &format!("/api/appointments/{aid}"),
                    Some(token),
                    json!({"expected_appointment":result["appointment"],"queue_id":999}),
                )
                .await;
                assert_eq!(patched["queue_id"], entry["id"]);
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN);
                assert_eq!(call(&app,"POST","/api/appointment-queue/1/book",Some(token),json!({"revision":1,"start":"2026-10-12T09:00","provider":"Dr. Morgan","operatory":"Room 1"})).await.0,StatusCode::FORBIDDEN);
            }
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/appointment_queue",
                Some(&admin),
                payload
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(call(&app,"POST","/api/appointments",Some(&admin),json!({"patient_id":p["id"],"start":"2026-10-12T09:00","end":"2026-10-12T10:00","queue_id":1})).await.0,StatusCode::UNPROCESSABLE_ENTITY);
    }
    #[tokio::test]
    async fn attendance_roles_actor_binding_and_generic_protection() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, p) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Attendance fixture"}),
        )
        .await;
        for (index, role) in ["clinician", "receptionist", "billing", "read_only"]
            .iter()
            .enumerate()
        {
            let (_,staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            let (_, login) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = login["token"].as_str().unwrap();
            let (_,appointment)=call(&app,"POST","/api/appointments",Some(&admin),json!({"patient_id":p["id"],"start":format!("2026-10-{:02}T09:00",index+1),"end":format!("2026-10-{:02}T10:00",index+1)})).await;
            let id = appointment["id"].as_i64().unwrap();
            let (status, arrived) = call(
                &app,
                "POST",
                &format!("/api/appointments/{id}/attendance"),
                Some(token),
                json!({"action":"arrive","revision":0}),
            )
            .await;
            let (confirmation_status,confirmation)=call(&app,"POST",&format!("/api/appointments/{id}/confirmation"),Some(token),json!({"revision":0,"expected_start":appointment["start"],"confirmation":"confirmed","channel":"phone","note":"Staff recorded response"})).await;
            assert_eq!(
                confirmation_status,
                if ["clinician", "receptionist"].contains(role) {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                "{confirmation}"
            );
            if ["clinician", "receptionist"].contains(role) {
                assert_eq!(status, StatusCode::OK, "{arrived}");
                let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
                assert_eq!(
                    state["confirmation_events"]
                        .as_array()
                        .unwrap()
                        .last()
                        .unwrap()["actor"]["id"],
                    staff["id"]
                );
                let event = state["attendance_events"]
                    .as_array()
                    .unwrap()
                    .last()
                    .unwrap();
                assert_eq!(event["actor"]["id"], staff["id"]);
                assert_eq!(event["after"]["arrived_at"], arrived["arrived_at"]);
                let (patched_status, patched) = call(
                    &app,
                    "PUT",
                    &format!("/api/appointments/{id}"),
                    Some(token),
                    json!({"expected_appointment":confirmation,"arrived_at":null,"attendance_revision":999,"dismissed_at":"forged"}),
                )
                .await;
                assert_eq!(patched_status, StatusCode::OK);
                assert_eq!(patched["arrived_at"], arrived["arrived_at"]);
                assert_eq!(patched["attendance_revision"], 1);
                assert!(patched["dismissed_at"].is_null());
                assert_eq!(
                    call(
                        &app,
                        "PUT",
                        &format!("/api/appointments/{id}"),
                        Some(token),
                        json!({"expected_appointment":patched,"start":"2026-11-01T09:00","end":"2026-11-01T10:00"})
                    )
                    .await
                    .0,
                    StatusCode::CONFLICT
                );
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN);
            }
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/confirmation_events",
                Some(&admin),
                json!({"patient_id":p["id"]})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/attendance_events",
                Some(&admin),
                json!({"patient_id":p["id"]})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    #[tokio::test]
    async fn tooth_positions_are_clinical_append_only_and_bind_authenticated_actor() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, p) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Position fixture"}),
        )
        .await;
        let payload = json!({"patient_id":p["id"],"operation":"set","teeth":[{"tooth":"4","revision":0}],"values":{"rotate":20},"reason":"Schematic review"});
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/tooth-positions/change",
                None,
                payload.clone()
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        for role in ["clinician", "read_only", "billing", "receptionist"] {
            let (_,staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            let (_, login) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = login["token"].as_str().unwrap();
            let (status, result) = call(
                &app,
                "POST",
                "/api/tooth-positions/change",
                Some(token),
                payload.clone(),
            )
            .await;
            if role == "clinician" {
                assert_eq!(status, StatusCode::CREATED, "{result}");
                assert_eq!(result["items"][0]["actor"]["id"], staff["id"]);
                let id = result["items"][0]["id"].as_i64().unwrap();
                assert_eq!(
                    call(
                        &app,
                        "PUT",
                        &format!("/api/tooth_positions/{id}"),
                        Some(&admin),
                        json!({"position":{}})
                    )
                    .await
                    .0,
                    StatusCode::UNPROCESSABLE_ENTITY
                );
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN);
            }
            let (visibility_status,visibility)=call(&app,"POST","/api/tooth-visibility/change",Some(token),json!({"patient_id":p["id"],"tooth":"4","revision":0,"hidden":true,"reason":"Display only"})).await;
            if role == "clinician" {
                assert_eq!(visibility_status, StatusCode::CREATED);
                assert_eq!(visibility["actor"]["id"], staff["id"]);
            } else {
                assert_eq!(visibility_status, StatusCode::FORBIDDEN);
            }
            let (capture_status,captured)=call(&app,"POST","/api/chart-annotations/capture",Some(token),json!({"frame":{"patient_id":p["id"],"view":"mouth","dentition":"permanent","layers":[]}})).await;
            if role == "clinician" {
                assert_eq!(capture_status, StatusCode::OK);
                let (saved_status,saved)=call(&app,"POST","/api/chart-annotations/save",Some(token),json!({"frame":captured["snapshot"]["frame"],"fingerprint":captured["fingerprint"],"strokes":[],"labels":[{"x":0.1,"y":0.2,"color":"black","text":"Review"}],"note":"Clinical capture"})).await;
                assert_eq!(saved_status, StatusCode::CREATED, "{saved}");
                assert_eq!(saved["actor"]["id"], staff["id"]);
                let id = saved["id"].as_i64().unwrap();
                let (revision_status, revised) = call(&app,"POST",&format!("/api/chart-annotations/{id}/revise"),Some(token),json!({"patient_id":p["id"],"fingerprint":saved["fingerprint"],"operation":"void","reason":"Clinical correction"})).await;
                assert_eq!(revision_status, StatusCode::CREATED, "{revised}");
                assert_eq!(revised["actor"]["id"], staff["id"]);
                assert_eq!(
                    call(
                        &app,
                        "PUT",
                        &format!("/api/chart_annotations/{id}"),
                        Some(&admin),
                        json!({"note":"Overwrite"})
                    )
                    .await
                    .0,
                    StatusCode::UNPROCESSABLE_ENTITY
                );
            } else {
                assert_eq!(capture_status, StatusCode::FORBIDDEN);
                assert_eq!(call(&app,"POST","/api/chart-annotations/1/revise",Some(token),json!({"patient_id":p["id"],"fingerprint":"fake","operation":"void","reason":"Forbidden"})).await.0,StatusCode::FORBIDDEN);
            }
            let (_, state) = call(&app, "GET", "/api/state", Some(token), json!(null)).await;
            let export_id = state["chart_annotations"]
                .as_array()
                .and_then(|v| v.first())
                .and_then(|v| v["id"].as_i64())
                .unwrap_or(1);
            let (export_status, _) = call(
                &app,
                "GET",
                &format!("/api/chart-annotations/{export_id}/export-context"),
                Some(token),
                json!(null),
            )
            .await;
            assert_eq!(
                export_status,
                if ["clinician", "read_only"].contains(&role) {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            assert_eq!(
                state["chart_annotations"].as_array().unwrap().len(),
                2 * usize::from(["clinician", "read_only"].contains(&role))
            );
            assert_eq!(
                state["tooth_visibility"].as_array().unwrap().len(),
                usize::from(["clinician", "read_only"].contains(&role))
            );
            assert_eq!(
                state["tooth_positions"].as_array().unwrap().len(),
                usize::from(["clinician", "read_only"].contains(&role))
            );
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/tooth_positions",
                Some(&admin),
                json!({"patient_id":p["id"]})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    #[tokio::test]
    async fn insurance_verification_roles_history_and_immutable_records() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, plan) = call(
            &app,
            "POST",
            "/api/insurance_plans",
            Some(&admin),
            json!({"carrier":"Review fixture","plan_name":"Shared review"}),
        )
        .await;
        let mut revision = 0;
        for role in ["billing", "receptionist", "clinician", "read_only"] {
            let (_, staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            let (_, login) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = login["token"].as_str().unwrap();
            assert_eq!(
                call(
                    &app,
                    "GET",
                    "/api/insurance-verification/queue?date_from=2026-10-12&date_to=2026-10-13",
                    Some(token),
                    Value::Null
                )
                .await
                .0,
                if role == "clinician" {
                    StatusCode::FORBIDDEN
                } else {
                    StatusCode::OK
                }
            );
            let body = json!({"scope":"benefits","target_id":plan["id"],"revision":revision,"expected":plan,"status":"in_progress","source":"internal","note":"Assigned for manual payer review","assignee_id":staff["id"],"verified_on":null,"valid_through":null});
            let (status, event) = call(
                &app,
                "POST",
                "/api/insurance-verification/review",
                Some(token),
                body,
            )
            .await;
            if ["billing", "receptionist"].contains(&role) {
                assert_eq!(status, StatusCode::OK, "{event}");
                revision += 1;
                assert_eq!(event["actor"]["id"], staff["id"]);
                assert_eq!(event["assignee"]["id"], staff["id"]);
                assert_eq!(event["revision"], revision);
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN)
            }
            assert_eq!(
                call(
                    &app,
                    "GET",
                    &format!(
                        "/api/insurance-verification/history?scope=benefits&target_id={}",
                        plan["id"]
                    ),
                    Some(token),
                    Value::Null
                )
                .await
                .0,
                if role == "clinician" {
                    StatusCode::FORBIDDEN
                } else {
                    StatusCode::OK
                }
            );
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/insurance_verifications",
                Some(&admin),
                json!({})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "PUT",
                "/api/insurance_verifications/1",
                Some(&admin),
                json!({"note":"overwrite"})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let (_, history) = call(
            &app,
            "GET",
            &format!(
                "/api/insurance-verification/history?scope=benefits&target_id={}",
                plan["id"]
            ),
            Some(&admin),
            Value::Null,
        )
        .await;
        assert_eq!(history["events"].as_array().unwrap().len(), 2);
    }
    #[tokio::test]
    async fn enrollment_corrections_require_billing_and_preserve_history() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, p) = call(
            &app,
            "POST",
            "/api/patients",
            Some(&admin),
            json!({"name":"Coverage role fixture"}),
        )
        .await;
        let (_, plan) = call(
            &app,
            "POST",
            "/api/insurance_plans",
            Some(&admin),
            json!({"carrier":"Fixture","plan_name":"Coverage"}),
        )
        .await;
        let (_,e)=call(&app,"POST","/api/enrollments",Some(&admin),json!({"patient_id":p["id"],"plan_id":plan["id"],"subscriber_name":"Fixture","subscriber_id":"ORIGINAL","effective_date":"2020-01-01","revision":999,"updated_at":"forged"})).await;
        assert_eq!(e["revision"], 0);
        assert!(e["updated_at"].is_null());
        for role in ["clinician", "receptionist", "read_only", "billing"] {
            let(_,staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            let (_, login) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = login["token"].as_str().unwrap();
            let(status,updated)=call(&app,"POST",&format!("/api/enrollments/{}/revise",e["id"]),Some(token),json!({"expected":e,"reason":"Correct member number","details":{"subscriber_name":"Fixture","subscriber_id":"CORRECTED","relationship":"self","priority":1,"effective_date":"2020-01-01","end_date":""}})).await;
            assert_eq!(
                status,
                if role == "billing" {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                "{updated}"
            );
            let source = if role == "billing" {
                updated.clone()
            } else {
                e.clone()
            };
            let (reorder_status,_)=call(&app,"POST","/api/enrollments/reorder",Some(token),json!({"patient_id":p["id"],"expected":[source],"priorities":[{"enrollment_id":e["id"],"priority":3}],"reason":"Review order"})).await;
            assert_eq!(
                reorder_status,
                if role == "billing" {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            let (status, h) = call(
                &app,
                "GET",
                &format!("/api/enrollments/{}/history", e["id"]),
                Some(token),
                Value::Null,
            )
            .await;
            assert_eq!(
                status,
                if ["billing", "read_only"].contains(&role) {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            if role == "billing" {
                assert_eq!(h["events"][0]["actor"]["id"], staff["id"]);
                assert_eq!(h["initial"], e);
            }
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/enrollment_priority_changes",
                Some(&admin),
                json!({})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/enrollment_revisions",
                Some(&admin),
                json!({})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "PUT",
                "/api/enrollment_revisions/1",
                Some(&admin),
                json!({})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "PUT",
                &format!("/api/enrollments/{}", e["id"]),
                Some(&admin),
                json!({"patient_id":999})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    #[tokio::test]
    async fn benefit_rules_require_billing_and_are_immutable() {
        let (app, _) = setup();
        let admin = bootstrap_admin(&app).await;
        let (_, plan) = call(
            &app,
            "POST",
            "/api/insurance_plans",
            Some(&admin),
            json!({"carrier":"Rules fixture","plan_name":"Example"}),
        )
        .await;
        for role in ["clinician", "receptionist", "read_only", "billing"] {
            let(_,staff)=call(&app,"POST","/api/staff",Some(&admin),json!({"username":role,"display_name":role,"role":role,"password":"sufficiently-long-password"})).await;
            let (_, login) = call(
                &app,
                "POST",
                "/api/auth/login",
                None,
                json!({"username":role,"password":"sufficiently-long-password"}),
            )
            .await;
            let token = login["token"].as_str().unwrap();
            let (status, _) = call(
                &app,
                "GET",
                &format!(
                    "/api/insurance/benefits?scope=plan&target_id={}",
                    plan["id"]
                ),
                Some(token),
                Value::Null,
            )
            .await;
            assert_eq!(
                status,
                if ["billing", "read_only"].contains(&role) {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            let (status, _) = call(
                &app,
                "GET",
                &format!(
                    "/api/insurance/exclusions?scope=plan&target_id={}",
                    plan["id"]
                ),
                Some(token),
                Value::Null,
            )
            .await;
            assert_eq!(
                status,
                if ["billing", "read_only"].contains(&role) {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            let(status,event)=call(&app,"POST","/api/insurance/benefits",Some(token),json!({"scope":"plan","target_id":plan["id"],"revision":0,"expected":plan,"rules":[{"label":"Fixture coinsurance","matcher":{"kind":"all"},"percent":80,"priority":1,"effective_from":"2020-01-01","effective_through":""}],"reason":"Payer information recorded by staff"})).await;
            assert_eq!(
                status,
                if role == "billing" {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            if role == "billing" {
                assert_eq!(event["actor"]["id"], staff["id"]);
            }
        }
        assert_eq!(
            call(
                &app,
                "POST",
                "/api/insurance_benefit_versions",
                Some(&admin),
                json!({})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(
                &app,
                "PUT",
                "/api/insurance_benefit_versions/1",
                Some(&admin),
                json!({"rules":[]})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[cfg(test)]
mod clinical_print_permissions {
    #[test]
    fn clinical_print_requires_clinical_read_access() {
        for role in ["admin", "clinician", "billing", "receptionist", "read_only"] {
            assert!(super::allowed(
                role,
                "GET",
                "/api/patients/1/appointment-history"
            ));
        }
        for role in ["admin", "clinician", "read_only"] {
            assert!(super::allowed(
                role,
                "GET",
                "/api/patients/1/clinical-history/print"
            ));
        }
        for role in ["billing", "receptionist"] {
            assert!(!super::allowed(
                role,
                "GET",
                "/api/patients/1/clinical-history/print"
            ));
        }
    }
}
