//! A portal post happens in the same transaction as its delivery event.
//! Other approved channels produce a local worksheet only. Recording an
//! external outcome is a separate operation and never sends a message.
use super::*;
use plans::{Audience, DRAFT, RUN, selected};
pub(super) const DOWNLOAD: &str = "campaign_downloads";
pub(crate) const EVENT: &str = "campaign_deliveries";
pub(super) const BATCH: &str = "campaign_actions";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/campaign-delivery.js",
            asset(
                "text/javascript",
                include_str!("../../static/campaign-delivery.js"),
            ),
        )
        .route("/api/campaigns/review", post(review))
        .route("/api/campaigns/dispatch", post(dispatch))
        .route("/api/campaigns/worksheet", post(worksheet))
        .route("/api/campaigns/outcome", post(outcome))
}

fn candidates(c: &Connection, id: i64) -> ApiResult<Value> {
    let run = record(c, RUN, id)?;
    let draft = record(c, DRAFT, integer(&run, "draft_id")?)?;
    let audience = Audience::load(c, &draft)?;
    let past = list(c, EVENT)?
        .into_iter()
        .filter(|e| e["run_id"] == id)
        .map(|e| Ok((integer(&e, "patient_id")?, e)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let mut rows = vec![];
    let now = Utc::now().timestamp();
    let open = now >= integer(&run, "opens")?;
    let expired = now >= integer(&run, "expires")?;
    let mut remaining = 0;
    for key in run["approved"].as_array().into_iter().flatten() {
        let pid = integer(key, "patient_id")?;
        let mut row = json!({"patient_id":pid,"name":audience.book.patients.get(&pid).map(|p|&p["name"]),"channel":key["channel"]});
        if let Some(event) = past.get(&pid) {
            row["stage"] = event["stage"].clone();
            row["event_id"] = event["id"].clone();
            row["batch_id"] = event["batch_id"].clone();
            row["at"] = event["at"].clone();
            row["note"] = event["note"].clone();
            row["message_id"] = event["message_id"].clone();
            row["reference"] = event["reference"].clone();
        } else if expired {
            row["stage"] = json!("expired")
        } else {
            remaining += 1;
            if !open {
                row["stage"] = json!("scheduled")
            } else {
                match audience.check(pid) {
                    Ok(current)
                        if current["digest"] == key["digest"]
                            && current["channel"] == key["channel"] =>
                    {
                        row = current;
                        row["stage"] = json!("ready");
                    }
                    result => {
                        row["stage"] = json!("held");
                        row["hold"] = json!(result.err().map(|e| e.1).unwrap_or_else(|| {
                            "Channel, details, message or permission changed since approval."
                                .to_owned()
                        }));
                    }
                }
            }
        }
        rows.push(row);
    }
    let digest = sha256_hex(&json!([id, rows]).to_string());
    Ok(json!({"run_id":id,"digest":digest,"rows":rows,"remaining":remaining}))
}
async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["run_id"])?;
    let c = lock(&db)?;
    let id = integer(&v, "run_id")?;
    let report = candidates(&c, id)?;
    audit(&c, "campaign_review", RUN, id)?;
    Ok(Json(report))
}
fn reference() -> ApiResult<String> {
    Ok(format!(
        "C-{}",
        portal::secret()?[..18].to_ascii_uppercase()
    ))
}

