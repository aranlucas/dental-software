//! Local hand-offs and acceptance reviews. Every event carries its own staff,
//! order, receipt, dates and case revision. Corrections are additional events.
use super::*;
use workflow::past_day;
const FIELDS: &[&str] = &[
    "status",
    "quality",
    "shipment_id",
    "receipt_id",
    "review_id",
    "return_kind",
    "due_date",
    "due_time",
    "assignee",
    "check_on",
    "location",
    "appointment_id",
    "last_handling_day",
    "delivery_day",
    "cycle",
    "tracking_id",
];
fn snapshot(case: &Value) -> Value {
    Value::Object(
        FIELDS
            .iter()
            .map(|k| (k.to_string(), case[*k].clone()))
            .collect(),
    )
}
fn require_state(case: &Value, allowed: &[&str]) -> ApiResult<()> {
    if !allowed.contains(&text(case, "status")?) {
        return Err(conflict("This update is unavailable at the current stage"));
    }
    Ok(())
}
fn owner(c: &Connection, input: &Value) -> ApiResult<Value> {
    if input["assignee_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(input, "assignee_id")?;
    team::directory(c)?
        .into_iter()
        .find(|u| u["id"] == id && matches!(u["role"].as_str(), Some("admin" | "clinician")))
        .ok_or_else(|| bad("Choose an active clinical staff member"))
}
fn set_due(case: &mut Value, v: &Value, day: NaiveDate) -> ApiResult<()> {
    let due = canonical_day(text(v, "due_date")?)?;
    if due < day {
        return Err(bad("The promised return cannot precede this event"));
    }
    let time = optional(v, "due_time")?;
    if !time.is_empty() {
        let t = chrono::NaiveTime::parse_from_str(time, "%H:%M")
            .map_err(|_| bad("Use HH:MM for the due time"))?;
        if t.format("%H:%M").to_string() != time {
            return Err(bad("Use HH:MM for the due time"));
        }
    }
    case["due_date"] = json!(due);
    case["due_time"] = json!(time);
    Ok(())
}
fn allowed(v: &Value, op: &str) -> ApiResult<()> {
    let extra = match op {
        "assign" => &["assignee_id", "check_on"][..],
        "call" => &["check_on", "contact", "due_date", "due_time"],
        "visit" => &["appointment_id"],
        "dispatch" => &[
            "carrier",
            "tracking",
            "shipping_cents",
            "due_date",
            "due_time",
        ],
        "return" => &[
            "carrier",
            "tracking",
            "shipping_cents",
            "due_date",
            "due_time",
            "return_kind",
        ],
        "receive" => &["reference", "location"],
        "approve" | "hold" => &["reference", "location", "receipt_id", "check_on"],
        "deliver" => &["review_id", "appointment_id"],
        "cancel" => &[],
        "correct" => &["target_id"],
        _ => return Err(bad("Choose a case action")),
    };
    let mut keys = vec![
        "patient_id",
        "case_id",
        "revision",
        "slip_id",
        "day",
        "operation",
        "note",
        "confirm",
        "request_id",
    ];
    keys.extend_from_slice(extra);
    object(v, &keys)
}
fn reminder(v: &Value, day: NaiveDate) -> ApiResult<Value> {
    let follow = optional(v, "check_on")?;
    if follow.is_empty() {
        return Ok(Value::Null);
    }
    let date = canonical_day(follow)?;
    if date < day {
        return Err(bad("Follow-up cannot precede this event"));
    }
    Ok(json!(date))
}
fn apply(
    c: &Connection,
    case: &mut Value,
    v: &Value,
    event: &mut Value,
    day: NaiveDate,
) -> ApiResult<()> {
    let op = text(v, "operation")?;
    if op != "correct" {
        require_state(case, &["draft", "sent", "received"])?;
    }
    let physical = matches!(
        op,
        "dispatch" | "return" | "receive" | "approve" | "hold" | "deliver" | "cancel"
    );
    if physical && case["last_handling_day"].is_string() && day < date(case, "last_handling_day")? {
        return Err(bad(
            "Use a date on or after the preceding hand-off or review",
        ));
    }
    if physical {
        case["last_handling_day"] = json!(day);
        case["check_on"] = Value::Null;
    }
    match op {
        "assign" => {
            case["assignee"] = owner(c, v)?;
            case["check_on"] = reminder(v, day)?;
        }
        "call" => {
            event["contact"] = json!(line(v, "contact", true)?);
            case["check_on"] = reminder(v, day)?;
            if !optional(v, "due_date")?.is_empty() {
                require_state(case, &["draft", "sent"])?;
                set_due(case, v, day)?;
            } else if !optional(v, "due_time")?.is_empty() {
                return Err(bad("Choose a promised date with the time"));
            }
        }
        "visit" => {
            let link = linked(c, v, "appointment_id", "appointments")?;
            if let Some(visit) = link {
                if !active(&visit) || visit["status"] == "completed" {
                    return Err(bad("Choose an active delivery visit"));
                }
                event["visit_start"] = visit["start"].clone();
            }
            if case["appointment_id"] == v["appointment_id"] {
                return Err(bad("Choose a different delivery visit"));
            }
            case["appointment_id"] = v["appointment_id"].clone();
        }
        "dispatch" | "return" => {
            if op == "dispatch" {
                require_state(case, &["draft"])?;
            } else {
                require_state(case, &["received"])?;
                choice(
                    v,
                    "return_kind",
                    &["adjustment", "remake", "try_in", "other"],
                )?;
            }
            event["carrier"] = json!(line(v, "carrier", true)?);
            event["tracking"] = json!(line(v, "tracking", false)?);
            event["shipping_cents"] = json!(range(v, "shipping_cents", 0, 100_000_000)?);
            event["return_kind"] = v["return_kind"].clone();
            set_due(case, v, day)?;
            case["cycle"] = json!(
                case["cycle"]
                    .as_i64()
                    .unwrap_or(if op == "dispatch" { 0 } else { 1 })
                    + 1
            );
            case["status"] = json!("sent");
            case["quality"] = Value::Null;
            case["return_kind"] = v["return_kind"].clone();
            case["location"] = Value::Null;
            case["review_id"] = Value::Null;
            case["receipt_id"] = Value::Null;
        }
        "receive" => {
            require_state(case, &["sent"])?;
            event["reference"] = json!(line(v, "reference", true)?);
            case["location"] = json!(line(v, "location", true)?);
            case["quality"] = json!("pending");
            case["status"] = json!("received");
            case["review_id"] = Value::Null;
        }
        "approve" | "hold" => {
            require_state(case, &["received"])?;
            if v["receipt_id"] != case["receipt_id"] {
                return Err(conflict("Review the current receipt first"));
            }
            if op == "approve" && case["quality"] == "approved" {
                return Err(conflict("This receipt already passed review"));
            }
            let follow = reminder(v, day)?;
            if op == "approve" && !follow.is_null() {
                return Err(bad("A passed review does not need a follow-up date"));
            }
            case["check_on"] = follow;
            event["reference"] = json!(line(v, "reference", false)?);
            case["location"] = json!(line(v, "location", true)?);
            case["quality"] = json!(if op == "approve" { "approved" } else { "hold" });
        }
        "deliver" => {
            require_state(case, &["received"])?;
            if case["quality"] != "approved"
                || !case["review_id"].is_i64()
                || case["review_id"] != v["review_id"]
            {
                return Err(conflict(
                    "Pass the quality review for this receipt before delivery",
                ));
            }
            if v["appointment_id"] != case["appointment_id"] {
                return Err(conflict("Review the linked delivery visit"));
            }
            if let Some(visit) = linked(c, v, "appointment_id", "appointments")? {
                if !active(&visit) || timestamp(&visit, "start")?.date() != day {
                    return Err(conflict(
                        "Record the delivery on the linked visit date, or update the visit link",
                    ));
                }
                event["visit_start"] = visit["start"].clone();
            }
            case["status"] = json!("delivered");
            case["delivery_day"] = json!(day);
            case["location"] = Value::Null;
        }
        "cancel" => case["status"] = json!("cancelled"),
        "correct" => {
            let target = record(c, TRACK, integer(v, "target_id")?)?;
            if target["case_id"] != case["id"]
                || target["case_revision"] != case["revision"]
                || case["tracking_id"] != target["id"]
                || target["operation"] == "correct"
            {
                return Err(conflict(
                    "Only the latest uncorrected update on this order can be reversed",
                ));
            }
            if day < date(&target, "day")? {
                return Err(bad("The correction date must follow the original entry"));
            }
            if target["operation"] == "deliver" {
                prostheses::verify_delivery(c, integer(case, "patient_id")?, integer(case, "id")?)?;
            }
            if target["operation"] == "receive" {
                supplies::require_unmatched(c, integer(&target, "id")?)?;
            }
            event["target_id"] = target["id"].clone();
            for key in FIELDS {
                case[*key] = target["before"][*key].clone();
            }
        }
        _ => return Err(bad("Unknown lab action")),
    }
    Ok(())
}
pub(super) async fn track(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let op = text(&v, "operation")?;
    allowed(&v, op)?;
    let (fingerprint, replay) = signed_attempt(&tx, TRACK, &v)?;
    if let Some(previous) = replay {
        return Ok(Json(previous));
    }
    let id = integer(&v, "case_id")?;
    let pid = integer(&v, "patient_id")?;
    let mut case = on_patient(&tx, pid, "lab_cases", id)?;
    check_revision(&case, &v)?;
    if !case["slip_id"].is_i64() || case["slip_id"] != v["slip_id"] {
        return Err(conflict("Open the current detailed work order"));
    }
    let day = past_day(&v, "day")?;
    let mut event = json!({"case_id":id,"patient_id":pid,"slip_id":case["slip_id"],"laboratory_id":case["laboratory_id"],
      "case_revision":integer(&case,"revision")?+1,"day":day,"operation":op,"note":text(&v,"note")?,"before":snapshot(&case),
      "request_id":v["request_id"],"fingerprint":fingerprint});
    apply(&tx, &mut case, &v, &mut event, day)?;
    event["after"] = snapshot(&case);
    let ref_key = match op {
        "dispatch" | "return" => Some("shipment_id"),
        "receive" => Some("receipt_id"),
        "hold" | "approve" => Some("review_id"),
        _ => None,
    };
    // Link back from the projection after obtaining the new event ID.
    event["after"]
        .as_object_mut()
        .unwrap()
        .remove("tracking_id");
    if let Some(key) = ref_key {
        event["after"].as_object_mut().unwrap().remove(key);
    }
    let saved = create(&tx, TRACK, event)?;
    case["tracking_id"] = saved["id"].clone();
    if let Some(key) = ref_key {
        case[key] = saved["id"].clone();
    }
    let mut message = labs::event(text(&case, "status")?, text(&v, "note")?);
    message["tracking_id"] = saved["id"].clone();
    message["operation"] = json!(op);
    case["history"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid laboratory history"))?
        .push(message);
    case["revision"] = saved["case_revision"].clone();
    labs::validate(&tx, "lab_cases", &case, id)?;
    save(&tx, "lab_cases", id, &case)?;
    audit(&tx, &format!("lab_{op}"), "lab_cases", id)?;
    tx.commit()?;
    Ok(Json(saved))
}
