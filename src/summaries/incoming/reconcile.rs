//! Each decision applies to one incoming line. Simulate the same normal
//! medical entry writes during preview, then roll back the entire preview.
//! Bind confirmation to the original input, current chart and prior decisions.
use super::*;
pub(crate) const REVIEW: &str = "summary_reconciliations";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/summaries/incoming/compare", post(compare))
        .route("/api/summaries/incoming/resolve", post(resolve))
        .route(
            "/summary-reconcile.js",
            asset(
                "text/javascript",
                include_str!("../../../static/summary-reconcile.js"),
            ),
        )
}
fn changed() -> ApiError {
    conflict(
        "The incoming review or the chart changed. Reload the medical lists and check your choices again.",
    )
}
struct Review {
    pid: i64,
    receipt: i64,
    available: BTreeMap<i64, Value>,
    active: BTreeMap<i64, Value>,
    used: BTreeSet<i64>,
    digest: String,
}
impl Review {
    fn load(c: &Connection, v: &Value) -> ApiResult<Self> {
        object(
            v,
            &["patient_id", "receipt_id", "decisions", "medical_snapshot"],
        )?;
        access(c)?;
        let pid = integer(v, "patient_id")?;
        let receipt = integer(v, "receipt_id")?;
        let input = on_patient(c, pid, RECEIVED, receipt)?;
        let identity = verify(c, pid, &input["source"])?;
        if identity != input["identity"] {
            return Err(conflict(
                "The chart identity changed. Check the original and the current patient.",
            ));
        }
        let mut available = BTreeMap::new();
        for x in input["source"]["items"].as_array().ok_or_else(changed)? {
            available.insert(integer(x, "line")?, x.clone());
        }
        let mut used = BTreeSet::new();
        let mut prior = vec![];
        for r in list(c, REVIEW)?
            .into_iter()
            .filter(|r| r["receipt_id"] == receipt)
        {
            prior.push(r["id"].clone());
            for d in r["decisions"].as_array().ok_or_else(changed)? {
                available.remove(&integer(d, "line")?);
                for key in ["entry_id", "saved_id"] {
                    if let Some(n) = d[key].as_i64() {
                        used.insert(n);
                    }
                }
            }
        }
        let mut active = BTreeMap::new();
        for e in medical::latest(c, pid)? {
            if e["status"] == "active" {
                active.insert(integer(&e, "id")?, e);
            }
        }
        let health = list(c, "health_reviews")?
            .into_iter()
            .rev()
            .find(|r| r["patient_id"] == pid);
        let context = medical::context(c, pid)?;
        if v["medical_snapshot"] != context {
            return Err(changed());
        }
        let digest = sha256_hex(
            &json!([
                v,
                identity,
                input["source"]["checksum"],
                prior,
                context,
                health.as_ref().map(|e| &e["id"]),
                Local::now().date_naive(),
                auth::actor_snapshot()
            ])
            .to_string(),
        );
        Ok(Self {
            pid,
            receipt,
            available,
            active,
            used,
            digest,
        })
    }
    fn decide(&mut self, c: &Connection, d: &Value) -> ApiResult<Value> {
        object(d, &["line", "action", "entry_id", "note", "body", "flag"])?;
        let line = integer(d, "line")?;
        let incoming = self.available.remove(&line).ok_or_else(changed)?;
        choice(d, "action", &["match", "add", "revise", "skip"])?;
        let action = text(d, "action")?;
        let reason = simple(text(d, "note")?, 1000)?;
        if action != "skip" && incoming["blocked"] != "" {
            return Err(conflict(
                "This entry requires separate review. It cannot be written or matched from this document.",
            ));
        }
        let mut log = json!({"line":line,"action":action,"note":reason,"category":incoming["category"],"title":incoming["title"]});
        if matches!(action, "match" | "revise") {
            let id = integer(d, "entry_id")?;
            let prior = self
                .active
                .get(&id)
                .filter(|e| e["category"] == incoming["category"])
                .ok_or_else(changed)?;
            if !self.used.insert(id) {
                return Err(conflict(
                    "That current entry was already used in this reconciliation. Check duplicates.",
                ));
            }
            log["entry_id"] = json!(id);
            log["prior_title"] = prior["title"].clone();
        } else if !d["entry_id"].is_null() {
            return Err(bad("Choose an existing item only to match or revise it."));
        }
        if matches!(action, "skip" | "match") {
            if d.get("flag").is_some() || d.get("body").is_some() {
                return Err(bad(
                    "Provide chart details only for a new or revised entry.",
                ));
            }
            return Ok(log);
        }
        let clinical = text(d, "body")?;
        if clinical.len() > 3000 || !d["flag"].is_boolean() {
            return Err(bad(
                "Enter up to 3,000 bytes of reviewed details and choose an alert setting.",
            ));
        }
        let mut entry = json!({"patient_id":self.pid,"category":incoming["category"],"title":incoming["title"],"status":"active",
            "source":"Prior chart","started_on":incoming["started_on"],"attest":true,"body":clinical,"flag":d["flag"]});
        if action == "revise" {
            entry["previous_id"] = d["entry_id"].clone();
            entry["reason"] = json!(reason);
        }
        if incoming["category"] == "allergy" {
            entry["severity"] = incoming["severity"].clone();
            entry["reaction"] = incoming["reaction"].clone();
        }
        let saved = medical::record_item(c, entry, Some((self.receipt, line)))?;
        log["saved_id"] = saved["id"].clone();
        log["flag"] = saved["flag"].clone();
        log["body"] = saved["body"].clone();
        Ok(log)
    }
    fn apply(mut self, c: &Connection, v: &Value) -> ApiResult<Value> {
        let lines = v["decisions"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 100)
            .ok_or_else(|| bad("Choose at least one pending item for review."))?;
        let mut decisions = vec![];
        for line in lines {
            decisions.push(self.decide(c, line)?)
        }
        Ok(
            json!({"patient_id":self.pid,"receipt_id":self.receipt,"digest":self.digest,"remaining":self.available.len(),
            "service_date":Local::now().date_naive(),"decisions":decisions}),
        )
    }
}
async fn compare(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(plan): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut result = Review::load(&tx, &plan)?.apply(&tx, &plan)?;
    tx.rollback()?;
    for d in result["decisions"].as_array_mut().into_iter().flatten() {
        if let Some(o) = d.as_object_mut() {
            o.remove("saved_id");
        }
    }
    Ok(Json(result))
}
async fn resolve(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["plan", "digest", "confirm", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    access(&tx)?;
    let (fp, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let plan = &v["plan"];
    let review = Review::load(&tx, plan)?;
    if v["digest"] != review.digest {
        return Err(changed());
    }
    let mut result = review.apply(&tx, plan)?;
    result["request_id"] = v["request_id"].clone();
    result["fingerprint"] = json!(fp);
    let saved = create(&tx, REVIEW, result)?;
    tx.commit()?;
    Ok(Json(saved))
}
