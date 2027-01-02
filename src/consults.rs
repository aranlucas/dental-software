//! Clinical handoffs with explicit chart and report review. Scheduling and the
//! ledger remain independent of transcribed outside service information.
use super::*;
pub(crate) mod incoming;
pub(crate) mod packet;
mod services;
pub(crate) mod specialist;
use workflow::{check_revision, object, on_patient, past_day, signed_attempt};
pub(super) const REVIEW: &str = "referral_reviews";
pub(super) const RECORDS: &[&str] = &[
    REVIEW,
    packet::PACKET,
    packet::LOG,
    specialist::replies::REPLY,
];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(packet::routes())
        .merge(incoming::routes())
        .merge(specialist::routes())
        .route("/api/consults/record", post(record_event))
        .route(
            "/consult-services.js",
            asset(
                "text/javascript",
                include_str!("../static/consult-services.js"),
            ),
        )
        .route(
            "/consults.js",
            asset("text/javascript", include_str!("../static/consults.js")),
        )
        .route(
            "/consults.css",
            asset("text/css", include_str!("../static/consults.css")),
        )
}
fn terminal(status: &Value) -> bool {
    matches!(status.as_str(), Some("closed" | "cancelled" | "declined"))
}
pub(super) fn check_transition(c: &Connection, item: &Value, status: &Value) -> ApiResult<()> {
    if terminal(status) && specialist::replies::unresolved(c, integer(item, "id")?)? {
        return Err(conflict(
            "Handle outstanding specialist replies before closing this referral.",
        ));
    }
    if terminal(status)
        && item["origin"]["form_id"].is_i64()
        && incoming::files::pending(c, integer(item, "id")?)?
    {
        return Err(conflict(
            "Review the incoming office files before closing this referral.",
        ));
    }
    if terminal(&item["status"]) {
        return Err(conflict("Reopen this referral before adding progress."));
    }
    if terminal(status) && services::orders(item).any(|s| s["result_id"].is_null()) {
        return Err(conflict(
            "Resolve each requested service before closing or declining this referral.",
        ));
    }
    if terminal(status)
        && item["followup"]["reports"].as_array().is_some_and(|r| {
            r.iter()
                .any(|s| s["review_id"].is_null() && s["withdrawal_id"].is_null())
        })
    {
        return Err(conflict(
            "Review or withdraw all pending reports before closing a referral.",
        ));
    }
    Ok(())
}

