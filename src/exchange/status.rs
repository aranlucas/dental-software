//! Claim-level follow-up on the latest submitted claim. No online
//! endpoint and no mutation of claims, payments or clinical information.
use super::*;
use workflow::{on_patient, optional};
mod message;
mod reply;
pub(super) const KIND: &str = "status_inquiries";
const ACTIVITIES: &str = "claim_activities";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/inquiries.js",
            asset("text/javascript", include_str!("../../static/inquiries.js")),
        )
        .route(
            "/inquiries.css",
            asset("text/css", include_str!("../../static/inquiries.css")),
        )
        .route("/api/exchange/inquiries/preview", post(preview))
        .route("/api/exchange/inquiries/prepare", post(prepare))
        .route("/api/exchange/inquiries/{id}", get(content))
        .route("/api/exchange/inquiries/{id}/status", post(change))
        .route(
            "/api/exchange/inquiries/{id}/reply-preview",
            post(reply_preview),
        )
        .route("/api/exchange/inquiries/{id}/reply", post(receive))
}
fn selection(
    c: &Connection,
    v: &Value,
    now: Option<&Value>,
    exclude: Option<i64>,
) -> ApiResult<Value> {
    object(v, &["patient_id", "claim_id", "profile_id", "details"])?;
    let id = integer(v, "claim_id")?;
    let pid = integer(v, "patient_id")?;
    let cl = on_patient(c, pid, "claims", id)?;
    let medical = cl["plan_snapshot"]["is_medical"] == true;
    if cl["status"] != "submitted" {
        return Err(conflict(
            "Select a submitted claim with no recorded receipt.",
        ));
    }
    let all = list(c, KIND)?;
    if all.iter().any(|q| {
        q["claim_id"] == id
            && q["id"].as_i64() != exclude
            && matches!(q["status"].as_str(), Some("prepared" | "sent"))
    }) {
        return Err(conflict(
            "An inquiry is already open for this claim. Review it before preparing another.",
        ));
    }
    let (n, trace) = if let Some(q) = now {
        (integer(q, "control")?, text(q, "trace")?.to_owned())
    } else {
        let n = (all.len() + 1) as i64;
        if n > 999999999 {
            return Err(bad("No remaining status controls."));
        }
        (n, format!("ENAMEL-Q-{n:09}"))
    };
    let pp = list(c, PROFILE)?;
    let profile = latest(&pp, "plan_id", &cl["plan_id"])
        .ok_or_else(|| bad("Set up a test payer profile in Claim files."))?;
    let plan = record(c, "insurance_plans", integer(&cl, "plan_id")?)?;
    if (profile["format"] == "837P") != medical
        || profile["id"] != v["profile_id"]
        || (plan["is_medical"] == true) != medical
        || ["carrier", "plan_name"]
            .iter()
            .any(|k| profile[*k] != cl["plan_snapshot"][*k] || profile[*k] != plan[*k])
    {
        return Err(conflict(
            "The payer profile or plan has changed. Review the original submission.",
        ));
    }
    if medical {
        let original = professional::recorded(c, &cl)?;
        if ["payer_id", "billing_npi", "organization"]
            .iter()
            .any(|key| original["values"][*key] != profile["values"][*key])
            || reserved(c, id)?
        {
            return Err(conflict(
                "Confirm the original payer and billing provider and resolve any prepared correction first.",
            ));
        }
    }
    let pt = record(c, "patients", pid)?;
    let cov = &cl["enrollment_snapshot"];
    let current = on_patient(c, pid, "enrollments", integer(&cl, "enrollment_id")?)?;
    if [
        "relationship",
        "subscriber_id",
        "subscriber_name",
        "plan_id",
        "priority",
    ]
    .iter()
    .any(|k| current[*k] != cov[*k])
    {
        return Err(conflict(
            "Subscriber information has changed. Confirm the claim details manually.",
        ));
    }
    let dob = date(&pt, "dob")?;
    let service = workflow::past_day(&cl, "service_date")?;
    if dob > service {
        return Err(bad("Check patient birth date and date of service."));
    }
    let details = &v["details"];
    object(
        details,
        &[
            "given",
            "family",
            "subscriber_given",
            "subscriber_family",
            "sex",
            "payer_control",
        ],
    )?;
    validation::checked(text(cov, "subscriber_id")?, "member", 80)?;
    validation::checked(text(&plan, "carrier")?, "carrier", 60)?;
    for (k, len) in [
        ("given", 35),
        ("family", 60),
        ("subscriber_given", 35),
        ("subscriber_family", 60),
    ] {
        if k.starts_with("subscriber_") && cov["relationship"] == "self" {
            if details.get(k).is_some() {
                return Err(bad("Use one name for a subscriber who is the patient."));
            }
            continue;
        }
        validation::checked(details[k].as_str().unwrap_or(""), k, len)?;
    }
    choice(details, "sex", &["M", "F", "U"])?;
    if !optional(details, "payer_control")?.is_empty() {
        validation::checked(text(details, "payer_control")?, "payer control", 50)?;
    }
    let mut lines = vec![];
    for l in cl["lines"]
        .as_array()
        .ok_or_else(|| bad("Review the original claim."))?
    {
        let entry = cl["export_codes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|x| x["procedure_id"] == l["procedure_id"]);
        let code = entry.map_or(&l["code"], |x| &x["code"]);
        let mut line =
            json!({"code":code,"fee_cents":l["fee_cents"],"procedure_id":l["procedure_id"]});
        if medical {
            let v = entry.ok_or_else(|| bad("Check the professional billing codes."))?;
            line["professional"] = json!({"units":v["units"],"modifiers":v["modifiers"]});
        }
        lines.push(line);
    }
    let p = &profile["values"];
    let prior = list(c, ACTIVITIES)?;
    let last = latest(&prior, "claim_id", &cl["id"]);
    let mut q = json!({"patient_id":pid,"claim_id":id,"exchange_file_id":cl["exchange_file_id"],"fee_cents":cl["total_cents"],"service_date":service,"carrier":plan["carrier"],
        "name":pt["name"],"dob":dob,"member":cov["subscriber_id"],"relationship":cov["relationship"],"subscriber_name":cov["subscriber_name"],
        "route":{"payer_id":p["payer_id"],"organization":p["organization"],"billing_npi":p["billing_npi"],"sender":p["sender"],"receiver":p["receiver"]},
        "profile_id":profile["id"],"details":details,"lines":lines,"prior_id":last.map(|x|&x["id"]),"trace":trace,"open_issue":last.map(|x|&x["open_issue"]),"follow_up":last.map(|x|&x["follow_up"])});
    if medical {
        q["format"] = json!("837P");
    }
    if let Some(stored) = now {
        q["date"] = stored["date"].clone();
        q["time"] = stored["time"].clone();
        q["control"] = json!(n);
    } else {
        stamp(&mut q, n)
    }
    Ok(q)
}
fn digest(q: &Value, data: &str) -> String {
    sha256_hex(&json!([q, data]).to_string())
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let q = selection(&c, &v, None, None)?;
    let data = message::encode(&q)?;
    Ok(Json(
        json!({"request":q,"data":data,"digest":digest(&q,&data)}),
    ))
}
async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "selection",
            "digest",
            "date",
            "time",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, KIND, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let mut q = selection(&tx, &v["selection"], None, None)?;
    verify_stamp(&mut q, &v)?;
    let data = message::encode(&q)?;
    if digest(&q, &data) != v["digest"] {
        return Err(conflict(
            "The control, claim or reviewed details changed. Preview again.",
        ));
    }
    let saved = create(
        &tx,
        KIND,
        json!({"patient_id":q["patient_id"],"claim_id":q["claim_id"],"selection":v["selection"],"request":q,"status":"prepared","events":[],
    "request_id":v["request_id"],"fingerprint":fingerprint,"digest":v["digest"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
fn verified(q: &Value) -> ApiResult<String> {
    let data = message::encode(&q["request"])?;
    if q["digest"] != digest(&q["request"], &data) {
        return Err(conflict("The request differs from its original preview."));
    }
    Ok(data)
}
async fn content(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let item = record(&c, KIND, id)?;
    Ok(Json(json!({"data":verified(&item)?})))
}
fn follow(
    c: &Connection,
    q: &Value,
    prior: &Value,
    kind: &str,
    due: NaiveDate,
    note: &str,
    reference: &str,
) -> ApiResult<Value> {
    let mut issue = prior["open_issue"].clone();
    if matches!(kind, "denial" | "more information" | "rejected") {
        if let Some(existing) = issue.as_str()
            && !matches!(existing, "resubmitted" | "more information")
            && kind != existing
        {
            return Err(conflict(
                "An active issue needs separate review. Keep its current category.",
            ));
        }
        issue = json!(kind);
    }
    create(
        c,
        ACTIVITIES,
        json!({"claim_id":q["claim_id"],"patient_id":q["patient_id"],"prior_id":prior["id"],"open_issue":issue,"kind":kind,
        "follow_up":due,"reference":reference,"note":note,"status_inquiry_id":q["id"],"claim_status":"submitted","attachments":[]}),
    )
}
fn activity(c: &Connection, q: &Value) -> ApiResult<Value> {
    let rows = list(c, ACTIVITIES)?;
    Ok(latest(&rows, "claim_id", &q["claim_id"])
        .cloned()
        .unwrap_or(Value::Null))
}
async fn change(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    if v["confirm"] != true {
        return Err(bad("Confirm the status change."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut q = on_patient(&tx, integer(&v, "patient_id")?, KIND, id)?;
    check_revision(&q, &v)?;
    let target = text(&v, "target")?;
    let note = text(&v, "note")?;
    let mut event = json!({"status":target,"note":note});
    let mut fields = vec!["patient_id", "revision", "target", "note", "confirm"];
    match (text(&q, "status")?, target) {
        ("prepared", "retired") | ("sent", "closed") => {}
        ("prepared", "sent") => {
            fields.push("follow_up");
            let request = &q["request"];
            let check = selection(&tx, &q["selection"], Some(request), Some(id))?;
            if check != *request {
                return Err(conflict(
                    "The patient, payer, claim or follow-up changed. Retire and replace this inquiry.",
                ));
            }
            verified(&q)?;
            let due = revenue::validate_dates(&v, "follow_up")?;
            let prior = activity(&tx, &q)?;
            let item = follow(
                &tx,
                &q,
                &prior,
                "inquiry",
                due,
                &format!("Test 276 handoff · {note}"),
                text(request, "trace")?,
            )?;
            q["sent_on"] = json!(Local::now().date_naive());
            q["follow_up"] = json!(due);
            event["activity_id"] = item["id"].clone();
            event["follow_up"] = q["follow_up"].clone();
        }
        _ => return Err(conflict("Review the latest request status.")),
    }
    object(&v, &fields)?;
    transition(&tx, KIND, &mut q, event)?;
    tx.commit()?;
    Ok(Json(q))
}
fn outcome(c: &Connection, q: &Value, v: &Value) -> ApiResult<Value> {
    check_revision(q, v)?;
    if !matches!(text(q, "status")?, "sent" | "closed") {
        return Err(conflict("Choose a sent inquiry without a stored response."));
    }
    verified(q)?;
    let request = &q["request"];
    let raw = v["content"]
        .as_str()
        .ok_or_else(|| bad("Choose a fictional 277 response."))?;
    let mut result = reply::parse(request, text(q, "sent_on")?, raw)?;
    let claim = on_patient(
        c,
        integer(q, "patient_id")?,
        "claims",
        integer(q, "claim_id")?,
    )?;
    let prior = activity(c, q)?;
    let historical = q["status"] == "closed"
        || claim["status"] != "submitted"
        || claim["exchange_file_id"] != request["exchange_file_id"];
    result["historical"] = json!(historical);
    result["claim_status"] = claim["status"].clone();
    result["prior_id"] = prior["id"].clone();
    result["open_issue"] = prior["open_issue"].clone();
    result["prior_due"] = prior["follow_up"].clone();
    let mut choices = BTreeSet::new();
    if !historical {
        choices.insert("note");
        for entry in result["states"].as_array().into_iter().flatten() {
            let k = match entry["status"].as_str() {
                Some("denied") => "denial",
                Some("rejected") => "rejected",
                Some(
                    "information requested"
                    | "pending provider information"
                    | "pending patient information",
                ) => "more information",
                _ => continue,
            };
            if prior["open_issue"]
                .as_str()
                .is_none_or(|s| s == k || matches!(s, "more information" | "resubmitted"))
            {
                choices.insert(k);
            }
        }
    }
    result["choices"] = json!(choices);
    Ok(result)
}
async fn reply_preview(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision", "content"])?;
    let c = lock(&db)?;
    let q = on_patient(&c, integer(&v, "patient_id")?, KIND, id)?;
    let result = outcome(&c, &q, &v)?;
    Ok(Json(
        json!({"digest":sha256_hex(&result.to_string()),"result":result}),
    ))
}
async fn receive(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    if v["confirm"] != true {
        return Err(bad("Confirm the matched status and next steps."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut q = on_patient(&tx, integer(&v, "patient_id")?, KIND, id)?;
    let response = outcome(&tx, &q, &v)?;
    if v["digest"] != sha256_hex(&response.to_string()) {
        return Err(conflict(
            "The claim, response or follow-up changed. Review it again.",
        ));
    }
    let mut fields = vec![
        "patient_id",
        "revision",
        "content",
        "digest",
        "confirm",
        "note",
    ];
    let note = text(&v, "note")?;
    let mut event = json!({"status":"answered","note":note,"historical":response["historical"]});
    if response["historical"] == false {
        fields.extend(["kind", "follow_up"]);
        let kind = text(&v, "kind")?;
        if !response["choices"]
            .as_array()
            .is_some_and(|a| a.contains(&v["kind"]))
        {
            return Err(bad("Choose a supported follow-up for this response."));
        }
        let due = revenue::validate_dates(&v, "follow_up")?;
        let prior = activity(&tx, &q)?;
        let labels = response["states"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| {
                format!(
                    "{} {} · {}",
                    x["category"].as_str().unwrap_or(""),
                    x["code"].as_str().unwrap_or(""),
                    x["status"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let reference = response["payer_control"]
            .as_str()
            .unwrap_or(text(&q["request"], "trace")?);
        let item = follow(
            &tx,
            &q,
            &prior,
            kind,
            due,
            &format!("277 · {labels} · {note}"),
            reference,
        )?;
        event["activity_id"] = item["id"].clone();
        event["follow_up"] = json!(due);
        event["kind"] = json!(kind);
        q["follow_up"] = json!(due);
    }
    object(&v, &fields)?;
    q["reply"] = response;
    transition(&tx, KIND, &mut q, event)?;
    tx.commit()?;
    Ok(Json(q))
}
