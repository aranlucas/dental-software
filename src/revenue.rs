//! Insurance worklists and manual payer correspondence. Procedures, coverage
//! and amounts are frozen at the time each request or batch is recorded.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, object, on_patient, optional};
pub(super) const RECORDS: &[&str] = &[
    "preauthorizations",
    "claim_activities",
    "claim_batches",
    "remittances",
];
pub(super) const GLOBAL: &[&str] = &["claim_batches", "remittances"];
pub(super) type Created = ApiResult<(StatusCode, Json<Value>)>;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/claim-paper.js",
            asset("text/javascript", include_str!("../static/claim-paper.js")),
        )
        .route(
            "/claim-paper.css",
            asset("text/css", include_str!("../static/claim-paper.css")),
        )
        .route(
            "/revenue.js",
            asset("text/javascript", include_str!("../static/revenue.js")),
        )
        .route(
            "/revenue.css",
            asset("text/css", include_str!("../static/revenue.css")),
        )
        .route(
            "/api/revenue/preauthorizations",
            post(request_authorization),
        )
        .route(
            "/api/revenue/preauthorizations/{id}/status",
            post(authorization_status),
        )
        .route("/api/revenue/claims/{id}/activities", post(activity))
        .route("/api/revenue/batches", post(batch))
        .route("/api/revenue/remittances/preview", post(remit::preview))
        .route("/api/revenue/remittances", post(remit::post_batch))
}

// Billing staff can assemble a claim without access to chart notes, medical
// alerts, specialty records, clinical findings or source documents.
pub(super) fn billable_services(c: &Connection) -> ApiResult<Value> {
    let mut result = Vec::new();
    for p in list(c, "procedures")? {
        if !matches!(
            p["status"].as_str(),
            Some("planned" | "proposed" | "accepted" | "completed")
        ) {
            continue;
        }
        result.push(json!({"id":p["id"],"patient_id":p["patient_id"],"status":p["status"],"provider":p["provider"],
           "description":p["description"],"fee_cents":p["fee_cents"],"code":p["code"],"tooth":p["tooth"],"surfaces":p["surfaces"],"completed_at":p["completed_at"]}));
    }
    Ok(json!(result))
}
pub(super) fn validate_dates(v: &Value, key: &str) -> ApiResult<NaiveDate> {
    let d = canonical_day(text(v, key)?)?;
    if d < Local::now().date_naive() {
        return Err(bad("Choose today or a future date"));
    }
    Ok(d)
}

