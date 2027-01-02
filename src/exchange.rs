//! Local dental and professional claim validation and test-mode file preparation.
//! No clearinghouse endpoint, credentials or transmission live here.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, transition};
mod coding;
mod encode;
mod estimate;
mod line;
pub(crate) mod professional;
mod status;
mod supplement;
pub(super) mod validation;
pub(super) const PROFILE: &str = "exchange_profiles";
const DETAIL: &str = "claim_file_details";
pub(super) const FILE: &str = "claim_files";
pub(super) const GLOBAL: &[&str] = &[PROFILE, FILE];
pub(super) const RECORDS: &[&str] = &[
    PROFILE,
    DETAIL,
    FILE,
    estimate::FILE_KIND,
    estimate::DETAIL_KIND,
    status::KIND,
];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(estimate::routes())
        .merge(status::routes())
        .route(
            "/professional.js",
            asset("text/javascript", include_str!("../static/professional.js")),
        )
        .route(
            "/exchange.js",
            asset("text/javascript", include_str!("../static/exchange.js")),
        )
        .route(
            "/exchange.css",
            asset("text/css", include_str!("../static/exchange.css")),
        )
        .route("/api/exchange/queue", get(queue))
        .route("/api/exchange/profiles", post(profile))
        .route("/api/exchange/details", post(details))
        .route("/api/exchange/preview", post(preview))
        .route("/api/exchange/prepare", post(prepare))
        .route("/api/exchange/files/{id}", get(content))
        .route("/api/exchange/files/{id}/status", post(status))
}

