//! Historical and outside care is separate from chargeable treatment.
//! Source facts and review actions are append-only. An explicit chart review
//! can display existing work on the odontogram.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, optional, past_day};
pub(super) const ENTRY: &str = "prior_care";
pub(super) const REVIEW: &str = "prior_reviews";
pub(super) const BATCH: &str = "history_imports";
pub(super) const RECORDS: &[&str] = &[ENTRY, REVIEW];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/prior.js",
            asset("text/javascript", include_str!("../static/prior.js")),
        )
        .route(
            "/prior.css",
            asset("text/css", include_str!("../static/prior.css")),
        )
        .route("/api/prior/record", post(add))
        .route("/api/prior/review", post(review))
        .route("/api/migration/history/preview", post(preview))
        .route("/api/migration/history/apply", post(apply))
}
const FIELDS: &[&str] = &[
    "record_type",
    "service_date",
    "description",
    "provider",
    "source",
    "reference",
    "code",
    "tooth",
    "surfaces",
    "body",
    "document_id",
    "referral_id",
];
fn facts(c: &Connection, pid: i64, mut item: Value) -> ApiResult<Value> {
    object(&item, FIELDS)?;
    normalize(&mut item);
    let p = record(c, "patients", pid)?;
    let day = past_day(&item, "service_date")?;
    if p["dob"].as_str().is_some_and(|s| !s.is_empty()) && day < date(&p, "dob")? {
        return Err(bad("Prior care cannot predate the recorded birth date"));
    }
    choice(&item, "record_type", &["procedure", "visit", "note"])?;
    text(&item, "description")?;
    text(&item, "source")?;
    for name in [
        "description",
        "provider",
        "source",
        "reference",
        "code",
        "tooth",
        "surfaces",
    ] {
        let s = optional(&item, name)?;
        if s.len() > 300 || s.chars().any(char::is_control) {
            return Err(bad(&format!(
                "Check {name}. Use a single line of at most 300 bytes."
            )));
        }
    }
    let tooth = optional(&item, "tooth")?.to_ascii_uppercase();
    let surfaces = optional(&item, "surfaces")?.to_ascii_uppercase();
    if !tooth.is_empty() && !teeth::universal(&tooth) {
        return Err(bad("Use a Universal tooth number or letter"));
    }
    if !surfaces.is_empty()
        && (tooth.is_empty()
            || !surfaces.chars().all(|s| "MODBLFI".contains(s))
            || surfaces.chars().collect::<BTreeSet<_>>().len() != surfaces.len())
    {
        return Err(bad("Supply one tooth and distinct surface letters"));
    }
    if item["record_type"] == "note" {
        text(&item, "body")?;
    } else {
        optional(&item, "body")?;
    }
    if item["record_type"] != "procedure"
        && (!surfaces.is_empty() || !optional(&item, "code")?.is_empty())
    {
        return Err(bad("Only prior procedures have codes or surfaces"));
    }
    if !item["document_id"].is_null() {
        let doc = on_patient(c, pid, "documents", integer(&item, "document_id")?)?;
        item["document_name"] = doc["name"].clone();
    }
    if !item["referral_id"].is_null() {
        let r = on_patient(c, pid, "referrals", integer(&item, "referral_id")?)?;
        item["referral_contact"] = r["contact"].clone();
    }
    item["patient_id"] = json!(pid);
    item["tooth"] = json!(tooth);
    item["surfaces"] = json!(surfaces);
    Ok(item)
}
pub(super) fn latest(c: &Connection, pid: i64) -> ApiResult<BTreeMap<i64, Value>> {
    let mut map = BTreeMap::new();
    for r in list(c, REVIEW)?
        .into_iter()
        .filter(|r| r["patient_id"] == pid)
    {
        map.insert(integer(&r, "prior_id")?, r);
    }
    Ok(map)
}
fn current(c: &Connection, v: &Value, pid: i64, id: i64) -> ApiResult<Value> {
    let entry = on_patient(c, pid, ENTRY, id)?;
    let all = latest(c, pid)?;
    let last = all.get(&id);
    if last.map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["last_review_id"]
        || last.is_some_and(|x| {
            matches!(
                x["status"].as_str(),
                Some("entered_in_error" | "superseded")
            )
        })
    {
        return Err(conflict(
            "Prior care review changed. Reload and check the latest record.",
        ));
    }
    Ok(entry)
}
fn reason(v: &Value) -> ApiResult<&str> {
    let s = text(v, "reason")?;
    if !(3..=1500).contains(&s.len()) {
        return Err(bad("Give a reason in 3 to 1,500 bytes"));
    }
    Ok(s)
}
fn request(v: &Value) -> Value {
    json!({"request_id":v["request_id"],"digest":sha256_hex(&v.to_string())})
}
fn confirm(v: &Value) -> ApiResult<()> {
    if v["confirm"] != true {
        return Err(bad("Confirm this record and the selected patient first"));
    }
    Ok(())
}
async fn add(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "request_id",
            "item",
            "confirm",
            "replaces_id",
            "last_review_id",
            "reason",
        ],
    )?;
    confirm(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let request = request(&v);
    if let Some(saved) = cashier::previous(&tx, ENTRY, &request)? {
        return Ok(Json(saved));
    }
    let pid = integer(&v, "patient_id")?;
    let mut data = facts(&tx, pid, v["item"].clone())?;
    if !v["replaces_id"].is_null() {
        let prior = integer(&v, "replaces_id")?;
        current(&tx, &v, pid, prior)?;
        data["replaces_id"] = json!(prior);
        data["correction_reason"] = json!(reason(&v)?)
    }
    data["request"] = request;
    let entry = create(&tx, ENTRY, data)?;
    if !entry["replaces_id"].is_null() {
        create(
            &tx,
            REVIEW,
            json!({"patient_id":pid,"prior_id":entry["replaces_id"],"status":"superseded","reason":reason(&v)?,
     "display_on_chart":false,"replacement_id":entry["id"],"previous_id":v["last_review_id"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(entry))
}
async fn review(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "request_id",
            "prior_id",
            "last_review_id",
            "status",
            "display_on_chart",
            "confirm",
            "reason",
        ],
    )?;
    confirm(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let request = request(&v);
    if let Some(saved) = cashier::previous(&tx, REVIEW, &request)? {
        return Ok(Json(saved));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "prior_id")?;
    let entry = current(&tx, &v, pid, id)?;
    choice(
        &v,
        "status",
        &["reviewed", "entered_in_error", "needs_review"],
    )?;
    let show = v["display_on_chart"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to display existing work"))?;
    if show
        && (v["status"] != "reviewed"
            || entry["record_type"] != "procedure"
            || entry["tooth"] == "")
    {
        return Err(bad(
            "Only reviewed procedures with a tooth can appear on the odontogram",
        ));
    }
    let row = create(
        &tx,
        REVIEW,
        json!({"patient_id":pid,"request":request,"prior_id":id,"previous_id":v["last_review_id"],
 "status":v["status"],"display_on_chart":show,"reason":reason(&v)?}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
fn batch(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["source", "rows"])?;
    let source = migration::key(text(v, "source")?)?;
    let links = migration::links(c, &source)?;
    let source_rows = v["rows"]
        .as_array()
        .filter(|r| (1..=500).contains(&r.len()))
        .ok_or_else(|| bad("Choose 1 to 500 records"))?;
    let mut seen = BTreeSet::new();
    for item in list(c, ENTRY)?
        .iter()
        .filter(|i| i["import_source"] == source)
    {
        seen.insert((
            integer(item, "patient_id")?,
            text(item, "import_key")?.to_owned(),
        ));
    }
    let mut charts = BTreeMap::new();
    let mut entries = vec![];
    let mut counts = json!({"procedure":0,"note":0,"visit":0});
    for (i, r) in source_rows.iter().enumerate() {
        object(
            r,
            &[
                "external_id",
                "record_id",
                "record_type",
                "service_date",
                "source",
                "provider",
                "description",
                "code",
                "tooth",
                "surfaces",
                "body",
            ],
        )?;
        let key = migration::key(text(r, "record_id")?)?;
        let external = migration::key(text(r, "external_id")?)?;
        let link = links
            .get(&external)
            .ok_or_else(|| bad(&format!("Row {} · missing patient {external}", i + 2)))?;
        let pid = integer(link, "patient_id")?;
        let patient = record(c, "patients", pid)?;
        if !seen.insert((pid, key.clone())) {
            return Err(conflict(&format!(
                "History reference {key} already used for {external}"
            )));
        }
        let mut fields = r.clone();
        fields.as_object_mut().unwrap().remove("external_id");
        fields.as_object_mut().unwrap().remove("record_id");
        fields["reference"] = json!(key);
        let mut item = facts(c, pid, fields)
            .map_err(|e| ApiError(e.0, format!("Row {} · {external} / {key} · {}", i + 2, e.1)))?;
        item["import_source"] = json!(source);
        item["import_key"] = json!(key);
        let ty = text(&item, "record_type")?;
        counts[ty] = json!(counts[ty].as_u64().unwrap() + 1);
        entries.push(
            json!({"external_id":external,"name":patient["name"],"dob":patient["dob"],"item":item}),
        );
        charts.insert(pid, sha256_hex(&patient.to_string()));
    }
    Ok(
        json!({"source":source,"rows":entries,"counts":counts,"patients":charts.len(),"identity":sha256_hex(&json!(charts).to_string())}),
    )
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let q = batch(&c, &v)?;
    Ok(Json(
        json!({"review":q,"digest":sha256_hex(&q.to_string())}),
    ))
}
async fn apply(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["request_id", "plan", "digest", "confirm"])?;
    confirm(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let request = request(&v);
    if let Some(saved) = cashier::previous(&tx, BATCH, &request)? {
        return Ok(Json(saved));
    }
    let q = batch(&tx, &v["plan"])?;
    if v["digest"] != sha256_hex(&q.to_string()) {
        return Err(conflict(
            "History preview changed. Confirm the source and chart again.",
        ));
    }
    let mut records = vec![];
    for line in q["rows"].as_array().unwrap() {
        let item = create(&tx, ENTRY, line["item"].clone())?;
        records.push(json!({"patient_id":item["patient_id"],"id":item["id"],"external_id":line["external_id"],"record_id":item["import_key"]}))
    }
    let saved = create(
        &tx,
        BATCH,
        json!({"request":request,"source":q["source"],"items":records,"counts":q["counts"],"patients":q["patients"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
