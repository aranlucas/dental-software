//! A pricing-only 835 is evidence for one proposed treatment estimate.
//! Keep it entirely separate from receipts, remittance posting and write-offs.
use super::*;
use workflow::{on_patient, optional};
const KIND: &str = "estimate_pricing";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/pricing.js",
            asset("text/javascript", include_str!("../../static/pricing.js")),
        )
        .route("/api/predet/{id}/pricing-preview", post(preview))
        .route("/api/predet/{id}/pricing", post(apply))
}

fn proposed(line: &Line, service: &Value, code: &Value) -> ApiResult<Value> {
    let pid = integer(service, "procedure_id")?;
    if code["procedure_id"] != pid
        || code["code"] != line.code
        || service["fee_cents"] != line.fee_cents
        || line.control != format!("ENAMEL-EST-{pid}")
    {
        return Err(bad(
            "Check the line control, dental code and fee against each proposed service.",
        ));
    }
    let mut benefit = 0;
    let mut exclusion = 0;
    let mut reasons = vec![];
    for a in &line.adjustments {
        if a.amount_cents == 0 {
            return Err(bad(
                "Zero adjustments require manual review. Omit an absent future benefit.",
            ));
        }
        match (a.group.as_str(), a.reason.as_str()) {
            ("OA", "101") => benefit += a.amount_cents,
            ("PR", "1" | "2" | "3") | ("CO", "45") => {}
            ("PR", "96" | "204") => exclusion += a.amount_cents,
            _ => {
                return Err(bad(
                    "An unfamiliar pricing adjustment needs a manual response.",
                ));
            }
        }
        reasons.push(format!("{} {}", a.group, a.reason));
    }
    let excluded = exclusion > 0;
    if excluded && exclusion != line.fee_cents {
        return Err(bad("Partially excluded services need manual review."));
    }
    let message = format!("Test 835 · {}", reasons.join(", "));
    Ok(
        json!({"procedure_id":pid,"benefit_cents":benefit,"deductible_cents":line.deductible_cents,"reduction_cents":line.contractual_cents,
     "decision":if excluded{"excluded"}else{"covered"},"message":message}),
    )
}
fn match_file(f: &Value, r: &Value, a: &Advice) -> ApiResult<Vec<Value>> {
    let item = &f["items"][0];
    let v = &item["values"];
    let p = &item["source"]["packet"];
    let profile = &f["profile"]["values"];
    let q = &a.claims[0];
    let subscriber = format!(
        "{} {}",
        text(v, "subscriber_given")?,
        text(v, "subscriber_family")?
    );
    let patient = if p["relationship"] == "self" {
        subscriber.clone()
    } else {
        format!("{} {}", text(v, "given")?, text(v, "family")?)
    };
    if !equal(&a.payee, text(profile, "organization")?)
        || !equal(&a.carrier, text(p, "carrier")?)
        || (!a.payee_npi.is_empty() && profile["billing_npi"] != a.payee_npi)
        || (!a.payer_id.is_empty() && profile["payer_id"] != a.payer_id)
        || !equal(&patient, &q.patient)
        || (!q.subscriber.is_empty() && !equal(&subscriber, &q.subscriber))
        || p["subscriber_id"] != q.member_id
        || q.control != format!("ENAMEL-EST-{}", r["id"])
        || p["total_cents"] != q.fee_cents
        || p["lines"] != r["lines"]
    {
        return Err(bad(
            "Payer, payee, patient, member, request control or charges do not match the recorded file.",
        ));
    }
    let lines = r["lines"]
        .as_array()
        .ok_or_else(|| bad("Review the proposed services."))?;
    let codes = v["codes"]
        .as_array()
        .ok_or_else(|| bad("Review the proposed codes."))?;
    if q.lines.len() != lines.len() || codes.len() != lines.len() {
        return Err(bad("The reply must cover every service once."));
    }
    lines
        .iter()
        .map(|service| {
            let id = &service["procedure_id"];
            let l = q
                .lines
                .iter()
                .find(|l| l.control == format!("ENAMEL-EST-{id}"))
                .ok_or_else(|| bad("Every service needs its original line control."))?;
            let code = codes
                .iter()
                .find(|c| c["procedure_id"] == *id)
                .ok_or_else(|| bad("Review the original file."))?;
            proposed(l, service, code)
        })
        .collect()
}

