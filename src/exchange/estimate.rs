//! Test-mode predeterminations use planned care, a distinct internal identifier
//! and no service date in the interchange. Their controls share the 837 sequence.
use super::*;
use workflow::{on_patient, optional};

pub(super) const FILE_KIND: &str = "estimate_files";
pub(super) const DETAIL_KIND: &str = "estimate_file_details";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/estimate-files.js",
            asset(
                "text/javascript",
                include_str!("../../static/estimate-files.js"),
            ),
        )
        .route("/api/exchange/estimates/{id}", get(review))
        .route("/api/exchange/estimates/{id}/details", post(details))
        .route("/api/exchange/estimates/{id}/preview", post(preview))
        .route("/api/exchange/estimates/{id}/prepare", post(prepare))
        .route("/api/exchange/estimate-files/{id}", get(content))
        .route("/api/exchange/estimate-files/{id}/status", post(status))
}

pub(super) fn held(c: &Connection, id: i64) -> ApiResult<bool> {
    Ok(list(c, FILE_KIND)?
        .iter()
        .any(|f| f["estimate_id"] == id && f["status"] == "prepared"))
}
fn source(c: &Connection, r: &Value) -> ApiResult<Value> {
    if r["status"] != "draft" {
        return Err(conflict(
            "Choose a draft benefit estimate for electronic review.",
        ));
    }
    predet::before_send(c, r)?;
    let patient = record(c, "patients", integer(r, "patient_id")?)?;
    if r["dob"] != patient["dob"] || r["name"] != patient["name"] {
        return Err(conflict(
            "Patient details changed. Replace the original request.",
        ));
    }
    let order =
        claim_outcomes::coverage_order(c, integer(r, "patient_id")?, date(r, "service_date")?)?;
    if order[0]["enrollment_id"] != r["enrollment_id"] {
        return Err(bad(
            "This test file supports primary dental coverage only. Use the manual request for another payer.",
        ));
    }
    let mut packet = json!({"estimate_id":r["id"],"patient_id":r["patient_id"],"name":r["name"],"dob":r["dob"],
        "carrier":r["carrier"],"plan":r["plan_name"],"subscriber_name":r["subscriber_name"],"subscriber_id":r["subscriber_id"],
        "priority":r["priority"],"relationship":r["relationship"],"lines":r["lines"],"service_date":r["service_date"],"total_cents":r["total_cents"],"attachments":r["attachments"]});
    supplement::Statuses::load(c)?.attach(&mut packet)?;
    coding::attach(&list(c, diagnosis::REVIEW)?, &mut packet)?;
    validation::validate_source(&packet, &[])?;
    let contact = json!({"given":patient["first_name"],"family":patient["last_name"],"street":patient["address"],"city":patient["city"],"region":patient["region"],"zip":patient["postal_code"]});
    Ok(
        json!({"packet":packet,"prior":[],"contact":contact,"plan_id":r["plan_id"],"revision":r["revision"]}),
    )
}
fn entry(c: &Connection, id: i64) -> ApiResult<Value> {
    if held(c, id)? {
        return Err(conflict(
            "Release or retire the prepared estimate file first.",
        ));
    }
    let r = record(c, predet::REQUEST, id)?;
    let source = source(c, &r)?;
    let digest = sha256_hex(&source.to_string());
    let profiles = list(c, PROFILE)?;
    let profile = latest(&profiles, "plan_id", &r["plan_id"])
        .filter(|p| {
            p["format"] != "837P"
                && p["carrier"] == r["carrier"]
                && p["plan_name"] == r["plan_name"]
        })
        .ok_or_else(|| bad("Add a current payer profile in Claim files first."))?;
    validation::profile(&profile["values"])?;
    let details = list(c, DETAIL_KIND)?;
    let old = latest(&details, "estimate_id", &r["id"]);
    let valid =
        old.is_some_and(|d| d["source_digest"] == digest && d["profile_id"] == profile["id"]);
    Ok(
        json!({"estimate_id":id,"patient_id":r["patient_id"],"source":source,"source_digest":digest,"valid":valid,
      "profile_id":profile["id"],"profile":profile,"last_id":old.map(|d|&d["id"]),"values":old.map(|d|&d["values"])}),
    )
}
async fn review(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    Ok(Json(entry(&c, id)?))
}
fn validate(source: &Value, values: &Value) -> ApiResult<()> {
    validation::details(source, values)?;
    if !optional(values, "predetermination")?.is_empty()
        || !optional(values, "authorization")?.is_empty()
    {
        return Err(bad(
            "Omit prior authorization and estimate numbers on a new request.",
        ));
    }
    for code in values["codes"].as_array().into_iter().flatten() {
        if code["placement"] == "R" && date(code, "prior_date")? > Local::now().date_naive() {
            return Err(bad("Prior placement cannot be in the future."));
        }
    }
    Ok(())
}
fn compare(r: &Value, v: &Value) -> ApiResult<()> {
    if ["patient_id", "last_id", "profile_id", "source_digest"]
        .iter()
        .any(|k| r[*k] != v[*k])
    {
        return Err(conflict(
            "Update the estimate review before creating a test file.",
        ));
    }
    Ok(())
}
async fn details(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "last_id",
            "profile_id",
            "source_digest",
            "values",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm the benefit estimate details."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let r = entry(&tx, id)?;
    compare(&r, &v)?;
    validate(&r["source"], &v["values"])?;
    v["estimate_id"] = json!(id);
    let item = create(&tx, DETAIL_KIND, v)?;
    tx.commit()?;
    Ok(Json(item))
}
fn assemble(c: &Connection, id: i64, selection: &Value) -> ApiResult<Value> {
    object(
        selection,
        &["patient_id", "last_id", "profile_id", "source_digest"],
    )?;
    let mut r = entry(c, id)?;
    compare(&r, selection)?;
    if r["valid"] != true {
        return Err(conflict(
            "Review the current draft and payer profile first.",
        ));
    }
    let v = r["values"].take();
    let mut source = r["source"].take();
    validate(&source, &v)?;
    limit_selection(&mut source["packet"], &v)?;
    let packet = &source["packet"];
    Ok(
        json!({"estimate_id":id,"patient_id":r["patient_id"],"profile":r["profile"],"items":[{"source":source,"detail_id":r["last_id"],"values":v}],
      "total_cents":packet["total_cents"],"line_count":packet["lines"].as_array().unwrap().len(),"selection":selection}),
    )
}
async fn preview(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let mut f = assemble(&c, id, &v)?;
    stamp(&mut f, next_control(&c)?);
    let data = encode::encode(&f)?;
    Ok(Json(
        json!({"batch":f,"data":data,"digest":sha256_hex(&data)}),
    ))
}
async fn prepare(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "selection",
            "digest",
            "date",
            "time",
            "confirm",
            "request_id",
        ],
    )?;
    v["estimate_id"] = json!(id);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, FILE_KIND, &v)?;
    if let Some(prior) = replay {
        return Ok(Json(prior));
    }
    let mut f = assemble(&tx, id, &v["selection"])?;
    f["control"] = json!(next_control(&tx)?);
    let data = verified_content(&mut f, &v)?;
    f["content"] = json!(data);
    f["status"] = json!("prepared");
    f["events"] = json!([]);
    f["digest"] = v["digest"].clone();
    f["request_id"] = v["request_id"].clone();
    f["fingerprint"] = json!(fingerprint);
    let out = create(&tx, FILE_KIND, f)?;
    tx.commit()?;
    Ok(Json(out))
}
async fn content(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let f = record(&c, FILE_KIND, id)?;
    let data = encode::encode(&f)?;
    if f["content"] != data || f["digest"] != sha256_hex(&data) {
        return Err(conflict(
            "The saved estimate file did not pass its integrity check.",
        ));
    }
    Ok(Json(json!({"data":data,"digest":f["digest"]})))
}
async fn status(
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
            "note",
            "target",
            "follow_up",
            "confirm",
        ],
    )?;
    choice(&v, "target", &["retired", "recorded"])?;
    let note = text(&v, "note")?;
    if v["confirm"] != true || note.chars().count() > 80 || note.chars().any(char::is_control) {
        return Err(bad(
            "Confirm with a single-line reason or reference of up to 80 characters.",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let mut file = on_patient(&tx, pid, FILE_KIND, id)?;
    check_revision(&file, &v)?;
    if file["status"] != "prepared" {
        return Err(conflict("Choose a prepared estimate file."));
    }
    transition(
        &tx,
        FILE_KIND,
        &mut file,
        json!({"status":v["target"],"note":note}),
    )?;
    if v["target"] == "recorded" {
        let estimate = integer(&file, "estimate_id")?;
        let original = assemble(&tx, estimate, &file["selection"])?;
        let data = encode::encode(&file)?;
        if file["items"] != original["items"]
            || file["profile"] != original["profile"]
            || file["digest"] != sha256_hex(&data)
            || file["content"] != data
        {
            return Err(conflict(
                "Retire this file and review the current estimate.",
            ));
        }
        let mut r = on_patient(&tx, pid, predet::REQUEST, estimate)?;
        let date = Local::now().date_naive();
        let due = revenue::validate_dates(&v, "follow_up")?;
        r["sent_on"] = json!(date);
        r["follow_up"] = json!(due);
        transition(
            &tx,
            predet::REQUEST,
            &mut r,
            json!({"status":"sent","estimate_file_id":id,"reference":note,"sent_on":date,"follow_up":due,"note":"Simulated outside handoff of a test estimate file","attachments":[]}),
        )?;
    } else if v.get("follow_up").is_some() {
        return Err(bad("Omit a follow-up date when retiring an unsent file."));
    }
    tx.commit()?;
    Ok(Json(file))
}
