//! Signed, section-limited clinical summaries for one patient. An issued
//! copy is immutable. A correction signs a new version and retires the old
//! one. Rebuild selected sources before each further release.
use super::*;
use workflow::{create, object, on_patient, optional, signed_attempt, transition};
mod content;
mod fhir;
pub(crate) mod incoming;
pub(crate) mod passes;
pub(crate) const COPY: &str = "clinical_summaries";
pub(crate) const EVENT: &str = "summary_actions";
pub(super) const RECORDS: &[&str] = &[COPY, EVENT, incoming::RECEIVED, incoming::reconcile::REVIEW];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(fhir::routes())
        .merge(incoming::routes())
        .route(
            "/summaries.js",
            asset("text/javascript", include_str!("../static/summaries.js")),
        )
        .route(
            "/summary-document.js",
            asset(
                "text/javascript",
                include_str!("../static/summary-document.js"),
            ),
        )
        .route(
            "/summaries.css",
            asset("text/css", include_str!("../static/summaries.css")),
        )
        .route("/api/summaries/preview", post(preview))
        .route("/api/summaries/sign", post(sign))
        .route("/api/summaries/check", post(check))
        .route("/api/summaries/action", post(log))
}
fn supersedes(c: &Connection, pid: i64, plan: &Value) -> ApiResult<Option<Value>> {
    if plan["previous_id"].is_null() {
        if !optional(plan, "reason")?.is_empty() {
            return Err(bad("Give a correction reason only for a replacement."));
        }
        return Ok(None);
    }
    text(plan, "reason")?;
    let old = on_patient(c, pid, COPY, integer(plan, "previous_id")?)?;
    if old["status"] != "signed" {
        return Err(conflict(
            "Correct only the current signed version. Review its history.",
        ));
    }
    Ok(Some(old))
}
fn proposal(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["query", "previous_id", "reason"])?;
    let q = &v["query"];
    let pid = integer(q, "patient_id")?;
    let prev = supersedes(c, pid, v)?;
    let source = content::build(c, q, Local::now().date_naive())?;
    let author = auth::actor_snapshot().ok_or_else(|| bad("Sign in to prepare a summary."))?;
    let digest = sha256_hex(
        &json!([
            source["source_digest"],
            author,
            v,
            prev.as_ref().map(|r| &r["revision"])
        ])
        .to_string(),
    );
    Ok(
        json!({"document":source["document"],"source_digest":source["source_digest"],"sources":source["sources"],"author":author["name"],"digest":digest}),
    )
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let prepared = proposal(&c, &v)?;
    audit(
        &c,
        "preview_clinical_summary",
        "patients",
        integer(&v["query"], "patient_id")?,
    )?;
    Ok(Json(
        json!({"document":prepared["document"],"author":prepared["author"],"digest":prepared["digest"]}),
    ))
}
async fn sign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["plan", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, retry) = signed_attempt(&tx, COPY, &v)?;
    if let Some(saved) = retry {
        return Ok(Json(saved));
    }
    let plan = &v["plan"];
    let proposed = proposal(&tx, plan)?;
    if proposed["digest"] != v["digest"] {
        return Err(conflict(
            "The patient, selection or source records changed. Preview the patient copy again.",
        ));
    }
    let q = &plan["query"];
    let pid = integer(q, "patient_id")?;
    let doc = &proposed["document"];
    let copy = create(
        &tx,
        COPY,
        json!({
           "patient_id":pid,"appointment_id":q["appointment_id"],"service_date":doc["through"],"title":doc["title"],
           "query":q,"document":doc,"provider":proposed["author"],"sources":proposed["sources"],"source_digest":proposed["source_digest"],
           "status":"signed","events":[],"previous_id":plan["previous_id"],"reason":optional(plan,"reason")?,
           "request_id":v["request_id"],"fingerprint":fp
        }),
    )?;
    if let Some(mut prior) = supersedes(&tx, pid, plan)? {
        prior["replacement_id"] = copy["id"].clone();
        transition(
            &tx,
            COPY,
            &mut prior,
            json!({"status":"superseded","action":"corrected","replacement_id":copy["id"],"note":plan["reason"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(copy))
}
fn stale() -> ApiError {
    conflict("The signed summary is no longer current. Review the chart and prepare a new copy.")
}
pub(crate) fn current(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let copy = on_patient(c, pid, COPY, id)?;
    if copy["status"] != "signed" || copy["query"]["patient_id"] != pid {
        return Err(stale());
    }
    let at = date(&copy["document"], "as_of")?;
    let next = content::build(c, &copy["query"], at).map_err(|_| stale())?;
    if copy["source_digest"] != next["source_digest"]
        || copy["document"] != next["document"]
        || copy["sources"] != next["sources"]
    {
        return Err(stale());
    }
    Ok(copy)
}
fn patient_view(copy: &Value) -> Value {
    json!({"document":copy["document"],"author":copy["provider"],"signed_at":copy["created_at"]})
}
async fn check(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "summary_id", "source_digest"])?;
    let c = lock(&db)?;
    let id = integer(&v, "summary_id")?;
    let copy = current(&c, integer(&v, "patient_id")?, id)?;
    if v["source_digest"] != copy["source_digest"] {
        return Err(stale());
    }
    audit(&c, "review_patient_copy", COPY, id)?;
    Ok(Json(patient_view(&copy)))
}
async fn log(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "summary_id",
            "revision",
            "action",
            "note",
            "source_digest",
            "request_id",
            "confirm",
        ],
    )?;
    if !matches!(v["action"].as_str(), Some("paper" | "withdraw")) {
        return Err(bad("Select a paper handoff or withdraw this copy."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, retry) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(done) = retry {
        return Ok(Json(done));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "summary_id")?;
    let mut copy = on_patient(&tx, pid, COPY, id)?;
    workflow::check_revision(&copy, &v)?;
    if copy["status"] != "signed" || v["source_digest"] != copy["source_digest"] {
        return Err(stale());
    }
    let status = if v["action"] == "withdraw" {
        "withdrawn"
    } else {
        current(&tx, pid, id)?;
        "signed"
    };
    let note = text(&v, "note")?;
    let result = create(
        &tx,
        EVENT,
        json!({"patient_id":pid,"summary_id":id,"action":v["action"],"note":note,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    transition(
        &tx,
        COPY,
        &mut copy,
        json!({"action":v["action"],"status":status,"note":note,"action_id":result["id"]}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