fn latest<'a>(all: &'a [Value], key: &str, id: &Value) -> Option<&'a Value> {
    all.iter().rfind(|v| &v[key] == id)
}
fn same_revision(input: &Value, prior: Option<&Value>) -> ApiResult<()> {
    if prior.map(|p| &p["id"]).unwrap_or(&Value::Null) != &input["last_id"] {
        return Err(conflict(
            "File information changed. Reopen the claim or payer settings.",
        ));
    }
    Ok(())
}
async fn profile(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["plan_id", "last_id", "values", "confirm", "format"])?;
    if v["confirm"] != true {
        return Err(bad("Verify the fictional payer and provider settings"));
    }
    validation::profile(&v["values"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let plan = record(&tx, "insurance_plans", integer(&v, "plan_id")?)?;
    let format = if plan["is_medical"] == true {
        "837P"
    } else {
        "837D"
    };
    if v.get("format").map_or(format == "837P", |f| f != format) {
        return Err(bad(
            "Confirm the correct dental or professional file type for this plan.",
        ));
    }
    same_revision(&v, latest(&list(&tx, PROFILE)?, "plan_id", &v["plan_id"]))?;
    let result = create(
        &tx,
        PROFILE,
        json!({"plan_id":plan["id"],"format":format,"carrier":plan["carrier"],"plan_name":plan["plan_name"],"last_id":v["last_id"],"values":v["values"]}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}

fn active(files: &[Value], claim_id: i64) -> Option<&Value> {
    files.iter().rfind(|f| {
        f["status"] == "prepared"
            && f["claims"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == claim_id))
    })
}
pub(super) fn reserved(c: &Connection, claim_id: i64) -> ApiResult<bool> {
    Ok(active(&list(c, FILE)?, claim_id).is_some())
}
struct Context {
    evidence: evidence::Registry,
    profiles: Vec<Value>,
    details: Vec<Value>,
    activities: Vec<Value>,
    files: Vec<Value>,
    devices: Vec<Value>,
    coding: Vec<Value>,
    statuses: supplement::Statuses,
}
impl Context {
    fn new(c: &Connection) -> ApiResult<Self> {
        Ok(Self {
            evidence: evidence::Registry::load(c)?,
            profiles: list(c, PROFILE)?,
            details: list(c, DETAIL)?,
            activities: list(c, "claim_activities")?,
            files: list(c, FILE)?,
            devices: list(c, "prostheses")?,
            coding: list(c, diagnosis::REVIEW)?,
            statuses: supplement::Statuses::load(c)?,
        })
    }
    // A rejected, unpaid transaction can be corrected in another test file.
    // The original submission and every previous response stay in history.
    fn retry(&self, claim: &Value) -> bool {
        claim["status"] == "submitted"
            && claim["payment_id"].is_null()
            && claim["outcome_id"].is_null()
            && claim["exchange_file_id"].is_i64()
            && latest(&self.activities, "claim_id", &claim["id"])
                .is_some_and(|x| x["open_issue"] == "rejected")
    }
    fn source(&self, c: &Connection, claim: &Value) -> ApiResult<Value> {
        if !matches!(claim["status"].as_str(), Some("draft" | "ready")) && !self.retry(claim) {
            return Err(conflict("Use an open draft or ready claim"));
        }
        let patient = record(c, "patients", integer(claim, "patient_id")?)?;
        let plan = record(c, "insurance_plans", integer(claim, "plan_id")?)?;
        let medical = claim["plan_snapshot"]["is_medical"] == true;
        if (plan["is_medical"] == true) != medical {
            return Err(conflict(
                "The plan type changed. Review the original claim.",
            ));
        }
        if plan["carrier"] != claim["plan_snapshot"]["carrier"]
            || plan["plan_name"] != claim["plan_snapshot"]["plan_name"]
        {
            return Err(conflict(
                "Payer or plan name changed. Review the frozen claim.",
            ));
        }
        let mut packet = revenue::claim_packet(c, claim, &self.activities)?;
        let review = self.evidence.for_file(c, claim)?;
        if review["paired"] == true && self.profile(claim)?["id"] != review["profile_id"] {
            return Err(conflict(
                "The test payer changed. Remove and review the 275 link in Claim attachments.",
            ));
        }
        if !review.is_null() {
            packet["support"] = review;
        }
        if medical {
            professional::attach(c, &mut packet)?;
        } else {
            line::attach(&self.devices, &mut packet)?;
            self.statuses.attach(&mut packet)?;
        }
        coding::attach(&self.coding, &mut packet)?;
        let assessment = &packet["coordination"]["assessment"];
        let count = assessment["ordinal"].as_u64().unwrap_or(1) as usize;
        let mut prior = vec![];
        for (i, payer) in assessment["coverage"]
            .as_array()
            .into_iter()
            .flatten()
            .take(count - 1)
            .enumerate()
        {
            let paid = assessment["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| integer(&l["prior"][i]["amounts"], "payment_cents"))
                .collect::<ApiResult<Vec<_>>>()?
                .iter()
                .sum::<i64>();
            if paid > integer(&packet, "total_cents")? {
                return Err(bad("Review earlier overpayments manually"));
            }
            let mut p = payer.clone();
            p["paid_cents"] = json!(paid);
            prior.push(p)
        }
        validation::validate_source(&packet, &prior)?;
        for attachment in packet["attachments"].as_array().into_iter().flatten() {
            let d = workflow::on_patient(
                c,
                integer(claim, "patient_id")?,
                "documents",
                integer(attachment, "document_id")?,
            )?;
            if d["revision"] != attachment["revision"] {
                return Err(conflict(
                    "An attachment changed. Review it in the claim worklist.",
                ));
            }
        }
        let contact = json!({"given":patient["first_name"],"family":patient["last_name"],"street":patient["address"],"city":patient["city"],"region":patient["region"],"zip":patient["postal_code"]});
        Ok(
            json!({"packet":packet,"prior":prior,"contact":contact,"resubmission_of":claim["exchange_file_id"],"plan_id":claim["plan_id"],"last_activity_id":latest(&self.activities,"claim_id",&claim["id"]).map(|v|&v["id"])}),
        )
    }
    fn profile(&self, claim: &Value) -> ApiResult<&Value> {
        let profile = latest(&self.profiles, "plan_id", &claim["plan_id"])
            .ok_or_else(|| bad("An administrator must add a payer profile"))?;
        if (profile["format"] == "837P") != (claim["plan_snapshot"]["is_medical"] == true)
            || profile["carrier"] != claim["plan_snapshot"]["carrier"]
            || profile["plan_name"] != claim["plan_snapshot"]["plan_name"]
        {
            return Err(conflict("Update this payer profile"));
        }
        Ok(profile)
    }
    fn entry(&self, c: &Connection, claim: &Value) -> ApiResult<Value> {
        let source = self.source(c, claim)?;
        let signature = sha256_hex(&source.to_string());
        let detail = latest(&self.details, "claim_id", &claim["id"]);
        let current = detail.filter(|d| d["source_digest"] == signature);
        let mut issues = vec![];
        if claim["status"] != "ready" && !self.retry(claim) {
            issues.push("Mark the draft ready in the claim worklist".to_string())
        }
        if let Err(e) = self.profile(claim) {
            issues.push(e.1)
        }
        if current.is_none() {
            issues.push(
                if detail.is_some() {
                    "Data changed. Review claim details again."
                } else {
                    "Review patient, subscriber and service codes"
                }
                .into(),
            )
        }
        if let Some(file) = active(&self.files, integer(claim, "id")?) {
            issues.push(format!("In prepared file #{}", file["control"]))
        }
        Ok(
            json!({"claim_id":claim["id"],"patient_id":claim["patient_id"],"source":source,"source_digest":signature,
    "profile_id":self.profile(claim).ok().map(|p|&p["id"]),"last_id":detail.map(|v|&v["id"]),"values":detail.map(|v|&v["values"]),"issues":issues}),
        )
    }
    fn batch(&self, c: &Connection, items: &Value) -> ApiResult<Value> {
        let rows = items
            .as_array()
            .filter(|rows| (1..=50).contains(&rows.len()))
            .ok_or_else(|| bad("Select 1–50 ready claims for a test batch"))?;
        let mut used = BTreeSet::new();
        let mut profile = None;
        let mut snapshots = vec![];
        let mut total = 0;
        let mut lines = 0;
        for choice in rows {
            object(
                choice,
                &["claim_id", "source_digest", "last_id", "profile_id"],
            )?;
            let id = integer(choice, "claim_id")?;
            if !used.insert(id) {
                return Err(bad("Select a claim only once"));
            }
            let claim = record(c, "claims", id)?;
            let current = self.entry(c, &claim)?;
            if current["issues"] != json!([]) {
                return Err(conflict(&format!(
                    "Claim #{id} needs review before file preparation"
                )));
            }
            if ["source_digest", "last_id", "profile_id"]
                .iter()
                .any(|k| current[*k] != choice[*k])
            {
                return Err(conflict(
                    "Claim information changed. Refresh validation and review the file.",
                ));
            }
            if profile.is_some_and(|p: &Value| p["id"] != choice["profile_id"]) {
                return Err(bad("Select claims from a single payer profile"));
            }
            profile = Some(self.profile(&claim)?);
            let source = &current["source"];
            let values = &current["values"];
            validation::details(source, values)?;
            lines += source["packet"]["lines"].as_array().unwrap().len();
            total += integer(&claim, "total_cents")?;
            let mut snapshot = source.clone();
            limit_selection(&mut snapshot["packet"], values)?;
            // Keep billing review notes in the versioned staff detail only.
            let mut exported = values.clone();
            if snapshot["packet"]["professional"] == true {
                for line in exported["codes"].as_array_mut().into_iter().flatten() {
                    if let Some(fields) = line.as_object_mut() {
                        fields.remove("reason");
                    }
                }
            }
            snapshots
                .push(json!({"source":snapshot,"detail_id":choice["last_id"],"values":exported}));
        }
        if lines > 500 {
            return Err(bad("Choose no more than 500 service lines"));
        }
        let profile = profile.unwrap();
        validation::profile(&profile["values"])?;
        Ok(
            json!({"items":snapshots,"profile":profile,"total_cents":total,"line_count":lines,"claims":used}),
        )
    }
}
async fn queue(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let ctx = Context::new(&c)?;
    let mut rows = vec![];
    for claim in list(&c, "claims")?
        .iter()
        .filter(|x| matches!(x["status"].as_str(), Some("draft" | "ready")) || ctx.retry(x))
    {
        match ctx.entry(&c, claim) {
            Ok(item) => rows.push(item),
            Err(e)
                if matches!(
                    e.0,
                    StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY | StatusCode::NOT_FOUND
                ) =>
            {
                rows.push(
                    json!({"claim_id":claim["id"],"patient_id":claim["patient_id"],"issues":[e.1]}),
                )
            }
            Err(e) => return Err(e),
        }
    }
    Ok(Json(json!(rows)))
}
async fn details(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "claim_id",
            "patient_id",
            "last_id",
            "source_digest",
            "values",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Check the claim details before saving"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let ctx = Context::new(&tx)?;
    let claim_id = integer(&v, "claim_id")?;
    let claim = workflow::on_patient(&tx, integer(&v, "patient_id")?, "claims", claim_id)?;
    if active(&ctx.files, claim_id).is_some() {
        return Err(conflict("Retire the prepared file before revising a claim"));
    }
    same_revision(&v, latest(&ctx.details, "claim_id", &v["claim_id"]))?;
    let source = ctx.source(&tx, &claim)?;
    if sha256_hex(&source.to_string()) != v["source_digest"] {
        return Err(conflict(
            "Claim or patient data changed. Reopen the review.",
        ));
    }
    validation::details(&source, &v["values"])?;
    let result = create(&tx, DETAIL, v)?;
    tx.commit()?;
    Ok(Json(result))
}
pub(super) fn reserved_estimate(c: &Connection, id: i64) -> ApiResult<bool> {
    estimate::held(c, id)
}
fn limit_selection(packet: &mut Value, values: &Value) -> ApiResult<()> {
    coding::limit(packet, values);
    if packet.get("tooth_statuses").is_some() {
        packet["tooth_statuses"] = json!(supplement::selected(packet, values)?);
    }
    Ok(())
}
pub(super) fn next_control(c: &Connection) -> ApiResult<i64> {
    // All three file kinds are kept for the life of the database, including retirements.
    let n: i64 = c.query_row(
        "SELECT COUNT(*)+1 FROM records WHERE kind IN (?1,?2,?3)",
        params![FILE, estimate::FILE_KIND, evidence::edi::FILE],
        |row| row.get(0),
    )?;
    if n > 999999999 {
        return Err(bad("No remaining control numbers"));
    }
    Ok(n)
}
fn stamp(batch: &mut Value, control: i64) {
    let now = Local::now();
    batch["date"] = json!(now.format("%Y%m%d").to_string());
    batch["time"] = json!(now.format("%H%M").to_string());
    batch["control"] = json!(control);
}
fn verify_stamp(batch: &mut Value, v: &Value) -> ApiResult<()> {
    let stamp = NaiveDateTime::parse_from_str(
        &format!("{}{}", text(v, "date")?, text(v, "time")?),
        "%Y%m%d%H%M",
    )
    .map_err(|_| bad("Missing file creation time"))?;
    let minutes = Local::now()
        .naive_local()
        .signed_duration_since(stamp)
        .num_minutes();
    if !(0..=30).contains(&minutes)
        || stamp.format("%Y%m%d").to_string() != v["date"]
        || stamp.format("%H%M").to_string() != v["time"]
    {
        return Err(conflict("Preview the file again before saving"));
    }
    batch["date"] = v["date"].clone();
    batch["time"] = v["time"].clone();
    Ok(())
}
fn verified_content(batch: &mut Value, v: &Value) -> ApiResult<String> {
    verify_stamp(batch, v)?;
    let data = encode::encode(batch)?;
    if sha256_hex(&data) != v["digest"] {
        return Err(conflict("File contents or control changed. Preview again."));
    }
    Ok(data)
}
fn assemble(c: &Connection, items: &Value) -> ApiResult<(Value, String)> {
    let ctx = Context::new(c)?;
    let mut batch = ctx.batch(c, items)?;
    stamp(&mut batch, next_control(c)?);
    let data = encode::encode(&batch)?;
    Ok((batch, data))
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["items"])?;
    let c = lock(&db)?;
    let (batch, data) = assemble(&c, &v["items"])?;
    Ok(Json(
        json!({"batch":batch,"data":data,"digest":sha256_hex(&data)}),
    ))
}
async fn prepare(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["items", "digest", "date", "time", "request_id", "confirm"],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm the reviewed fictional test file"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(item) = cashier::previous(&tx, FILE, &v)? {
        return Ok(Json(item));
    }
    let (mut batch, _) = assemble(&tx, &v["items"])?;
    let data = verified_content(&mut batch, &v)?;
    batch["content"] = json!(data);
    batch["status"] = json!("prepared");
    batch["events"] = json!([]);
    batch["digest"] = v["digest"].clone();
    batch["request"] = v;
    let result = create(&tx, FILE, batch)?;
    evidence::edi::prepare_for(&tx, &result)?;
    tx.commit()?;
    Ok(Json(result))
}
pub(super) fn verify_prepared(c: &Connection, file: &Value) -> ApiResult<()> {
    let mut context = Context::new(c)?;
    context.files.retain(|f| f["id"] != file["id"]);
    verify_batch(c, file, &context)
}
fn verify_batch(c: &Connection, file: &Value, context: &Context) -> ApiResult<()> {
    let verified = context.batch(c, &file["request"]["items"])?;
    if verified["items"] != file["items"]
        || verified["profile"] != file["profile"]
        || file["content"] != encode::encode(file)?
        || sha256_hex(file["content"].as_str().unwrap_or("")) != file["digest"]
    {
        return Err(conflict(
            "The prepared data changed. Retire this file and review the claims.",
        ));
    }
    Ok(())
}
async fn content(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let file = record(&c, FILE, id)?;
    let data = file["content"]
        .as_str()
        .ok_or_else(|| bad("File content unavailable"))?;
    if file["digest"] != sha256_hex(data) {
        return Err(conflict("File integrity check failed"));
    }
    Ok(Json(json!({"data":data,"digest":file["digest"]})))
}
async fn status(
    State(db): State<Db>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["target", "revision", "note", "confirm", "attachments"],
    )?;
    choice(&v, "target", &["recorded", "retired"])?;
    let note = text(&v, "note")?;
    if v["confirm"] != true || note.len() > 150 {
        return Err(bad(
            "Confirm with a reference or reason of up to 150 characters",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut file = record(&tx, FILE, id)?;
    check_revision(&file, &v)?;
    if file["status"] != "prepared" {
        return Err(conflict("Choose an active prepared file"));
    }
    let event = json!({"status":v["target"],"note":note});
    transition(&tx, FILE, &mut file, event)?;
    if v["target"] == "recorded" {
        if list(&tx, "claim_batches")?.iter().any(|item| {
            item["reference"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(note))
        }) {
            return Err(conflict("This batch reference already exists"));
        }
        let context = Context::new(&tx)?;
        verify_batch(&tx, &file, &context)?;
        evidence::edi::record_for(&tx, &file, &v)?;
        let mut packets = vec![];
        for item in file["items"].as_array().unwrap() {
            let packet = &item["source"]["packet"];
            let id = integer(packet, "claim_id")?;
            let current = record(&tx, "claims", id)?;
            let mut claim = if context.retry(&current) {
                if item["source"]["resubmission_of"] != current["exchange_file_id"] {
                    return Err(conflict("This test claim has already been resubmitted"));
                }
                create(
                    &tx,
                    "claim_activities",
                    json!({"claim_id":id,"patient_id":current["patient_id"],
              "kind":"resubmitted","open_issue":"resubmitted","claim_status":"submitted","attachments":[],
              "prior_id":item["source"]["last_activity_id"],"reference":note,"exchange_file_id":file["id"],
              "follow_up":Local::now().date_naive(),"note":format!("Corrected test file after rejection of file #{}",current["exchange_file_id"])}),
                )?;
                audit(&tx, "claim_resubmitted", "claims", id)?;
                current
            } else {
                finance::set_status(&tx, id, "submitted")?
            };
            claim["exchange_file_id"] = file["id"].clone();
            claim["export_codes"] = item["values"]["codes"].clone();
            save(&tx, "claims", id, &claim)?;
            packets.push(packet);
        }
        create(
            &tx,
            "claim_batches",
            json!({"reference":note,"status":"submitted","claims":packets,"total_cents":file["total_cents"],"delivery":"manual test record","exchange_file_id":id,"count":packets.len()}),
        )?;
    } else {
        evidence::edi::retire_for(&tx, &file, note)?;
    }
    tx.commit()?;
    Ok(Json(file))
}