async fn dispatch(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "run_id",
            "action",
            "selected",
            "digest",
            "note",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, retry) = signed_attempt(&tx, BATCH, &v)?;
    if let Some(r) = retry {
        return Ok(Json(r));
    }
    let id = integer(&v, "run_id")?;
    let preview = candidates(&tx, id)?;
    if v["digest"] != preview["digest"] {
        return Err(conflict(
            "Delivery details changed. Review this campaign again.",
        ));
    }
    let mut chosen = selected(&v["selected"])?;
    let stage = match text(&v, "action")? {
        "post" => "posted",
        "handoff" => "exported",
        "skip" => "skipped",
        "cancel" => "cancelled",
        _ => return Err(bad("Choose a delivery action.")),
    };
    if chosen.is_empty() || (chosen.len() > 100 && stage != "cancelled") {
        return Err(bad("Select 1–100 recipients or cancel the remaining rows."));
    }
    if stage == "cancelled" && preview["remaining"] != chosen.len() {
        return Err(conflict(
            "Review all remaining recipients before cancelling.",
        ));
    }
    let item = create(
        &tx,
        BATCH,
        json!({"run_id":id,"action":v["action"],"selected":chosen,"note":text(&v,"note")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    for row in preview["rows"].as_array().into_iter().flatten() {
        let pid = integer(row, "patient_id")?;
        if !chosen.remove(&pid) {
            continue;
        }
        let mut event = json!({"patient_id":pid,"run_id":id,"batch_id":item["id"],"stage":stage,"note":item["note"],"channel":row["channel"],"at":Utc::now().timestamp()});
        match stage {
            "posted" if row["stage"] == "ready" && row["channel"] == "portal" => {
                let sent = mailbox::send(
                    &tx,
                    pid,
                    &json!({"patient_id":pid,"subject":row["subject"],"body":row["body"],"publish":true}),
                    false,
                )?;
                event["message_id"] = sent["id"].clone();
            }
            "exported"
                if row["stage"] == "ready"
                    && matches!(row["channel"].as_str(), Some("text" | "email")) =>
            {
                event["reference"] = json!(reference()?);
                event["digest"] = row["digest"].clone();
            }
            "cancelled" | "skipped"
                if matches!(row["stage"].as_str(), Some("ready" | "held" | "scheduled")) => {}
            _ => {
                return Err(conflict(
                    "One or more recipients cannot take this delivery action.",
                ));
            }
        }
        create(&tx, EVENT, event)?;
    }
    if !chosen.is_empty() {
        return Err(conflict("Select only reviewed campaign recipients."));
    }
    tx.commit()?;
    Ok(Json(item))
}

async fn worksheet(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["batch_id", "run_id", "confirm"])?;
    let mut conn = lock(&db)?;
    let tx = conn.transaction()?;
    let c = &tx;
    let id = integer(&v, "run_id")?;
    let batch = integer(&v, "batch_id")?;
    let run = record(c, RUN, id)?;
    let action = record(c, BATCH, batch)?;
    if action["run_id"] != id
        || action["action"] != "handoff"
        || v["confirm"] != true
        || Utc::now().timestamp() >= integer(&run, "expires")?
    {
        return Err(conflict("Choose a current approved campaign worksheet."));
    }
    let draft = record(c, DRAFT, integer(&run, "draft_id")?)?;
    let mut audience = Audience::load(c, &draft)?;
    let events = list(c, EVENT)?
        .into_iter()
        .filter(|e| e["run_id"] == id)
        .map(|e| Ok((integer(&e, "patient_id")?, e)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let mut rows = vec![];
    let mut withheld = 0;
    for (pid, event) in events {
        if event["batch_id"] != batch || event["stage"] != "exported" {
            continue;
        }
        // The handoff itself started this patient's cooldown.
        audience.prior.remove(&pid);
        match audience.check(pid) {
            Ok(r) if r["digest"] == event["digest"] => {
                rows.push(json!({"reference":event["reference"],"channel":r["channel"],"destination":r["destination"],"subject":if r["channel"]=="text"{Value::Null}else{r["subject"].clone()},"body":r["body"]}));
            }
            _ => withheld += 1,
        }
    }
    if rows.is_empty() {
        return Err(conflict("No current rows remain for this worksheet."));
    }
    let refs = rows.iter().map(|r| &r["reference"]).collect::<Vec<_>>();
    create(
        c,
        DOWNLOAD,
        json!({"batch_id":batch,"run_id":id,"references":refs,"withheld":withheld}),
    )?;
    audit(c, "campaign_worksheet", BATCH, batch)?;
    tx.commit()?;
    Ok(Json(
        json!({"batch_id":batch,"rows":rows,"withheld":withheld}),
    ))
}

async fn outcome(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["run_id", "results", "note", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, retry) = signed_attempt(&tx, BATCH, &v)?;
    if let Some(r) = retry {
        return Ok(Json(r));
    }
    let id = integer(&v, "run_id")?;
    let _ = record(&tx, RUN, id)?;
    let results = v["results"]
        .as_array()
        .filter(|r| (1..=100).contains(&r.len()))
        .ok_or_else(|| bad("Record 1–100 outside outcomes."))?;
    let issued = list(&tx, DOWNLOAD)?
        .into_iter()
        .filter(|e| e["run_id"] == id)
        .flat_map(|e| e["references"].as_array().cloned().unwrap_or_default())
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>();
    let mut pending = BTreeMap::new();
    for e in list(&tx, EVENT)?.into_iter().filter(|e| e["run_id"] == id) {
        if let Some(s) = e["reference"].as_str() {
            if e["stage"] == "exported" {
                pending.insert(s.to_string(), e);
            } else {
                pending.remove(s);
            }
        }
    }
    let log = create(
        &tx,
        BATCH,
        json!({"run_id":id,"action":"outcome","count":results.len(),"note":text(&v,"note")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    for outcome in results {
        object(outcome, &["reference", "stage"])?;
        choice(outcome, "stage", &["delivered", "failed", "not_sent"])?;
        let e = pending.remove(text(outcome, "reference")?).ok_or_else(|| {
            conflict("An outside reference is unknown, repeated or already closed.")
        })?;
        if outcome["stage"] != "not_sent" && !issued.contains(text(&e, "reference")?) {
            return Err(conflict("This reference was not released in a worksheet."));
        }
        create(
            &tx,
            EVENT,
            json!({"run_id":id,"batch_id":log["id"],"handoff_id":e["id"],"patient_id":e["patient_id"],"reference":e["reference"],"channel":e["channel"],"stage":outcome["stage"],"at":Utc::now().timestamp(),"note":log["note"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(log))
}