fn review(c: &Connection, id: i64, v: &Value) -> ApiResult<(Value, Value)> {
    let pid = integer(v, "patient_id")?;
    let r = on_patient(c, pid, predet::REQUEST, id)?;
    check_revision(&r, v)?;
    let f = on_patient(c, pid, "estimate_files", integer(v, "file_id")?)?;
    if !matches!(text(&r, "status")?, "sent" | "information")
        || f["estimate_id"] != id
        || f["status"] != "recorded"
        || !r["events"].as_array().is_some_and(|events| {
            events
                .iter()
                .any(|e| e["estimate_file_id"] == f["id"] && e["status"] == "sent")
        })
    {
        return Err(conflict(
            "Choose a sent estimate with a recorded file and no previous quote.",
        ));
    }
    predet::current_coverage(c, &r)?;
    let raw = v["content"]
        .as_str()
        .ok_or_else(|| bad("Choose a fictional pricing response."))?;
    let a = parser::pricing(raw)?;
    let digest = sha256_hex(raw.trim());
    for previous in list(c, KIND)? {
        if previous["digest"] == digest
            || (equal(text(&previous, "carrier")?, &a.carrier)
                && equal(text(&previous, "reference")?, &a.reference))
        {
            return Err(conflict(
                "This pricing file or payer trace is already recorded.",
            ));
        }
    }
    let lines = match_file(&f, &r, &a)?;
    let alt = optional(v, "reference")?;
    let g3 = &a.claims[0].estimate_reference;
    if !alt.is_empty() && !g3.is_empty() && g3 != alt {
        return Err(bad(
            "The reference conflicts with the 835 benefit reference.",
        ));
    }
    if g3.is_empty() && alt.is_empty() {
        return Err(bad(
            "No G3 reference found. Enter the separate payer benefit reference.",
        ));
    }
    let estimate = predet::response(
        &r,
        &json!({"lines":lines,"reference":if g3.is_empty(){alt}else{g3.as_str()},
        "received_on":v["received_on"],"effective":v["effective"],"expires":v["expires"]}),
    )?;
    if a.received_on.as_str() < text(&r, "sent_on")?
        || a.received_on.as_str() > text(&estimate, "received_on")?
    {
        return Err(bad(
            "The 835 date must fall between the handoff and receipt dates.",
        ));
    }
    let out = json!({"patient_id":pid,"estimate_id":id,"file_id":f["id"],"request_revision":r["revision"],
            "reference":a.reference,"carrier":a.carrier,"advice":a,"estimate":estimate,"digest":digest,"note":text(v,"note")?});
    Ok((r, out))
}
const FIELDS: &[&str] = &[
    "patient_id",
    "file_id",
    "revision",
    "received_on",
    "effective",
    "expires",
    "reference",
    "content",
    "note",
];
async fn preview(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, FIELDS)?;
    let c = lock(&db)?;
    let (_, result) = review(&c, id, &v)?;
    Ok(Json(
        json!({"digest":sha256_hex(&result.to_string()),"result":result}),
    ))
}
async fn apply(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut fields = FIELDS.to_vec();
    fields.extend(["digest", "request_id", "confirm"]);
    object(&v, &fields)?;
    v["estimate_id"] = json!(id);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, KIND, &v)?;
    if let Some(item) = replay {
        return Ok(Json(item));
    }
    let (mut r, mut out) = review(&tx, id, &v)?;
    if v["digest"] != sha256_hex(&out.to_string()) {
        return Err(conflict(
            "The pricing preview changed. Review the estimate again.",
        ));
    }
    out["fingerprint"] = json!(fingerprint);
    out["request_id"] = v["request_id"].clone();
    let saved = create(&tx, KIND, out)?;
    r["estimate"] = saved["estimate"].clone();
    r["follow_up"] = Value::Null;
    let event = json!({"status":"quoted","estimate":r["estimate"],"note":saved["note"],"attachments":[],"pricing_id":saved["id"],"estimate_file_id":saved["file_id"]});
    transition(&tx, predet::REQUEST, &mut r, event)?;
    tx.commit()?;
    Ok(Json(saved))
}
