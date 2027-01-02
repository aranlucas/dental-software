//! Review a stable document before final sign-off. Keep a digest and the
//! ordered source references instead of duplicating every time series.
//! Reconstruct version one only from immutable sources, even after addenda.
use super::*;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/surgery/report/preview", post(preview))
        .route("/api/surgery/report/lock", post(finalize))
        .route("/api/surgery/report/amend", post(amend))
        .route("/api/surgery/report/{id}", get(read))
        .route(
            "/surgery-report.js",
            asset(
                "text/javascript",
                include_str!("../../../static/surgery-report.js"),
            ),
        )
}
fn narrative(v: &Value) -> ApiResult<String> {
    object(
        v,
        &[
            "actual",
            "indication",
            "findings",
            "method",
            "procedure",
            "materials",
            "specimens",
            "loss",
            "complications",
            "course",
            "plan",
        ],
    )?;
    let mut lines = Vec::new();
    for (k, title, max, required) in [
        ("actual", "Procedure performed", 600, true),
        ("indication", "Indication", 1000, true),
        ("findings", "Findings", 2000, true),
        ("method", "Anesthesia used", 600, true),
        ("procedure", "Technique and course", 5000, true),
        ("materials", "Materials and devices", 1000, false),
        ("specimens", "Specimens", 1000, false),
        ("loss", "Blood loss", 500, false),
        ("complications", "Complications or events", 1500, true),
        ("course", "Condition at completion", 1000, true),
        ("plan", "Plan", 1500, true),
    ] {
        let value = input(v, k, max, required)?;
        if !value.is_empty() {
            lines.push(format!("{title} · {value}"));
        }
    }
    Ok(lines.join("\n"))
}
fn entry(r: &Value) -> Value {
    json!({"id":r["id"],"title":r["title"],"at":r["at"],"service_date":r["service_date"],"author":r["recorded_by"]["name"],"signed":r["created_at"],"summary":r["surgery_summary"],"replaced":r["supersedes_id"],"reason":r["reason"],"form_summary":r["form_summary"],"service_summary":r["service_summary"],"vital_reading":r["vital_reading"],"health_review":r["health_review_id"],"list_review":r["medical_snapshot"]["review_id"]})
}
fn document(case: &Value, eval: &Value, log: &[&Value], report: &Value, author: &Value) -> Value {
    let t = &case["timing"];
    json!({"format":1,"case_id":case["id"],"patient_id":case["patient_id"],"identity":report["identity"],"appointment_id":case["appointment_id"],"date":case["visit_date"],"clinician":case["surgeon"],"site":case["site"],"teeth":eval["evaluation"]["teeth"],"operatory":eval["visit"]["operatory"],
 "author":author["name"],"summary":report["surgery_summary"],"evaluation":entry(eval),"timeline":log.iter().map(|e|entry(e)).collect::<Vec<_>>(),
 "elapsed":{"surgery":t["surgery_minutes"],"anesthesia":t["anesthesia_minutes"],"breaks":t["break_minutes"]},"agents":t["agents"],"exceptions":report["exceptions"]})
}
fn signature(doc: &Value, author: &Value) -> String {
    sha256_hex(&json!([doc, author]).to_string())
}
/// Project and sign the current entries only. The full staff history still
/// includes superseded entries and retractions with their individual reasons.
fn proposal(c: &Connection, q: &Value) -> ApiResult<(Value, Value, Value)> {
    object(
        q,
        &[
            "case_id",
            "patient_id",
            "revision",
            "evaluation_id",
            "identity",
            "narrative",
        ],
    )?;
    let case = active_case(c, q)?;
    let eval = checked_patient(c, &case, q)?;
    let items = active_entries(c, &case)?;
    let timing = order::build(&items)?;
    if timing["departure"].is_null() || timing != case["timing"] {
        return Err(conflict(
            "Review and record the current disposition before locking this case.",
        ));
    }
    let mut log = items.values().collect::<Vec<_>>();
    log.sort_by_key(|r| {
        (
            r["at"].as_str(),
            match r["action"].as_str() {
                Some("timeout") => 0,
                Some("disposition") => 2,
                _ => 1,
            },
            r["id"].as_i64(),
        )
    });
    let d = log
        .iter()
        .find(|r| r["action"] == "disposition")
        .ok_or_else(|| conflict("Review the current disposition."))?;
    if disposition::handout(c, &case, d)? != d["handout"] {
        return Err(conflict("Review the handout linked at departure."));
    }
    let mut flags = Vec::new();
    if d["review_id"].is_null() {
        flags.push("No linked recovery review.");
    }
    if timing["departure"]["open_intervals"] == true {
        flags.push("One or more intervals have no end time.");
    }
    if !optional(d, "exception")?.is_empty() {
        flags.push("See the documentation gaps recorded at departure.");
    }
    let author = auth::actor_snapshot().ok_or_else(|| bad("Sign in to prepare a report."))?;
    let mut report = json!({"format":1,"case_id":case["id"],"patient_id":case["patient_id"],"appointment_id":case["appointment_id"],"identity":q["identity"],"provider":case["surgeon"],"service_date":case["visit_date"],"stage":"signed","action":"report","title":"Final operative report","evaluation_id":case["evaluation_id"],"timeline_ids":log.iter().map(|e|&e["id"]).collect::<Vec<_>>(),"surgery_summary":narrative(&q["narrative"])?,"exceptions":flags});
    let doc = document(&case, &eval, &log, &report, &author);
    report["digest"] = json!(signature(&doc, &author));
    Ok((case, report, doc))
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(q): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    auth::permissions::guard(&c, EVENT, None, &q)?;
    let (case, r, doc) = proposal(&c, &q)?;
    audit(&c, "preview_operative_report", CASE, integer(&case, "id")?)?;
    Ok(Json(json!({"document":doc,"digest":r["digest"]})))
}
async fn finalize(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "query",
            "digest",
            "confirm",
            "request_id",
            "acknowledge_gaps",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let (mut case, mut report, _) = proposal(&tx, &v["query"])?;
    if report["digest"] != v["digest"] {
        return Err(conflict(
            "The report or author changed. Review the document again.",
        ));
    }
    if report["exceptions"] != json!([]) && v["acknowledge_gaps"] != true {
        return Err(bad(
            "Acknowledge the recorded documentation gaps before signing.",
        ));
    }
    report["request_id"] = v["request_id"].clone();
    report["fingerprint"] = json!(fp);
    report["acknowledge_gaps"] = json!(v["acknowledge_gaps"] == true);
    let saved = create(&tx, EVENT, report)?;
    case["report_id"] = saved["id"].clone();
    case["stage"] = json!("signed");
    case["revision"] = json!(integer(&case, "revision")? + 1);
    save_case(&tx, &case)?;
    audit(&tx, "lock_operative_report", EVENT, integer(&saved, "id")?)?;
    tx.commit()?;
    Ok(Json(saved))
}
fn checked(c: &Connection, case: &Value) -> ApiResult<(Value, Value)> {
    let pid = integer(case, "patient_id")?;
    if case["stage"] != "signed" {
        return Err(conflict("This surgical case has no final report."));
    }
    let r = on_patient(c, pid, EVENT, integer(case, "report_id")?)?;
    if r["case_id"] != case["id"]
        || r["action"] != "report"
        || r["format"] != 1
        || r["evaluation_id"] != case["evaluation_id"]
    {
        return Err(conflict("Check the original report reference."));
    }
    let eval = on_patient(c, pid, EVENT, integer(&r, "evaluation_id")?)?;
    let items = active_entries(c, case)?;
    let ids = r["timeline_ids"]
        .as_array()
        .filter(|s| s.len() == items.len())
        .ok_or_else(|| conflict("The signed timeline differs from the case."))?;
    let ordered = ids
        .iter()
        .map(|k| {
            k.as_i64()
                .and_then(|i| items.get(&i))
                .ok_or_else(|| conflict("A signed entry is unavailable."))
        })
        .collect::<ApiResult<Vec<_>>>()?;
    let doc = document(case, &eval, &ordered, &r, &r["recorded_by"]);
    if r["digest"] != signature(&doc, &r["recorded_by"]) {
        return Err(conflict(
            "The original operative report could not be verified.",
        ));
    }
    Ok((r, doc))
}
async fn read(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let case = record(&c, CASE, id)?;
    let (r, doc) = checked(&c, &case)?;
    let additions = list(&c, EVENT)?
        .into_iter()
        .filter(|e| {
            e["action"] == "addendum"
                && e["case_id"] == id
                && e["patient_id"] == case["patient_id"]
                && e["report_id"] == r["id"]
        })
        .map(|e| entry(&e))
        .collect::<Vec<_>>();
    audit(&c, "read_operative_report", EVENT, integer(&r, "id")?)?;
    Ok(Json(
        json!({"report_id":r["id"],"document":doc,"signed":r["created_at"],"revision":case["revision"],"digest":r["digest"],"addenda":additions}),
    ))
}
async fn amend(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "case_id",
            "patient_id",
            "identity",
            "report_id",
            "revision",
            "digest",
            "topic",
            "explanation",
            "text",
            "entry_id",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let mut case = on_patient(&tx, pid, CASE, integer(&v, "case_id")?)?;
    check_revision(&case, &v)?;
    let (r, _) = checked(&tx, &case)?;
    let p = record(&tx, "patients", pid)?;
    if v["report_id"] != r["id"]
        || v["digest"] != r["digest"]
        || p["status"] != "active"
        || v["identity"] != json!({"name":p["name"],"dob":p["dob"]})
    {
        return Err(conflict(
            "Review the current report and patient before signing an addendum.",
        ));
    }
    let topic = match v["topic"].as_str() {
        Some("correction") => "Correction",
        Some("clarification") => "Clarification",
        Some("late") => "Late entry",
        _ => return Err(bad("Choose the reason for an addendum.")),
    };
    let link = if v["entry_id"].is_null() {
        String::new()
    } else {
        let id = integer(&v, "entry_id")?;
        if id != integer(&r, "evaluation_id")?
            && !r["timeline_ids"]
                .as_array()
                .is_some_and(|ids| ids.contains(&json!(id)))
        {
            let row = on_patient(&tx, pid, EVENT, id)?;
            if row["report_id"] != r["id"]
                || row["case_id"] != case["id"]
                || row["action"] != "addendum"
            {
                return Err(bad("Choose a signed entry in this report."));
            }
        }
        format!(" · Regarding #{id}")
    };
    let summary = format!(
        "{topic} · Report #{}{link}\nReason · {}\n{}",
        r["id"],
        input(&v, "explanation", 1000, true)?,
        input(&v, "text", 5000, true)?
    );
    let saved = create(
        &tx,
        EVENT,
        json!({"case_id":case["id"],"appointment_id":case["appointment_id"],"patient_id":pid,"report_id":r["id"],"identity":v["identity"],"topic":v["topic"],"title":format!("Operative addendum · {topic}"),"entry_id":v["entry_id"],"surgery_summary":summary,"action":"addendum","stage":"signed","provider":case["surgeon"],"service_date":Local::now().date_naive(),"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    case["revision"] = json!(integer(&case, "revision")? + 1);
    save_case(&tx, &case)?;
    tx.commit()?;
    Ok(Json(saved))
}
