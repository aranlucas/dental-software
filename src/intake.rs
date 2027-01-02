//! Patient-submitted details stay separate from accepted chart records.
//! Pass scope controls disclosure. Contact and clinical reviews are separate.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, on_patient, optional, transition};
pub(super) const RECORDS: &[&str] = &["contact_intakes", "health_intakes", "intake_mappings"];
const FIELDS: &[&str] = &[
    "preferred_name",
    "phone",
    "mobile_phone",
    "email",
    "address",
    "address2",
    "city",
    "region",
    "postal_code",
    "language",
    "contact_preference",
    "recall_preference",
    "consent_text",
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/intake-fields.js",
            asset(
                "text/javascript",
                include_str!("../static/intake-fields.js"),
            ),
        )
        .route(
            "/intake.js",
            asset("text/javascript", include_str!("../static/intake.js")),
        )
        .route(
            "/intake.css",
            asset("text/css", include_str!("../static/intake.css")),
        )
        .route("/api/intake/contacts/{id}/review", post(review_contact))
        .route("/api/care/intake/{id}/review", post(review_health))
}
fn snapshot(p: &Value) -> Value {
    let mut value = json!({});
    for key in FIELDS {
        value[*key] = p.get(*key).cloned().unwrap_or_else(|| {
            if *key == "consent_text" {
                json!("unknown")
            } else {
                json!("")
            }
        });
    }
    value
}
fn pending(c: &Connection, pid: i64, kind: &str) -> ApiResult<bool> {
    Ok(list(c, kind)?
        .iter()
        .any(|e| e["patient_id"] == pid && e["status"] == "pending"))
}
pub(super) fn release(c: &Connection, p: &Value, v: &Value, role: &str) -> ApiResult<Value> {
    let pid = integer(p, "id")?;
    let flag = |key| match v.get(key) {
        Some(Value::Bool(b)) => Ok(*b),
        None => Ok(false),
        _ => Err(bad("Choose which intake sections to share")),
    };
    let contact = flag("contact_review")?;
    let health = flag("collect_health")?;
    if health && !matches!(role, "admin" | "clinician") {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Clinical access is required to request health history".into(),
        ));
    }
    if contact && pending(c, pid, "contact_intakes")? {
        return Err(conflict(
            "Review the pending contact update before requesting another",
        ));
    }
    if health && pending(c, pid, "health_intakes")? {
        return Err(conflict(
            "Review the pending health update before requesting another",
        ));
    }
    Ok(json!({"contact":contact.then(||snapshot(p)),"health":health}))
}
pub(super) fn view(scope: &Value, p: &Value) -> Value {
    let stale = scope["contact"].is_object() && scope["contact"] != snapshot(p);
    json!({"contact":if stale{Value::Null}else{scope["contact"].clone()},"outdated":stale,
        "health":scope["health"]==true,"contact_sent":scope["contact_sent"]==true,"health_sent":scope["health_sent"]==true})
}
pub(crate) fn signer(v: &Value) -> ApiResult<Value> {
    let name = text(v, "signer")?;
    let role = text(v, "signer_role")?;
    let relationship = optional(v, "relationship")?;
    if v["attest"] != true
        || name.len() > 160
        || relationship.len() > 160
        || name.chars().any(char::is_control)
        || !matches!(role, "patient" | "representative")
        || (role == "representative") == relationship.is_empty()
    {
        return Err(bad(
            "Sign as the patient or name the representative's relationship and confirm the submission",
        ));
    }
    Ok(json!({"name":name,"role":role,"relationship":relationship}))
}
fn update_patient(c: &Connection, p: &mut Value, pid: i64) -> ApiResult<()> {
    defaults("patients", p);
    validate(c, "patients", p, pid)?;
    save(c, "patients", pid, p)?;
    audit(c, "contact_update", "patients", pid)
}
pub(super) fn receive(c: &Connection, p: &Value, scope: &mut Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &[
            "action",
            "values",
            "attest",
            "signer",
            "signer_role",
            "relationship",
        ],
    )?;
    let signed = signer(v)?;
    collect(c, p, scope, v, &signed, &Value::Null)
}
pub(super) fn collect(
    c: &Connection,
    p: &Value,
    scope: &mut Value,
    v: &Value,
    signed: &Value,
    source: &Value,
) -> ApiResult<()> {
    let pid = integer(p, "id")?;
    let fields = &v["values"];
    match text(v, "action")? {
        "contact_review" => {
            if !scope["contact"].is_object()
                || scope["contact"] != snapshot(p)
                || pending(c, pid, "contact_intakes")?
            {
                return Err(conflict(
                    "Contact review is unavailable. Ask the front desk for a new pass.",
                ));
            }
            object(fields, FIELDS)?;
            let mut changes = json!({});
            let mut proposed = p.clone();
            for (key, value) in fields.as_object().unwrap() {
                let s = value
                    .as_str()
                    .ok_or_else(|| bad("Use text values for contact fields"))?
                    .trim();
                if s.chars().any(char::is_control)
                    || s.len() > 500
                    || key.contains("phone") && s.len() > 100
                    || key == "email"
                        && !s.is_empty()
                        && (!s.contains('@') || s.contains(char::is_whitespace))
                {
                    return Err(bad("Check the email, telephone and address fields"));
                }
                if scope["contact"][key] != s {
                    proposed[key] = json!(s);
                    changes[key] = json!(s);
                }
            }
            defaults("patients", &mut proposed);
            validate(c, "patients", &proposed, pid)?;
            // A withdrawal takes effect before any later outreach. Permission
            // grants always require a separate affirmative staff review.
            let opted_out = changes["consent_text"] == "no";
            if opted_out {
                let mut p = p.clone();
                p["consent_text"] = json!("no");
                update_patient(c, &mut p, pid)?;
            }
            let count = changes.as_object().unwrap().len();
            let status = if count == 0 {
                "confirmed"
            } else if count == 1 && opted_out {
                "applied"
            } else {
                "pending"
            };
            create(
                c,
                "contact_intakes",
                json!({"patient_id":pid,"before":scope["contact"],"changes":changes,"opted_out":opted_out,"signer":signed,"source":source,"status":status,"events":[]}),
            )?;
            scope["contact"] = Value::Null;
            scope["contact_sent"] = json!(true);
        }
        "health_intake" => {
            if scope["health"] != true || pending(c, pid, "health_intakes")? {
                return Err(conflict(
                    "Health history is unavailable. Ask the clinical team for assistance.",
                ));
            }
            object(
                fields,
                &["conditions", "medications", "allergies", "concerns"],
            )?;
            let report = json!({"conditions":text(fields,"conditions")?,"medications":text(fields,"medications")?,
                "allergies":text(fields,"allergies")?,"concerns":optional(fields,"concerns")?});
            create(
                c,
                "health_intakes",
                json!({"patient_id":pid,"report":report,"signer":signed,"source":source,"status":"pending","events":[]}),
            )?;
            scope["health"] = json!(false);
            scope["health_sent"] = json!(true);
        }
        _ => return Err(bad("Choose a contact or health update")),
    }
    Ok(())
}
fn request(c: &Connection, kind: &str, id: i64, v: &Value) -> ApiResult<Value> {
    let row = on_patient(c, integer(v, "patient_id")?, kind, id)?;
    if row["status"] != "pending" {
        return Err(conflict("This submission has already been reviewed"));
    }
    check_revision(&row, v)?;
    if v["attest"] != true {
        return Err(bad("Confirm the review first"));
    }
    Ok(row)
}
async fn review_contact(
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
            "fields",
            "expected",
            "resolve_conflicts",
            "reason",
            "attest",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut row = request(&tx, "contact_intakes", id, &v)?;
    let mut patient = record(&tx, "patients", pid)?;
    let before = snapshot(&patient);
    if v["expected"] != before {
        return Err(conflict(
            "Contact information changed. Refresh and review the updated values.",
        ));
    }
    let keys = v["fields"]
        .as_array()
        .ok_or_else(|| bad("Choose the fields to apply"))?;
    let mut names = BTreeSet::new();
    let mut applied = json!({});
    let mut skipped = 0;
    for key in keys {
        let key = key
            .as_str()
            .filter(|k| FIELDS.contains(k) && row["changes"].get(k).is_some() && names.insert(*k))
            .ok_or_else(|| bad("Choose each proposed contact change only once"))?;
        if key == "consent_text" && row["opted_out"] == true {
            return Err(bad("Withdrawal was already recorded"));
        }
        if before[key] != row["before"][key] && v["resolve_conflicts"] != true {
            return Err(conflict("Review contact values changed since submission"));
        }
        patient[key] = row["changes"][key].clone();
        applied[key] = patient[key].clone();
    }
    for key in row["changes"].as_object().unwrap().keys() {
        if !(names.contains(key.as_str()) || (key == "consent_text" && row["opted_out"] == true)) {
            skipped += 1
        }
    }
    let reason = if skipped == 0 {
        optional(&v, "reason")?
    } else {
        text(&v, "reason")?
    };
    if !names.is_empty() {
        answers::check_source(&tx, &row)?;
        update_patient(&tx, &mut patient, pid)?
    }
    let status = if skipped == 0 {
        "applied"
    } else if names.is_empty() && row["opted_out"] != true {
        "declined"
    } else {
        "partial"
    };
    transition(
        &tx,
        "contact_intakes",
        &mut row,
        json!({"status":status,"note":reason,"before":before,"applied":applied,"after":snapshot(&patient)}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
async fn review_health(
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
            "attest",
            "status",
            "reason",
            "health_review_id",
            "conditions",
            "allergies",
            "medications",
            "notes",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut row = request(&tx, "health_intakes", id, &v)?;
    let reason = text(&v, "reason")?;
    let review = match text(&v, "status")? {
        "reviewed" => {
            answers::check_source(&tx, &row)?;
            let mut content = v.clone();
            content["reviewed_on"] = json!(Local::now().date_naive());
            let item = care::add_review(&tx, &content, Some(id))?;
            item["id"].clone()
        }
        "declined" => Value::Null,
        _ => return Err(bad("Choose whether to record a new health review")),
    };
    row["health_review_id"] = review.clone();
    transition(
        &tx,
        "health_intakes",
        &mut row,
        json!({"status":text(&v,"status")?,"note":reason,"health_review_id":review}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