pub(super) fn attachments(c: &Connection, pid: i64, input: &Value) -> ApiResult<Vec<Value>> {
    let Some(ids) = input.get("document_ids") else {
        return Ok(vec![]);
    };
    let ids = ids
        .as_array()
        .filter(|ids| ids.len() <= 10)
        .ok_or_else(|| bad("Choose up to 10 attachments"))?;
    if !ids.is_empty() && auth::current_actor().is_some_and(|a| a.role != "admin") {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "An administrator must select the clinical attachments".into(),
        ));
    }
    let mut used = BTreeSet::new();
    let mut files = vec![];
    for id in ids {
        let id = id.as_i64().ok_or_else(|| bad("Select a document"))?;
        if !used.insert(id) {
            return Err(bad("Each attachment may be included once"));
        }
        let d = on_patient(c, pid, "documents", id)?;
        if d["media_type"] == "application/dicom" {
            return Err(bad(
                "DICOM headers may contain extra patient details. Review a display copy instead.",
            ));
        }
        let present: bool =
            c.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE id=?)", [id], |r| {
                r.get(0)
            })?;
        if !present {
            return Err(conflict("An attached file is unavailable"));
        }
        files.push(json!({"document_id":id,"name":d["name"],"media_type":d["media_type"],"revision":d["revision"]}));
    }
    Ok(files)
}
fn contains_line(auth: &Value, line: &Value) -> bool {
    auth["lines"].as_array().is_some_and(|lines| {
        lines
            .iter()
            .any(|l| l["procedure_id"] == line["procedure_id"])
    })
}
pub(super) fn matching_approvals(
    c: &Connection,
    enrollment: &Value,
    service: NaiveDate,
    lines: &[Value],
) -> ApiResult<Vec<Value>> {
    let mut matches = vec![];
    for a in list(c, "preauthorizations")? {
        if a["patient_id"] != enrollment["patient_id"]
            || a["enrollment_id"] != enrollment["id"]
            || a["plan_id"] != enrollment["plan_id"]
            || a["subscriber_id"] != enrollment["subscriber_id"]
            || !matches!(a["status"].as_str(), Some("approved" | "partial"))
            || date(&a, "expires")? < service
            || date(&a, "effective")? > service
        {
            continue;
        }
        let matched = lines
            .iter()
            .filter(|l| {
                a["lines"]
                    .as_array()
                    .is_some_and(|issued| issued.contains(*l))
            })
            .map(|l| l["procedure_id"].clone())
            .collect::<Vec<_>>();
        if !matched.is_empty() {
            matches.push(json!({"id":a["id"],"status":a["status"],"reference":a["reference"],"expires":a["expires"],"procedure_ids":matched}));
        }
    }
    Ok(matches)
}
async fn request_authorization(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "enrollment_id",
            "procedure_ids",
            "service_date",
            "follow_up",
            "narrative",
            "document_ids",
            "expected_lines",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let day = validate_dates(&v, "service_date")?;
    let follow_up = validate_dates(&v, "follow_up")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let enrollment = on_patient(&tx, pid, "enrollments", integer(&v, "enrollment_id")?)?;
    if !finance::coverage_contains(&enrollment, day)? {
        return Err(bad("Coverage is not effective on the proposed date"));
    }
    let plan = record(&tx, "insurance_plans", integer(&enrollment, "plan_id")?)?;
    let (lines, total) = finance::selected_lines(&tx, &v, &["planned", "proposed", "accepted"])?;
    if v["expected_lines"].as_array() != Some(&lines) {
        return Err(conflict(
            "Review the latest proposed services before requesting approval",
        ));
    }
    if total < 1 {
        return Err(bad("Choose a service with a positive fee"));
    }
    for a in list(&tx, "preauthorizations")? {
        if a["patient_id"] == pid
            && a["enrollment_id"] == enrollment["id"]
            && (matches!(a["status"].as_str(), Some("pending" | "more information"))
                || (matches!(a["status"].as_str(), Some("approved" | "partial"))
                    && date(&a, "expires")? >= day
                    && date(&a, "effective")? <= day))
            && lines.iter().any(|line| contains_line(&a, line))
        {
            return Err(conflict(
                "A selected service already has an open request or approval. Review it before creating another.",
            ));
        }
    }
    let files = attachments(&tx, pid, &v)?;
    let item = workflow::create(
        &tx,
        "preauthorizations",
        json!({"patient_id":pid,"plan_id":plan["id"],"carrier":plan["carrier"],"plan_name":plan["plan_name"],
        "enrollment_id":enrollment["id"],"subscriber_id":enrollment["subscriber_id"],"subscriber_name":enrollment["subscriber_name"],"service_date":day,
        "follow_up":follow_up,"lines":lines,"total_cents":total,"narrative":text(&v,"narrative")?,
        "attachments":files,"status":"pending","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
async fn authorization_status(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "revision",
            "status",
            "note",
            "reference",
            "approved_cents",
            "effective",
            "expires",
            "follow_up",
            "document_ids",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut a = on_patient(&tx, pid, "preauthorizations", id)?;
    check_revision(&a, &v)?;
    let status = text(&v, "status")?;
    if !matches!(
        (a["status"].as_str(), status),
        (
            Some("pending" | "more information"),
            "more information" | "approved" | "partial" | "denied" | "withdrawn"
        ) | (Some("approved" | "partial"), "withdrawn")
    ) {
        return Err(conflict(
            "This request is closed or the requested change is unavailable",
        ));
    }
    let mut event = json!({"note":text(&v,"note")?,"reference":optional(&v,"reference")?,"status":status,"attachments":attachments(&tx,pid,&v)?});
    if matches!(status, "approved" | "partial") {
        let amount = integer(&v, "approved_cents")?;
        let start = canonical_day(text(&v, "effective")?)?;
        let end = canonical_day(text(&v, "expires")?)?;
        let amount_limit = integer(&a, "total_cents")?;
        if !(1..=amount_limit).contains(&amount)
            || end < start
            || (status == "partial" && amount == amount_limit)
        {
            return Err(bad(
                "Review approved amount and validity dates. A partial approval must be below the request total.",
            ));
        }
        let enrollment = on_patient(&tx, pid, "enrollments", integer(&a, "enrollment_id")?)?;
        if a["plan_id"] != enrollment["plan_id"]
            || a["subscriber_id"] != enrollment["subscriber_id"]
        {
            return Err(conflict(
                "Coverage changed. Withdraw the prior request before replacing it.",
            ));
        }
        text(&v, "reference")?;
        for k in ["approved_cents", "effective", "expires", "reference"] {
            event[k] = v[k].clone();
            a[k] = v[k].clone();
        }
    } else if status == "more information" {
        event["follow_up"] = json!(validate_dates(&v, "follow_up")?);
        a["follow_up"] = event["follow_up"].clone();
    }
    workflow::transition(&tx, "preauthorizations", &mut a, event)?;
    tx.commit()?;
    Ok(Json(a))
}
async fn activity(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "expected_status",
            "last_activity_id",
            "kind",
            "note",
            "reference",
            "follow_up",
            "document_ids",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let claim = on_patient(&tx, pid, "claims", id)?;
    let prior = list(&tx, "claim_activities")?
        .into_iter()
        .rev()
        .find(|a| a["claim_id"] == id);
    if claim["status"] != v["expected_status"]
        || claim["status"] == "void"
        || prior.as_ref().map(|a| &a["id"]).unwrap_or(&Value::Null) != &v["last_activity_id"]
    {
        return Err(conflict(
            "This claim changed or is void. Refresh before filing a follow-up.",
        ));
    }
    let k = text(&v, "kind")?;
    if !matches!(
        k,
        "note"
            | "attachment"
            | "inquiry"
            | "more information"
            | "denial"
            | "appeal"
            | "resolved"
            | "rejected"
            | "resubmitted"
    ) {
        return Err(bad("Choose a follow-up action"));
    }
    if !matches!(k, "note" | "attachment")
        && !matches!(claim["status"].as_str(), Some("submitted" | "received"))
    {
        return Err(conflict(
            "Submit the claim before recording a payer response",
        ));
    }
    if k == "appeal"
        && !matches!(
            prior.as_ref().and_then(|p| p["open_issue"].as_str()),
            Some("denial" | "rejected" | "appeal")
        )
    {
        return Err(conflict("Record the denial or rejection before an appeal"));
    }
    let mut issue = prior
        .as_ref()
        .map(|p| p["open_issue"].clone())
        .unwrap_or(Value::Null);
    let mut due = prior
        .as_ref()
        .map(|p| p["follow_up"].clone())
        .unwrap_or(Value::Null);
    if matches!(
        k,
        "denial" | "rejected" | "appeal" | "more information" | "resubmitted"
    ) {
        issue = json!(k);
    }
    let next = optional(&v, "follow_up")?;
    if k == "resolved" {
        if !next.is_empty() {
            return Err(bad("Do not add a follow-up date to a resolved issue"));
        }
        issue = Value::Null;
        due = Value::Null;
    } else if !next.is_empty() || !matches!(k, "note" | "attachment") {
        due = json!(validate_dates(&v, "follow_up")?);
    }
    let attachments = attachments(&tx, pid, &v)?;
    if k == "attachment" && attachments.is_empty() {
        return Err(bad("Choose an attachment"));
    }
    if matches!(k, "appeal" | "resubmitted") {
        text(&v, "reference")?;
    }
    let item = workflow::create(
        &tx,
        "claim_activities",
        json!({"patient_id":pid,"claim_id":id,"kind":k,"note":text(&v,"note")?,"reference":optional(&v,"reference")?,
        "follow_up":due,"attachments":attachments,"open_issue":issue,"claim_status":claim["status"],"prior_id":v["last_activity_id"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(super) fn claim_packet(
    c: &Connection,
    claim: &Value,
    activities: &[Value],
) -> ApiResult<Value> {
    let enrollment = &claim["enrollment_snapshot"];
    let current = record(c, "enrollments", integer(claim, "enrollment_id")?)?;
    let plan = &claim["plan_snapshot"];
    if [
        "plan_id",
        "subscriber_id",
        "subscriber_name",
        "relationship",
        "priority",
    ]
    .iter()
    .any(|key| current[*key] != enrollment[*key])
    {
        return Err(conflict(
            "Subscriber or coverage priority changed. Review the affected claim.",
        ));
    }
    let patient = record(c, "patients", integer(claim, "patient_id")?)?;
    let mut attachments = Vec::new();
    let mut seen = BTreeSet::new();
    for activity in activities
        .iter()
        .rev()
        .filter(|a| a["claim_id"] == claim["id"])
    {
        for d in activity["attachments"]
            .as_array()
            .ok_or_else(|| bad("Invalid attachment manifest"))?
        {
            if seen.insert(integer(d, "document_id")?) {
                attachments.push(d.clone());
            }
        }
    }
    let mut packet = json!({"claim_id":claim["id"],"patient_id":patient["id"],"name":patient["name"],"dob":patient["dob"],
       "service_date":claim["service_date"],"carrier":plan["carrier"],"plan":plan["plan_name"],"subscriber_name":enrollment["subscriber_name"],
       "subscriber_id":enrollment["subscriber_id"],"relationship":enrollment["relationship"],"priority":claim["priority"],
       "lines":claim["lines"],"total_cents":claim["total_cents"],"authorizations":claim["authorizations"],"attachments":attachments,"coordination":cob::packet(c,claim)?});
    if let Some(values) = claim.get("predeterminations") {
        packet["predeterminations"] = values.clone();
    }
    if let Some(ortho) = claim.get("orthodontics") {
        packet["orthodontics"] = ortho.clone();
    }
    Ok(packet)
}

async fn batch(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(&v, &["target", "items", "reference", "acknowledged"])?;
    choice(&v, "target", &["ready", "submitted"])?;
    let target = text(&v, "target")?;
    let reference = text(&v, "reference")?;
    if reference.len() > 150 {
        return Err(bad("Use a batch reference up to 150 bytes"));
    }
    if v["acknowledged"] != true {
        return Err(bad("Confirm the reviewed claim selection"));
    }
    let items = v["items"]
        .as_array()
        .filter(|items| (1..=100).contains(&items.len()))
        .ok_or_else(|| bad("Choose 1–100 claims"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    for prior in list(&tx, "claim_batches")? {
        if text(&prior, "reference")?.eq_ignore_ascii_case(reference) {
            return Err(conflict("Batch reference already exists"));
        }
    }
    let activities = list(&tx, "claim_activities")?;
    let mut used = BTreeSet::new();
    let mut packets = vec![];
    let mut total = 0;
    for item in items {
        object(
            item,
            &["id", "patient_id", "total_cents", "last_activity_id"],
        )?;
        let id = integer(item, "id")?;
        if !used.insert(id) {
            return Err(bad("Select a claim only once"));
        }
        let claim = on_patient(&tx, integer(item, "patient_id")?, "claims", id)?;
        let latest = activities
            .iter()
            .rfind(|a| a["claim_id"] == id)
            .map(|a| &a["id"])
            .unwrap_or(&Value::Null);
        if latest != &item["last_activity_id"] || claim["total_cents"] != item["total_cents"] {
            return Err(conflict(
                "A selected claim changed. Review its details before batching.",
            ));
        }
        packets.push(claim_packet(&tx, &claim, &activities)?);
        total += integer(&claim, "total_cents")?;
        finance::set_status(&tx, id, target)?;
    }
    let result = workflow::create(
        &tx,
        "claim_batches",
        json!({"reference":reference,"status":target,"claims":packets,"total_cents":total,"delivery":"manual","count":items.len()}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(result)))
}
