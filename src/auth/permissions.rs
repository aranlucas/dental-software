//! Narrow a base role's write privileges with shared permission groups.
//! Full membership and change history are private to administrators.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object};
const GROUP: &str = "permission_groups";
const MEMBER: &str = "permission_memberships";
pub(crate) const PRIVATE: &[&str] = &[GROUP, MEMBER];
const ROLES: &[&str] = &["receptionist", "clinician", "billing"];
const FRONT: &[&str] = &["receptionist", "clinician"];
const CLINIC: &[&str] = &["clinician"];
const BILL: &[&str] = &["billing"];
const PLAN: &[&str] = &["receptionist", "billing"];
// One source for the editor, the staff explanation and the write boundary.
const RIGHTS: &[(&str, &str, &str, &[&str])] = &[
    (
        "new_patient",
        "Register patients",
        "Create new patient charts.",
        ROLES,
    ),
    (
        "patient",
        "Edit patient details",
        "Change patient records, contacts, flags or home offices and accept contact updates.",
        ROLES,
    ),
    (
        "book",
        "Book or move visits",
        "Schedule visits, change times, rooms, providers or linked treatment, manage a queue or grant booking access.",
        FRONT,
    ),
    (
        "cancel",
        "Cancel or break visits",
        "Cancel an appointment or record a broken appointment.",
        FRONT,
    ),
    (
        "attendance",
        "Update visit attendance",
        "Record check-in, seating or dismissal.",
        FRONT,
    ),
    (
        "portal",
        "Issue portal passes",
        "Share local access to forms, case decisions, appointments or a specialist packet.",
        FRONT,
    ),
    (
        "outreach",
        "Record patient contact",
        "Send portal replies, record campaign choices, create contact records and record return or reminder activity.",
        ROLES,
    ),
    (
        "messaging",
        "Send office messages",
        "Send staff chat messages and request help in the office.",
        ROLES,
    ),
    (
        "tasks",
        "Change team tasks",
        "Create, assign or update tasks, including batch follow-ups.",
        ROLES,
    ),
    (
        "recall",
        "Manage recalls",
        "Create or update recall cycles, including automatic enrollment from completed care.",
        FRONT,
    ),
    (
        "eligibility",
        "Verify coverage",
        "Record checks and generate or review benefit files.",
        PLAN,
    ),
    (
        "clinical",
        "Record clinical care",
        "Change chart findings, medical reviews, exams, signed notes, referrals or periodontal exams.",
        CLINIC,
    ),
    (
        "treatment",
        "Plan treatment",
        "Create or revise treatment, cases and estimates.",
        CLINIC,
    ),
    (
        "complete",
        "Complete care",
        "Mark procedures or visits complete and post their charges.",
        CLINIC,
    ),
    (
        "documents",
        "Add or change images and files",
        "Upload, organize or mark up patient images or documents.",
        CLINIC,
    ),
    (
        "forms",
        "Manage forms",
        "Prepare, sign or correct forms.",
        CLINIC,
    ),
    (
        "lab",
        "Manage lab cases",
        "Create or change laboratory work.",
        CLINIC,
    ),
    (
        "supplies",
        "Change inventory",
        "Record supply use, orders, stock holds or instrument tracking.",
        CLINIC,
    ),
    (
        "charges",
        "Record charges",
        "Add manual charges to patient accounts.",
        BILL,
    ),
    (
        "payments",
        "Post payments",
        "Record patient or insurance receipts, household payments and allocations.",
        BILL,
    ),
    (
        "adjust",
        "Adjust balances and move credit",
        "Post adjustments, write-offs and family credit transfers.",
        BILL,
    ),
    (
        "refund",
        "Issue refunds",
        "Record patient and insurance refunds.",
        BILL,
    ),
    (
        "claims",
        "Manage claims",
        "Change authorizations, claims, remittances, appeals or claim files.",
        BILL,
    ),
    (
        "insurance",
        "Change insurance setup",
        "Change plans, coverage, benefits, fee schedules or billed fees.",
        BILL,
    ),
    (
        "accounts",
        "Manage statements and installments",
        "Issue statements, set orthodontic fees, change payment plans and record collection activity.",
        BILL,
    ),
    (
        "deposits",
        "Close days and deposit payments",
        "Record deposits and close out a day.",
        BILL,
    ),
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/permissions.js",
            asset(
                "text/javascript",
                include_str!("../../static/permissions.js"),
            ),
        )
        .route(
            "/permissions.css",
            asset("text/css", include_str!("../../static/permissions.css")),
        )
        .route("/api/access/groups", get(index).post(group))
        .route("/api/access/assign", post(assign))
}
fn rights(role: &str) -> Value {
    json!(RIGHTS.iter().filter(|(_,_,_,roles)|roles.contains(&role)).map(|(key,title,description,_)|json!({"key":key,"title":title,"description":description})).collect::<Vec<_>>())
}
fn membership(c: &Connection, id: i64) -> ApiResult<Value> {
    let raw=c.query_row("SELECT data FROM records WHERE kind=? AND json_extract(data,'$.staff_id')=? ORDER BY id DESC LIMIT 1",params![MEMBER,id],|r|r.get::<_,String>(0)).optional()?;
    match raw {
        Some(data) => serde_json::from_str(&data).map_err(|_| forbidden()),
        None => Ok(json!({"id":0,"group_id":null})),
    }
}
fn assigned(c: &Connection, a: &Actor) -> ApiResult<Option<Value>> {
    if !ROLES.contains(&a.role.as_str()) {
        return Ok(None);
    }
    let m = membership(c, a.id)?;
    if m["group_id"].is_null() {
        return Ok(None);
    }
    let item = record(c, GROUP, integer(&m, "group_id")?)?;
    if item["role"] != a.role || item["archived"] != false || !item["blocked"].is_array() {
        return Err(forbidden());
    }
    Ok(Some(item))
}
pub(crate) fn personal(c: &Connection, a: &Actor) -> ApiResult<Value> {
    let Some(g) = assigned(c, a)? else {
        return Ok(Value::Null);
    };
    let mut r = rights(&a.role);
    if let Some(options) = r.as_array_mut() {
        options.retain(|v| {
            g["blocked"]
                .as_array()
                .is_some_and(|list| list.contains(&v["key"]))
        });
    }
    Ok(json!({"name":g["name"],"blocked":r}))
}
fn directory(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut stmt=c.prepare("SELECT id FROM staff WHERE role IN ('billing','clinician','receptionist') ORDER BY display_name,id")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    ids.into_iter()
        .map(|id| {
            let mut person = staff(c, id)?;
            let m = membership(c, id)?;
            person["assignment_id"] = m["id"].clone();
            person["group_id"] = m["group_id"].clone();
            Ok(person)
        })
        .collect()
}
async fn index(State(db): State<Db>) -> ApiResult<Json<Value>> {
    administrator()?;
    let c = lock(&db)?;
    let staff = directory(&c)?;
    let groups = list(&c, GROUP)?;
    let history = list(&c, MEMBER)?;
    let mut options = json!({});
    for role in ROLES {
        options[role] = rights(role);
    }
    Ok(Json(
        json!({"staff":staff,"groups":groups,"rights":options,"history":history}),
    ))
}
fn validate(v: &Value) -> ApiResult<&str> {
    if v["confirm"] != true {
        return Err(bad("Confirm the effect on staff permissions and sessions"));
    }
    let reason = text(v, "reason")?;
    if reason.chars().count() > 500 || reason.chars().any(char::is_control) {
        return Err(bad(
            "Use a single line of up to 500 characters for the reason",
        ));
    }
    Ok(reason)
}
fn exclusions(v: &Value, role: &str) -> ApiResult<BTreeSet<String>> {
    let rows = v["blocked"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Restrict at least one action, or use the standard role"))?;
    let mut keys = BTreeSet::new();
    for key in rows {
        let code = key.as_str().ok_or_else(|| bad("Choose a known action"))?;
        if !RIGHTS
            .iter()
            .any(|(k, _, _, roles)| *k == code && roles.contains(&role))
            || !keys.insert(code.to_string())
        {
            return Err(bad("Choose each action once for the selected base role"));
        }
    }
    Ok(keys)
}
fn clear_sessions(c: &Connection, id: i64) -> ApiResult<usize> {
    Ok(c.execute("DELETE FROM sessions WHERE staff_id=?", [id])?)
}
fn members(c: &Connection, id: i64) -> ApiResult<Vec<i64>> {
    let mut users = directory(c)?
        .into_iter()
        .filter(|v| v["group_id"] == id)
        .map(|v| integer(&v, "id"))
        .collect::<ApiResult<Vec<_>>>()?;
    users.sort();
    Ok(users)
}
async fn group(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    administrator()?;
    object(
        &v,
        &[
            "id",
            "role",
            "name",
            "blocked",
            "reason",
            "confirm",
            "archive",
            "revision",
            "member_ids",
        ],
    )?;
    let reason = validate(&v)?;
    choice(&v, "role", ROLES)?;
    let role = text(&v, "role")?;
    let name = text(&v, "name")?;
    if name.chars().count() > 75 || name.chars().any(char::is_control) {
        return Err(bad("Use a short group name on one line"));
    }
    let blocked = json!(exclusions(&v, role)?);
    let archive = v["archive"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to archive"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let actor = access::identify(&tx, &h, false)?;
    if actor.role != "admin" {
        return Err(forbidden());
    }
    if !archive
        && list(&tx, GROUP)?.iter().any(|r| {
            r["id"] != v["id"]
                && r["archived"] == false
                && r["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase() == name.to_lowercase())
        })
    {
        return Err(conflict("This permission group name is already in use"));
    }
    let mut event = json!({"status":if archive{"archived"}else{"active"},"reason":reason,"name":name,"blocked":blocked});
    let mut ended = 0;
    let result = if v["id"].is_null() {
        if archive || !v["revision"].is_null() || !v["member_ids"].is_null() {
            return Err(bad("Create the group before assigning staff"));
        }
        event["recorded_at"] = json!(Utc::now().to_rfc3339());
        event["recorded_by"] = json!(actor_snapshot());
        create(
            &tx,
            GROUP,
            json!({"name":name,"role":role,"archived":false,"blocked":blocked,"events":[event],"status":"active"}),
        )?
    } else {
        let id = integer(&v, "id")?;
        let mut item = record(&tx, GROUP, id)?;
        check_revision(&item, &v)?;
        if item["archived"] != false || item["role"] != role {
            return Err(conflict(
                "Refresh and choose an active group with the same base role",
            ));
        }
        let users = members(&tx, id)?;
        if v["member_ids"] != json!(users) {
            return Err(conflict(
                "The group membership changed. Refresh and review staff.",
            ));
        }
        if archive {
            if !users.is_empty() {
                return Err(conflict(
                    "Move all staff to another group or the standard role before archiving",
                ));
            }
            if item["name"] != name || item["blocked"] != blocked {
                return Err(bad("Archive the current group without changing it"));
            }
        } else if item["name"] == name && item["blocked"] == blocked {
            return Err(bad("Change the name or restricted actions"));
        }
        event["member_ids"] = json!(users);
        for id in users {
            ended += clear_sessions(&tx, id)?;
        }
        item["name"] = json!(name);
        item["blocked"] = blocked;
        item["archived"] = json!(archive);
        workflow::transition(&tx, GROUP, &mut item, event)?;
        item
    };
    tx.commit()?;
    Ok(Json(json!({"group":result,"ended":ended})))
}
fn record_assignment(
    c: &Connection,
    person: &Value,
    group: &Value,
    reason: &str,
) -> ApiResult<Value> {
    let member = integer(person, "id")?;
    let previous = membership(c, member)?;
    let assigned = create(
        c,
        MEMBER,
        json!({"staff_id":member,"display_name":person["display_name"],"role":person["role"],"group_id":group["id"],"group_name":group["name"],"group_revision":group["revision"],"blocked":group["blocked"],"previous_id":previous["id"],"previous_group_id":previous["group_id"],"previous_group_name":previous["group_name"],"reason":reason}),
    )?;
    audit(
        c,
        if group.is_null() {
            "remove_permission_group"
        } else {
            "assign_permission_group"
        },
        "staff",
        member,
    )?;
    Ok(assigned)
}
pub(super) fn initial(c: &Connection, person: &Value, v: &Value) -> ApiResult<()> {
    object(v, &["group_id", "revision", "reason", "confirm"])?;
    let reason = validate(v)?;
    let g = record(c, GROUP, integer(v, "group_id")?)?;
    check_revision(&g, v)?;
    if g["role"] != person["role"] || g["archived"] != false {
        return Err(conflict(
            "Choose a current group matching this staff member’s role",
        ));
    }
    record_assignment(c, person, &g, reason)?;
    Ok(())
}
pub(super) fn reset_for_role(c: &Connection, person: &Value) -> ApiResult<()> {
    let id = integer(person, "id")?;
    if !membership(c, id)?["group_id"].is_null() {
        record_assignment(c, person, &Value::Null, "Staff base role changed")?;
    }
    Ok(())
}
async fn assign(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    administrator()?;
    object(
        &v,
        &["group_id", "revision", "role", "staff", "reason", "confirm"],
    )?;
    let reason = validate(&v)?;
    choice(&v, "role", ROLES)?;
    let role = text(&v, "role")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if access::identify(&tx, &h, false)?.role != "admin" {
        return Err(forbidden());
    }
    let group = if v["group_id"].is_null() {
        if !v["revision"].is_null() {
            return Err(bad("Review the standard role"));
        }
        Value::Null
    } else {
        let g = record(&tx, GROUP, integer(&v, "group_id")?)?;
        check_revision(&g, &v)?;
        if g["role"] != role || g["archived"] != false {
            return Err(conflict("Choose an active group for this role"));
        }
        g
    };
    let changes = v["staff"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 100)
        .ok_or_else(|| bad("Select 1–100 members of this role"))?;
    let mut seen = BTreeSet::new();
    let mut ended = 0;
    for row in changes {
        object(row, &["id", "assignment_id", "active"])?;
        let id = integer(row, "id")?;
        let person = staff(&tx, id)?;
        if !seen.insert(id) || person["role"] != role || person["active"] != row["active"] {
            return Err(conflict(
                "Review staff roles and status, selecting each person only once",
            ));
        }
        let current = membership(&tx, id)?;
        if current["id"] != row["assignment_id"] || current["group_id"] == group["id"] {
            return Err(conflict(
                "This staff assignment changed or is already in effect. Refresh before reassigning.",
            ));
        }
        record_assignment(&tx, &person, &group, reason)?;
        ended += clear_sessions(&tx, id)?;
    }
    tx.commit()?;
    Ok(Json(json!({"assigned":changes.len(),"ended":ended})))
}
// A workflow can touch several protected resources. Check the actual writes
// inside the transaction, including charges, insurance allocations and recalls.
fn restrict(group: &Value, right: &str) -> ApiResult<()> {
    if group["blocked"]
        .as_array()
        .ok_or_else(forbidden)?
        .iter()
        .any(|v| v == right)
    {
        let title = RIGHTS
            .iter()
            .find(|(k, _, _, _)| *k == right)
            .map(|(_, title, _, _)| *title)
            .unwrap_or("Make this change");
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            format!(
                "Your permission group restricts “{title}”. Ask an administrator to review your access."
            ),
        ));
    }
    Ok(())
}
pub(crate) fn office_message(c: &Connection, a: &Actor) -> ApiResult<()> {
    if let Some(group) = assigned(c, a)? {
        restrict(&group, "messaging")?;
    }
    Ok(())
}
pub(crate) fn task_owner(c: &Connection, id: i64, role: &str) -> ApiResult<bool> {
    if !matches!(role, "admin" | "clinician" | "billing" | "receptionist") {
        return Ok(false);
    }
    let staff = Actor {
        id,
        role: role.into(),
        name: String::new(),
        station: String::new(),
    };
    Ok(assigned(c, &staff)?.is_none_or(|g| restrict(&g, "tasks").is_ok()))
}
pub(crate) fn clinical_owner(c: &Connection, id: i64, role: &str) -> ApiResult<bool> {
    if role == "admin" {
        return Ok(true);
    }
    if role != "clinician" {
        return Ok(false);
    }
    let staff = Actor {
        id,
        role: role.into(),
        name: String::new(),
        station: String::new(),
    };
    Ok(assigned(c, &staff)?.is_none_or(|g| restrict(&g, "clinical").is_ok()))
}
pub(crate) fn inventory_owner(c: &Connection, id: i64, role: &str) -> ApiResult<bool> {
    if role == "admin" {
        return Ok(true);
    }
    if role != "clinician" {
        return Ok(false);
    }
    let staff = Actor {
        id,
        role: role.into(),
        name: String::new(),
        station: String::new(),
    };
    Ok(assigned(c, &staff)?.is_none_or(|g| restrict(&g, "supplies").is_ok()))
}
pub(crate) fn pack_reviewer(c: &Connection, id: i64, role: &str) -> ApiResult<bool> {
    if role == "admin" {
        return Ok(true);
    }
    if role != "clinician" {
        return Ok(false);
    }
    let staff = Actor {
        id,
        role: role.into(),
        name: String::new(),
        station: String::new(),
    };
    Ok(assigned(c, &staff)?.is_none_or(|g| {
        ["clinical", "supplies"]
            .iter()
            .all(|k| restrict(&g, k).is_ok())
    }))
}
pub(crate) fn inquiry_owner(c: &Connection, id: i64, role: &str) -> ApiResult<bool> {
    if !matches!(role, "admin" | "receptionist") {
        return Ok(false);
    }
    let a = Actor {
        id,
        role: role.to_owned(),
        name: String::new(),
        station: String::new(),
    };
    Ok(assigned(c, &a)?.is_none_or(|g| restrict(&g, "outreach").is_ok()))
}
pub(crate) fn clinical_handoff(c: &Connection, staff_id: i64, role: &str) -> ApiResult<()> {
    if !matches!(role, "admin" | "clinician") {
        return Err(forbidden());
    }
    let a = Actor {
        id: staff_id,
        role: role.into(),
        name: String::new(),
        station: String::new(),
    };
    if let Some(g) = assigned(c, &a)? {
        for k in ["portal", "clinical", "documents"] {
            restrict(&g, k)?;
        }
    }
    Ok(())
}
pub(crate) fn welcome(c: &Connection, staff_id: i64, role: &str, times: bool) -> ApiResult<()> {
    if !matches!(role, "admin" | "receptionist") {
        return Err(forbidden());
    }
    let a = Actor {
        id: staff_id,
        role: role.into(),
        name: String::new(),
        station: String::new(),
    };
    if let Some(group) = assigned(c, &a)? {
        restrict(&group, "portal")?;
        restrict(&group, "outreach")?;
        if times {
            restrict(&group, "book")?;
        }
    }
    Ok(())
}
pub(crate) fn portal(
    c: &Connection,
    offer: bool,
    booking: &Value,
    has_forms: bool,
    has_instructions: bool,
    has_case: bool,
    has_files: bool,
) -> ApiResult<()> {
    let Some(a) = current_actor() else {
        return Ok(());
    };
    let Some(g) = assigned(c, &a)? else {
        return Ok(());
    };
    restrict(&g, "portal")?;
    if has_files {
        restrict(&g, "documents")?;
    }
    if has_case {
        restrict(&g, "treatment")?;
    }
    if has_instructions {
        restrict(&g, "clinical")?;
    }
    if has_forms {
        restrict(&g, "forms")?
    }
    if offer || !booking.is_null() {
        restrict(&g, "book")?
    }
    if booking["cancel"] == true {
        restrict(&g, "cancel")?
    }
    Ok(())
}
fn visit(c: &Connection, g: &Value, id: Option<i64>, v: &Value) -> ApiResult<()> {
    let old = if let Some(id) = id {
        record(c, "appointments", id)?
    } else {
        Value::Null
    };
    if v["status"] != old["status"] {
        match v["status"].as_str() {
            Some("cancelled" | "broken") => restrict(g, "cancel")?,
            Some("completed") => restrict(g, "complete")?,
            Some("arrived" | "seated") => restrict(g, "attendance")?,
            Some("scheduled") if !active(&old) => restrict(g, "book")?,
            _ => {}
        }
    }
    if id.is_none()
        || [
            "start",
            "end",
            "patient_id",
            "provider",
            "operatory",
            "procedure_ids",
            "visit_type_id",
            "recall_id",
        ]
        .iter()
        .any(|key| old[key] != v[key])
    {
        restrict(g, "book")?;
    }
    Ok(())
}
pub(crate) fn guard(c: &Connection, k: &str, id: Option<i64>, v: &Value) -> ApiResult<()> {
    let Some(a) = current_actor() else {
        return Ok(());
    };
    let Some(group) = assigned(c, &a)? else {
        return Ok(());
    };
    let key = match k {
        virtual_visits::EVENT if v["event"] == "displayed" => {
            restrict(
                &group,
                if v["details"]["reference"]["kind"] == "plan" {
                    "treatment"
                } else {
                    "documents"
                },
            )?;
            "clinical"
        }
        series::capture::RECORD => {
            restrict(&group, "documents")?;
            "clinical"
        }
        consults::packet::PACKET | consults::packet::LOG => {
            restrict(&group, "documents")?;
            "clinical"
        }
        campaigns::PREF if v["origin"] == "staff" => "outreach",
        sources::SOURCE | sources::LINK | duplicates::REVIEW => "patient",
        prospects::MATCH => "patient",
        prospects::HOLD => "book",
        prospects::INQUIRY | prospects::tracking::EVENT | sources::THANKS => "outreach",
        households::REGISTRATION => "new_patient",
        households::MOVE | households::CONTACTS | photos::CHANGE => "patient",
        "patients" if id.is_none() => "new_patient",
        "patients"
        | "patient_contacts"
        | "practice_flags"
        | "patient_sites"
        | office::MOVE
        | "contact_intakes" => "patient",
        "appointments" => return visit(c, &group, id, v),
        benefits::visits::REVIEW if a.role == "billing" => "insurance",
        benefits::visits::REVIEW => "book",
        sequences::PLAN
        | "appointment_queue"
        | "booking_groups"
        | "opening_preferences"
        | "opening_offers" => "book",
        "attendance_events" => "attendance",
        "communications" | unbooked::outreach::ACTION => "outreach",
        _ if office_calls::PRIVATE.contains(&k) && id.is_none() => "messaging",
        _ if letters::RECORDS.contains(&k) => "outreach",
        departures::EVENT if v["action"] == "complete" => "complete",
        departures::EVENT => "attendance",
        payment_requests::KIND
        | memberships::OFFER
        | memberships::DECISION
        | memberships::TERM
        | memberships::SIGNUP
        | memberships::PREF
        | memberships::ENDING
        | memberships::RETURN => "accounts",
        discounts::APPROVAL => "treatment",
        discounts::CORRECTION => "adjust",
        discounts::POSTING | memberships::USE => "complete",
        "ledger" if a.role == "clinician" && v["case_discount_id"].is_i64() => "complete",
        "ledger" if a.role == "clinician" && v["membership_term_id"].is_i64() => "complete",
        "allocations"
            if matches!(
                v["system_kind"].as_str(),
                Some("membership" | "case_discount")
            ) =>
        {
            if a.role == "clinician" {
                "complete"
            } else {
                "adjust"
            }
        }
        payment_requests::RESULT => "payments",
        installments::ENROLL => "accounts",
        installments::ENTRY | installments::BATCH => "payments",
        _ if financing::RECORDS.contains(&k) => "accounts",
        departures::BILLING => "accounts",
        preparation::EVENT
        | mailbox::routing::ROUTE
        | "tasks"
        | tasklists::LIST
        | tasklists::ROUTINE
        | unbooked::BATCH
        | unbooked::LINK => "tasks",
        "recalls" => "recall",
        "insurance_verifications" => "eligibility",
        "treatment_cases"
        | "treatment_plans"
        | cases::decisions::RECEIPT
        | cases::decisions::REVIEW => "treatment",
        "procedures" if v["status"] == "completed" => "complete",
        "procedures" if a.role == "billing" => "insurance",
        "procedures" => "treatment",
        "health_intakes"
        | "notes"
        | "tooth_findings"
        | "tooth_positions"
        | "tooth_visibility"
        | "chart_annotations"
        | arch_model::presentation::RECORD
        | virtual_visits::EVENT
        | virtual_visits::REVIEW
        | "perio_exams"
        | perio_paths::KIND
        | "dentition_reviews"
        | "diagnosis_reviews" => "clinical",
        consults::incoming::DECISION
            if v["files"].as_array().is_some_and(|items| !items.is_empty()) =>
        {
            restrict(&group, "documents")?;
            "clinical"
        }
        uploads::REVIEW | sharing::SHARE | "documents" | "image_edits" | "document_revisions" => {
            "documents"
        }
        _ if dicom::RECORDS.contains(&k) => "documents",
        "patient_forms" => "forms",
        _ if consents::RECORDS.contains(&k) => "forms",
        "lab_cases" => "lab",
        _ if labwork::RECORDS.contains(&k) => "lab",
        "ledger" => match v["kind"].as_str() {
            Some("charge") if a.role == "clinician" => "complete",
            Some("payment") => "payments",
            Some("charge") => "charges",
            Some("refund") => "refund",
            _ => "adjust",
        },
        "allocations" | "family_receipts" | income::credits::RUN => "payments",
        "refunds" => "refund",
        "credit_transfers" => "adjust",
        "claims" | "claim_outcomes" | "claim_supplemental_receipts" => "claims",
        _ if payers::RECORDS.contains(&k)
            || coverage_intake::RECORDS.contains(&k)
            || insurance_cards::RECORDS.contains(&k) =>
        {
            "insurance"
        }
        "insurance_plans"
        | "enrollments"
        | "fee_schedules"
        | "fee_schedule_versions"
        | "fee_schedule_assignments"
        | benefits::limits::EDITION
        | benefits::limits::EVENT
        | benefits::contracts::VERSION
        | benefits::substitutions::VERSION
        | benefits::categories::VERSION
        | benefits::categories::USAGE
        | benefits::categories::SPLIT
        | eligibility::reconcile::REVIEW
        | benefits::POLICY
        | benefits::OUTSIDE
        | benefits::PENDING
        | benefits::projections::QUOTE
        | benefits::projections::WITHDRAW
        | "insurance_benefit_versions"
        | "insurance_exclusion_versions"
        | "insurance_plan_classifications"
        | "enrollment_revisions"
        | "enrollment_priority_changes"
        | "billed_fee_assignments"
        | "billed_fee_refreshes" => "insurance",
        "payment_plans"
        | "payment_plan_payments"
        | "statements"
        | "walkouts"
        | "statement_runs"
        | "collection_events" => "accounts",
        _ if cycles::RECORDS.contains(&k) || ortho_billing::RECORDS.contains(&k) => "accounts",
        _ if retention::RECORDS.contains(&k) || reminders::RECORDS.contains(&k) => "outreach",
        _ if eligibility::RECORDS.contains(&k) => "eligibility",
        _ if recare::RECORDS.contains(&k) => "recall",
        _ if packets::RECORDS.contains(&k) => "forms",
        summaries::incoming::RECEIVED | summaries::incoming::reconcile::REVIEW => {
            restrict(&group, "clinical")?;
            "documents"
        }
        tissue::EXAM if v["photos"].as_array().is_some_and(|rows| !rows.is_empty()) => {
            restrict(&group, "clinical")?;
            "documents"
        }
        pathology::EVENT if !v["data"]["document"].is_null() || !v["document"].is_null() => {
            restrict(&group, "clinical")?;
            "documents"
        }
        summaries::EVENT if v["action"] == "structured" => {
            restrict(&group, "clinical")?;
            "documents"
        }
        aftercare::PROMPT if id.is_none() => "complete",
        _ if summaries::RECORDS.contains(&k)
            || aftercare::RECORDS.contains(&k)
            || care::RECORDS.contains(&k)
            || consults::RECORDS.contains(&k)
            || consults::incoming::PRIVATE.contains(&k)
            || notes::RECORDS.contains(&k)
            || prior::RECORDS.contains(&k)
            || medical::RECORDS.contains(&k)
            || implants::RECORDS.contains(&k)
            || prostheses::RECORDS.contains(&k)
            || vitals::RECORDS.contains(&k)
            || rx::RECORDS.contains(&k)
            || ortho::RECORDS.contains(&k)
            || endo::RECORDS.contains(&k)
            || surgery::RECORDS.contains(&k)
            || pathology::RECORDS.contains(&k)
            || tissue::RECORDS.contains(&k)
            || screenings::RECORDS.contains(&k)
            || callbacks::RECORDS.contains(&k)
            || chairside::RECORDS.contains(&k) =>
        {
            "clinical"
        }
        instruments::visits::ACTION | instruments::visits::EVENT | instruments::trace::STEP => {
            restrict(&group, "clinical")?;
            "supplies"
        }
        _ if supplies::RECORDS.contains(&k)
            || notices::RECORDS.contains(&k)
            || instruments::RECORDS.contains(&k) =>
        {
            "supplies"
        }
        _ if series::RECORDS.contains(&k) || overlays::RECORDS.contains(&k) => "documents",
        evidence::PROOF | evidence::EVENT if a.role == "clinician" => {
            restrict(&group, "documents")?;
            "clinical"
        }
        _ if evidence::RECORDS.contains(&k)
            || ortho_claims::RECORDS.contains(&k)
            || revenue::RECORDS.contains(&k)
            || predet::RECORDS.contains(&k)
            || era::RECORDS.contains(&k)
            || exchange::RECORDS.contains(&k)
            || acknowledge::RECORDS.contains(&k)
            || cob::RECORDS.contains(&k) =>
        {
            "claims"
        }
        _ if books::RECORDS.contains(&k) => "deposits",
        _ => return Ok(()),
    };
    restrict(&group, key)
}
