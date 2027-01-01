//! A hold or failed load starts a fresh review. Link every finding to the
//! current decision and last use of that exact code. A corrected encounter
//! reopens its review, including after an earlier sign-off.
use super::*;
pub(crate) const STEP: &str = "instrument_trace_reviews";
pub(crate) const CLOSE: &str = "instrument_trace_signoffs";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/instruments/trace", get(read))
        .route("/api/instruments/trace/review", post(record_step))
        .route("/api/instruments/trace/status", post(sign))
        .route(
            "/instrument-trace.js",
            asset(
                "text/javascript",
                include_str!("../../static/instrument-trace.js"),
            ),
        )
}
type Reviews = BTreeMap<(i64, String), Value>;
#[derive(Default)]
struct Sources {
    steps: Reviews,
    signoffs: BTreeMap<i64, Value>,
    last_use: BTreeMap<String, Value>,
    decisions: BTreeMap<i64, Value>,
    withdrawn: BTreeSet<String>,
}
pub(super) fn removed(c: &Connection) -> ApiResult<BTreeSet<String>> {
    let mut codes = BTreeSet::new();
    for r in list(c, STEP)?
        .iter()
        .filter(|r| r["outcome"] == "withdrawn")
    {
        for item in r["rows"].as_array().into_iter().flatten() {
            codes.insert(text(item, "code")?.to_owned());
        }
    }
    Ok(codes)
}
fn indexed(c: &Connection, kind: &str, key: &str) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, kind)?
        .into_iter()
        .map(|v| Ok((integer(&v, key)?, v)))
        .collect()
}
fn stale() -> ApiError {
    conflict("The load, review or pack history changed. Reopen the trace.")
}
impl Sources {
    fn load(c: &Connection) -> ApiResult<Self> {
        let mut steps = BTreeMap::new();
        for r in list(c, STEP)? {
            for item in r["rows"].as_array().into_iter().flatten() {
                let code = text(item, "code")?;
                let event = json!({"id":r["id"],"link_id":item["link_id"],"outcome":r["outcome"],"owner":r["owner"],"due_date":r["due_date"],"complete":r["complete"]});
                steps.insert((integer(&r, "decision_id")?, code.to_string()), event);
            }
        }
        Ok(Self {
            steps,
            signoffs: indexed(c, CLOSE, "decision_id")?,
            last_use: visits::latest_by_pack(c)?,
            decisions: indexed(c, DECISION, "load_id")?,
            withdrawn: removed(c)?,
        })
    }
    fn trace(&self, load: &Value) -> ApiResult<Value> {
        let id = integer(load, "id")?;
        let d = self.decisions.get(&id);
        let decision_id = d.map(|e| integer(e, "id")).transpose()?.unwrap_or(0);
        let status = d
            .map(|e| text(e, "status"))
            .transpose()?
            .unwrap_or("pending");
        let incident = matches!(status, "failed" | "held") && load["test"] == false;
        let mut rows = vec![];
        let mut remaining = 0;
        let mut linked = 0;
        for p in load["packs"].as_array().into_iter().flatten() {
            let code = text(p, "code")?;
            let event = self.last_use.get(code);
            let used = event.filter(|e| e["action"] == "used");
            let removed = self.withdrawn.contains(code);
            let last_id = event.map(|e| &e["id"]).unwrap_or(&Value::Null);
            let review = self
                .steps
                .get(&(decision_id, code.to_string()))
                .filter(|v| v["link_id"] == *last_id);
            let complete = removed || review.is_some_and(|r| r["complete"] == true);
            let pending = incident && !complete;
            if pending {
                remaining += 1
            }
            if used.is_some() {
                linked += 1
            }
            rows.push(json!({
            "code":code,"pack_id":p["pack_id"],"label":p["name"],"expires":p["expires"],
            "link_id":last_id,"corrected":event.is_some()&&used.is_none(),"removed":removed,
            "patient_id":used.map(|e|&e["patient_id"]),"appointment_id":used.map(|e|&e["appointment_id"]),
            "used_at":used.map(|e|&e["used_at"]),"provider":used.map(|e|&e["provider"]),
            "current":review,"pending":pending
           }));
        }
        let digest = sha256_hex(&json!([id, decision_id, &rows]).to_string());
        let signoff = self.signoffs.get(&decision_id);
        let closed = incident
            && remaining == 0
            && signoff.is_some_and(|v| v["status"] == "closed" && v["digest"] == digest);
        Ok(
            json!({"load_id":id,"decision_id":decision_id,"status":status,"incident":incident,"closed":closed,
         "pending":remaining,"linked":linked,"rows":rows,"digest":digest,"last_id":signoff.map(|v|&v["id"])}),
        )
    }
}
pub(super) fn check_release(c: &Connection, load: &Value) -> ApiResult<()> {
    let trace = Sources::load(c)?.trace(load)?;
    if trace["incident"] == true && trace["closed"] != true {
        return Err(conflict(
            "Resolve the pack trace and sign off the review before lifting this hold.",
        ));
    }
    Ok(())
}
fn reviewers(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut eligible = vec![];
    for staff in team::directory(c)? {
        if auth::permissions::pack_reviewer(c, integer(&staff, "id")?, text(&staff, "role")?)? {
            eligible.push(staff)
        }
    }
    Ok(eligible)
}
async fn read(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let sources = Sources::load(&c)?;
    let items = list(&c, LOAD)?
        .iter()
        .filter(|l| l["test"] == false)
        .map(|l| sources.trace(l))
        .collect::<ApiResult<Vec<_>>>()?;
    audit(&c, "instrument_trace", LOAD, 0)?;
    Ok(Json(
        json!({"loads":items,"date":Local::now().date_naive(),"reviewers":reviewers(&c)?}),
    ))
}
fn current(c: &Connection, v: &Value) -> ApiResult<Value> {
    let load = record(c, LOAD, integer(v, "load_id")?)?;
    let view = Sources::load(c)?.trace(&load)?;
    if view["incident"] != true
        || view["digest"] != v["digest"]
        || view["last_id"] != v["last_id"]
        || view["decision_id"] != v["decision_id"]
    {
        return Err(stale());
    }
    Ok(view)
}
fn targets(view: &Value, v: &Value, outcome: &str) -> ApiResult<Vec<Value>> {
    let selected = v["codes"]
        .as_array()
        .filter(|rows| (1..=60).contains(&rows.len()))
        .ok_or_else(|| bad("Select one or more packs on one load."))?;
    let mut picked = vec![];
    for r in view["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| selected.contains(&r["code"]))
    {
        let allowed = if r["patient_id"].is_i64() {
            matches!(
                outcome,
                "assigned" | "attempted" | "callback" | "resolved" | "excluded"
            )
        } else if r["corrected"] == true {
            matches!(outcome, "assigned" | "verified" | "withdrawn")
        } else {
            matches!(outcome, "assigned" | "located" | "withdrawn" | "missing")
        };
        if !allowed || r["removed"] == true || (r["link_id"].is_i64() && selected.len() != 1) {
            return Err(conflict(
                "Review patient links and corrections individually. Choose an outcome matching the selected packs.",
            ));
        }
        picked.push(json!({"code":r["code"],"link_id":r["link_id"],"previous_id":r["current"]["id"],"patient_id":r["patient_id"]}));
    }
    if picked.len() != selected.len() {
        return Err(bad("Select each pack once from this load."));
    }
    Ok(picked)
}
async fn record_step(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "load_id",
            "decision_id",
            "digest",
            "last_id",
            "codes",
            "outcome",
            "note",
            "owner_id",
            "due_date",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, STEP, &v)?;
    if let Some(done) = old {
        return Ok(Json(done));
    }
    let view = current(&tx, &v)?;
    if view["closed"] == true {
        return Err(conflict("Reopen this trace before changing the review."));
    }
    let outcome = text(&v, "outcome")?;
    let rows = targets(&view, &v, outcome)?;
    let complete = matches!(
        outcome,
        "located" | "withdrawn" | "verified" | "resolved" | "excluded"
    );
    let owner = if complete {
        if !v["owner_id"].is_null() || !optional(&v, "due_date")?.is_empty() {
            return Err(bad("Clear the owner and date on a final decision."));
        }
        Value::Null
    } else {
        if canonical_day(text(&v, "due_date")?)? < Local::now().date_naive() {
            return Err(bad("Set the next review for today or later."));
        }
        reviewers(&tx)?
            .into_iter()
            .find(|a| a["id"] == v["owner_id"])
            .ok_or_else(|| bad("Select an active clinical reviewer."))?
    };
    let item = create(
        &tx,
        STEP,
        json!({"load_id":view["load_id"],"decision_id":view["decision_id"],"rows":rows,
     "note":text(&v,"note")?,"owner":owner,"due_date":optional(&v,"due_date")?,"outcome":outcome,"complete":complete,
     "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
async fn sign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "load_id",
            "decision_id",
            "last_id",
            "digest",
            "status",
            "note",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, CLOSE, &v)?;
    if let Some(done) = old {
        return Ok(Json(done));
    }
    let view = current(&tx, &v)?;
    choice(&v, "status", &["closed", "reopened"])?;
    if view["closed"] != (v["status"] == "reopened") || view["pending"] != 0 {
        return Err(conflict(
            "Resolve every pack and check the current review before sign-off.",
        ));
    }
    let result = create(
        &tx,
        CLOSE,
        json!({
          "status":v["status"],"load_id":view["load_id"],"decision_id":view["decision_id"],
          "previous_id":view["last_id"],"digest":view["digest"],"rows":view["rows"],"note":text(&v,"note")?,
          "request_id":v["request_id"],"fingerprint":fp
        }),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
