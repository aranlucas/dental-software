//! A quick chart is a draft until an explicit, reviewed commit. Each line
//! goes through the ordinary finding or procedure validators. Buttons contain
//! practice defaults only, never patient identifiers or observation notes.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, optional, past_day};
pub(super) const RECORDS: &[&str] = &["chart_buttons", "chart_sessions"];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/chairside.js",
            asset("text/javascript", include_str!("../static/chairside.js")),
        )
        .route(
            "/chairside.css",
            asset("text/css", include_str!("../static/chairside.css")),
        )
        .route("/api/care/chart-buttons", post(button))
        .route("/api/care/chart-buttons/{id}/archive", post(archive))
        .route("/api/care/quick-chart/preview", post(preview))
        .route("/api/care/quick-chart", post(commit))
}
const FINDINGS: &[&str] = &[
    "present",
    "missing",
    "unerupted",
    "implant",
    "caries",
    "restoration",
    "fracture",
    "other",
];
fn lines(v: &Value, max: usize) -> ApiResult<&Vec<Value>> {
    v["lines"]
        .as_array()
        .filter(|a| (1..=max).contains(&a.len()))
        .ok_or_else(|| bad(&format!("Choose between 1 and {max} entries")))
}
/// Require a billing code and explicit fee for each planned service. Use the
/// same catalog version and timing as single-entry charting.
fn procedure(c: &Connection, line: &Value) -> ApiResult<Value> {
    choice(line, "status", &["planned", "existing", "referred"])?;
    let fee = integer(line, "fee_cents")?;
    let status = text(line, "status")?;
    if !(0..=100_000_000).contains(&fee) || (status != "planned" && fee != 0) {
        return Err(bad(
            "Enter a valid fee for planned work. Existing or referred work has no fee.",
        ));
    }
    let priority = integer(line, "priority")?;
    if !(1..=9).contains(&priority) {
        return Err(bad("Choose a priority between 1 and 9"));
    }
    let code = text(line, "code")?;
    let title = text(line, "description")?;
    if code.len() > 60 || title.len() > 500 || code.chars().any(char::is_control) {
        return Err(bad("Use a short code and description"));
    }
    let mut v = json!({"code":code,"description":title,"priority":priority,"status":status,"fee_cents":fee});
    if !line["catalog_version_id"].is_null() {
        let id = integer(line, "catalog_version_id")?;
        v["catalog_version_id"] = json!(id);
        procedure_catalog::prepare(c, &mut v)?;
        if v["catalog_source"]["description"] != title {
            return Err(conflict(
                "The procedure description differs from the selected catalog entry",
            ));
        }
    }
    Ok(v)
}
async fn button(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(&v, &["name", "category", "lines"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let title = text(&v, "name")?;
    let category = optional(&v, "category")?;
    if title.len() > 80 || category.len() > 60 {
        return Err(bad(
            "Keep button names within 80 bytes and categories within 60",
        ));
    }
    if list(&tx, "chart_buttons")?.iter().any(|b| {
        b["status"] == "active"
            && b["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(title))
    }) {
        return Err(conflict("This chart button is already in use"));
    }
    let mut steps = vec![];
    for item in lines(&v, 12)? {
        match text(item, "kind")? {
            "finding" => {
                object(item, &["kind", "finding"])?;
                choice(item, "finding", FINDINGS)?;
            }
            "procedure" => {
                object(
                    item,
                    &[
                        "kind",
                        "status",
                        "code",
                        "description",
                        "fee_cents",
                        "priority",
                        "catalog_version_id",
                    ],
                )?;
                procedure(&tx, item)?;
            }
            _ => return Err(bad("Choose a finding or a procedure")),
        }
        let mut step = item.clone();
        normalize(&mut step);
        if steps.contains(&step) {
            return Err(bad("Remove repeated defaults from this button"));
        }
        steps.push(step);
    }
    let out = create(
        &tx,
        "chart_buttons",
        json!({"name":title,"category":category,"lines":steps,"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
async fn archive(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = record(&tx, "chart_buttons", id)?;
    workflow::check_revision(&item, &v)?;
    if item["status"] != "active" {
        return Err(conflict("Already archived"));
    }
    workflow::transition(
        &tx,
        "chart_buttons",
        &mut item,
        json!({"status":"archived","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(item))
}
fn surface_key(raw: &str) -> String {
    let mut s = raw.chars().collect::<Vec<_>>();
    s.sort_unstable();
    s.into_iter().collect()
}
fn duplicate_key(line: &Value) -> Value {
    json!([
        line["tooth"],
        surface_key(line["surfaces"].as_str().unwrap_or("")),
        line["code"].as_str().unwrap_or("").to_ascii_uppercase(),
        line["finding"],
        line["status"]
    ])
}
fn prepare(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["patient_id", "provider", "observed_date", "lines"])?;
    let pid = integer(v, "patient_id")?;
    let p = record(c, "patients", pid)?;
    let day = past_day(v, "observed_date")?;
    let provider = optional(v, "provider")?;
    if provider.len() > 140 {
        return Err(bad("Enter a provider name of at most 140 bytes"));
    }
    let catalog = list(c, "providers")?;
    if !provider.is_empty()
        && !catalog.is_empty()
        && !catalog
            .iter()
            .any(|p| p["active"] != false && p["name"] == provider)
    {
        return Err(bad("Choose an active provider"));
    }
    let findings = list(c, "tooth_findings")?;
    let superseded = findings
        .iter()
        .filter_map(|f| f["supersedes_id"].as_i64())
        .collect::<BTreeSet<_>>();
    let mut prepared: Vec<Value> = vec![];
    let mut scopes = BTreeSet::new();
    let mut total = 0;
    let mut keys = BTreeMap::new();
    let mut duplicates = vec![];
    for (index, input) in lines(v, 100)?.iter().enumerate() {
        let tooth = optional(input, "tooth")?;
        let surfaces = optional(input, "surfaces")?;
        let mut seen = BTreeSet::new();
        if (!tooth.is_empty() && !teeth::universal(tooth))
            || (tooth.is_empty() && !surfaces.is_empty())
            || !surfaces
                .chars()
                .all(|ch| "MODBLFI".contains(ch) && seen.insert(ch))
        {
            return Err(bad(
                "Use a valid Universal tooth and unique surfaces. Whole-mouth entries have no surfaces.",
            ));
        }
        scopes.insert(tooth);
        let mut link = Value::Null;
        let (kind, mut row) = match text(input, "kind")? {
            "finding" => {
                object(input, &["kind", "tooth", "surfaces", "finding", "note"])?;
                choice(input, "finding", FINDINGS)?;
                let note = optional(input, "note")?;
                if note.len() > 2000 {
                    return Err(bad("Keep each finding note within 2,000 bytes"));
                }
                (
                    "tooth_findings",
                    json!({"observed_date":day,"finding":text(input,"finding")?,"note":note}),
                )
            }
            "procedure" => {
                object(
                    input,
                    &[
                        "kind",
                        "tooth",
                        "surfaces",
                        "code",
                        "description",
                        "catalog_version_id",
                        "priority",
                        "status",
                        "fee_cents",
                        "finding_id",
                        "finding_line",
                    ],
                )?;
                let mut item = procedure(c, input)?;
                if !input["finding_id"].is_null() {
                    let id = integer(input, "finding_id")?;
                    let f = on_patient(c, pid, "tooth_findings", id)?;
                    if f["tooth"] != tooth
                        || superseded.contains(&id)
                        || !input["finding_line"].is_null()
                    {
                        return Err(conflict("Choose one current finding for the same tooth"));
                    }
                    link = json!({"id":id});
                } else if !input["finding_line"].is_null() {
                    let ix = usize::try_from(integer(input, "finding_line")?)
                        .map_err(|_| bad("Invalid finding line"))?;
                    if !prepared.get(ix).is_some_and(|r| {
                        r["kind"] == "tooth_findings" && r["entry"]["tooth"] == tooth
                    }) {
                        return Err(bad("Link a preceding finding on the same tooth"));
                    }
                    link = json!({"index":ix});
                }
                total += integer(&item, "fee_cents")?;
                item["provider"] = json!(provider);
                ("procedures", item)
            }
            _ => return Err(bad("Unknown chart entry")),
        };
        row["patient_id"] = json!(pid);
        row["tooth"] = json!(tooth);
        row["surfaces"] = json!(surfaces);
        defaults(kind, &mut row);
        validate(c, kind, &row, 0)?;
        let key = duplicate_key(&row).to_string();
        if let Some(prior) = keys.insert(key, index) {
            duplicates.push(json!({"index":index,"other_line":prior}));
        }
        prepared.push(json!({"kind":kind,"entry":row,"finding":link}));
    }
    let mut current = vec![];
    for item in findings
        .into_iter()
        .filter(|f| f["id"].as_i64().is_some_and(|id| !superseded.contains(&id)))
        .chain(list(c, "procedures")?)
    {
        if item["patient_id"] != pid || !scopes.contains(item["tooth"].as_str().unwrap_or("")) {
            continue;
        }
        let key = duplicate_key(&item).to_string();
        if let Some(index) = keys.get(&key) {
            duplicates.push(json!({"index":index,"existing_id":item["id"]}));
        }
        // Include only clinical chart context, without pricing inputs or other
        // hidden evidence from the underlying record.
        current.push(json!({"id":item["id"],"tooth":item["tooth"],"surfaces":item["surfaces"],"status":item["status"],"finding":item["finding"],"code":item["code"]}));
    }
    let review = list(c, "health_reviews")?
        .into_iter()
        .rfind(|r| r["patient_id"] == pid);
    Ok(
        json!({"patient_id":pid,"patient_name":p["name"],"provider":provider,"observed_date":day,
        "medical_alerts":p["medical_alerts"],"medical_snapshot":medical::context(c,pid)?,"health_review_id":review.map(|h|h["id"].clone()),"lines":prepared,"current":current,
        "duplicates":duplicates,"total_cents":total}),
    )
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    Ok(Json(prepare(&c, &v)?))
}
async fn commit(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "request_id",
            "draft",
            "expected",
            "allow_duplicates",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad(
            "Review this patient and the chart entries before saving",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let req = json!({"request_id":v["request_id"],"draft":v["draft"],"allow_duplicates":v["allow_duplicates"]});
    if let Some(session) = cashier::previous(&tx, "chart_sessions", &req)? {
        return Ok((StatusCode::OK, Json(session)));
    }
    let review = prepare(&tx, &v["draft"])?;
    if review != v["expected"] {
        return Err(conflict(
            "The chart or health history changed. Review this draft again.",
        ));
    }
    if !review["duplicates"].as_array().unwrap().is_empty() && v["allow_duplicates"] != true {
        return Err(conflict(
            "Check the repeated entries and confirm that each is intentional.",
        ));
    }
    let mut saved: Vec<Value> = vec![];
    for line in review["lines"].as_array().unwrap() {
        let kind = text(line, "kind")?;
        let item = insert(&tx, kind, line["entry"].clone())?;
        let finding = if let Some(index) = line["finding"]["index"].as_u64() {
            saved[index as usize]["id"].clone()
        } else {
            line["finding"]["id"].clone()
        };
        saved.push(json!({"kind":kind,"id":item["id"],"finding_id":finding,"tooth":item["tooth"],"surfaces":item["surfaces"]}));
    }
    let session = create(
        &tx,
        "chart_sessions",
        json!({"patient_id":review["patient_id"],"request":req,"entries":saved,"health_review_id":review["health_review_id"],"medical_snapshot":review["medical_snapshot"],
        "observed_date":review["observed_date"],"provider":review["provider"],"total_cents":review["total_cents"],"duplicates":review["duplicates"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(session)))
}