fn owner(c: &Connection, data: &Value) -> ApiResult<Value> {
    if data["owner_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(data, "owner_id")?;
    team::directory(c)?
        .into_iter()
        .find(|r| r["id"] == id && matches!(r["role"].as_str(), Some("admin" | "clinician")))
        .ok_or_else(|| bad("Choose an active clinical team member."))
}
pub(super) fn attachment(c: &Connection, pid: i64, data: &Value) -> ApiResult<Value> {
    if data.is_null() {
        return Ok(Value::Null);
    }
    object(data, &["document_id", "revision"])?;
    let id = integer(data, "document_id")?;
    let d = on_patient(c, pid, "documents", id)?;
    check_revision(&d, data)?;
    Ok(
        json!({"document_id":id,"name":d["name"],"revision":d["revision"],"media_type":d["media_type"]}),
    )
}
fn visit(c: &Connection, pid: i64, data: &Value) -> ApiResult<Value> {
    object(
        data,
        &[
            "appointment_id",
            "start",
            "end",
            "status",
            "provider",
            "operatory",
        ],
    )?;
    let id = integer(data, "appointment_id")?;
    let a = on_patient(c, pid, "appointments", id)?;
    let snapshot = json!({"appointment_id":id,"start":a["start"],"end":a["end"],"status":a["status"],"provider":a["provider"],"operatory":a["operatory"]});
    if &snapshot != data || matches!(a["status"].as_str(), Some("broken" | "cancelled")) {
        return Err(conflict(
            "Review the current appointment before linking it to this referral.",
        ));
    }
    Ok(snapshot)
}

fn report_action(c: &Connection, r: &Value, data: &Value, review: bool) -> ApiResult<Value> {
    let id = integer(data, "report_id")?;
    let index = &r["followup"]["reports"];
    let entry = index
        .as_array()
        .and_then(|all| all.iter().find(|s| s["report_id"] == id))
        .ok_or_else(|| bad("Select a report from this referral."))?;
    let report = on_patient(c, integer(r, "patient_id")?, REVIEW, id)?;
    if report["action"] != "report"
        || report["referral_id"] != r["id"]
        || !entry["withdrawal_id"].is_null()
    {
        return Err(conflict(
            "This report is unavailable. Review the referral again.",
        ));
    }
    if review {
        object(data, &["report_id", "disposition"])?;
        if !entry["review_id"].is_null() {
            return Err(conflict("This report already has a signed review."));
        }
        choice(data, "disposition", &["follow_up", "no_action", "clarify"])?;
        let doc = &report["detail"]["document"];
        if !doc.is_null() {
            let current = on_patient(
                c,
                integer(r, "patient_id")?,
                "documents",
                integer(doc, "document_id")?,
            )?;
            if current["revision"] != doc["revision"] {
                return Err(conflict(
                    "The attached chart file changed. Withdraw this report and enter its correction.",
                ));
            }
        }
    } else {
        object(data, &["report_id"])?;
        if services::orders(r).any(|s| s["report_id"] == id) {
            return Err(conflict(
                "Reopen the service results using this report before withdrawing it.",
            ));
        }
    }
    Ok(data.clone())
}

fn details(c: &Connection, r: &Value, action: &str, data: &Value) -> ApiResult<(Value, Value)> {
    let pid = integer(r, "patient_id")?;
    let incoming = r["direction"] == "incoming";
    let mut next = r["status"].clone();
    let mut item = json!({});
    match action {
        "request_service" | "service_result" | "reopen_service" => {
            item = services::details(c, r, action, data)?
        }
        "assign" => {
            object(data, &["owner_id", "priority"])?;
            choice(data, "priority", &["normal", "urgent"])?;
            item = json!({"owner":owner(c,data)?,"priority":data["priority"]});
        }
        "accept" | "decline" if incoming => {
            object(data, &[])?;
            if !r["followup"]["decision"].is_null() || !r["followup"]["visit"].is_null() {
                return Err(conflict(
                    "The incoming referral has already been decided or linked to a visit.",
                ));
            }
            next = if action == "accept" {
                json!("accepted")
            } else {
                json!("declined")
            };
        }
        "reopen" => {
            object(data, &[])?;
            next = json!("open");
        }
        "link" if incoming => {
            item = visit(c, pid, data)?;
            next = json!("scheduled");
        }
        "outside" if !incoming => {
            object(data, &["visit_date", "provider", "location"])?;
            item = json!({"visit_date":canonical_day(text(data,"visit_date")?)?,"provider":text(data,"provider")?,"location":text(data,"location")?});
            next = json!("scheduled");
        }
        "unlink" if !r["followup"]["visit"].is_null() => {
            object(data, &[])?;
            item = r["followup"]["visit"].clone();
            if next == "scheduled" {
                next = json!("contacted");
            }
        }
        "report" => {
            object(data, &["author", "report_date", "summary", "document"])?;
            item = json!({"author":text(data,"author")?,"report_date":past_day(data,"report_date")?,"summary":text(data,"summary")?,
       "document":attachment(c,pid,&data["document"])?});
            next = json!("report received");
        }
        "review" | "withdraw" => {
            item = report_action(c, r, data, action == "review")?;
            next = if action == "review" {
                json!("report reviewed")
            } else {
                json!("report withdrawn")
            };
        }
        _ => {
            return Err(bad(
                "Choose an action available for this referral direction and visit.",
            ));
        }
    }
    Ok((next, item))
}
fn apply(r: &mut Value, review: &Value) -> ApiResult<()> {
    let detail = &review["detail"];
    let f = &mut r["followup"];
    if f.is_null() {
        *f = json!({"priority":"normal","reports":[]});
    }
    let action = text(review, "action")?;
    match action {
        "request_service" | "service_result" | "reopen_service" => {
            services::apply(f, action, review)?
        }
        "assign" => {
            f["owner"] = detail["owner"].clone();
            f["priority"] = detail["priority"].clone();
        }
        "accept" | "decline" => f["decision"] = review["status"].clone(),
        "reopen" if f["decision"] == "declined" => f["decision"] = Value::Null,
        "link" | "outside" => f["visit"] = detail.clone(),
        "unlink" => f["visit"] = Value::Null,
        "report" | "review" | "withdraw" => {
            let rows = f["reports"]
                .as_array_mut()
                .ok_or_else(|| bad("Invalid referral report history."))?;
            if action == "report" {
                rows.push(json!({"report_id":review["id"]}));
            } else {
                let report = rows
                    .iter_mut()
                    .find(|s| s["report_id"] == detail["report_id"])
                    .ok_or_else(|| bad("Missing referral report."))?;
                report[if action == "review" {
                    "review_id"
                } else {
                    "withdrawal_id"
                }] = review["id"].clone();
            }
        }
        _ => {}
    }
    Ok(())
}

async fn record_event(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "referral_id",
            "revision",
            "action",
            "due_date",
            "detail",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(review) = prior {
        return Ok(Json(review));
    }
    let mut r = on_patient(
        &tx,
        integer(&v, "patient_id")?,
        "referrals",
        integer(&v, "referral_id")?,
    )?;
    check_revision(&r, &v)?;
    let action = text(&v, "action")?;
    if terminal(&r["status"]) != (action == "reopen") {
        return Err(conflict("Review this referral’s current status."));
    }
    let (action, payload, reply_id) = if action == "handle_reply" {
        let (a, d, id) = specialist::replies::disposition(&tx, &r, &v["detail"])?;
        (a, d, Some(id))
    } else {
        (action, v["detail"].clone(), None)
    };
    let (next, item) = if reply_id.is_some() && matches!(action, "reply_read" | "reply_declined") {
        (r["status"].clone(), json!({}))
    } else {
        details(&tx, &r, action, &payload)?
    };
    if action != "reopen" {
        check_transition(&tx, &r, &next)?;
    }
    let due = canonical_day(text(&v, "due_date")?)?;
    let review = workflow::create(
        &tx,
        REVIEW,
        json!({"patient_id":r["patient_id"],"referral_id":r["id"],"referral_revision":r["revision"],
   "action":action,"status":next,"due_date":due,"reply_id":reply_id,"detail":item,"note":text(&v,"note")?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    apply(&mut r, &review)?;
    let event = json!({"status":next,"note":review["note"],"review_id":review["id"],"action":action,"previous_due_date":r["due_date"],"due_date":due});
    r["due_date"] = json!(due);
    workflow::transition(&tx, "referrals", &mut r, event)?;
    tx.commit()?;
    Ok(Json(review))
}
