//! Staged migration of fictional demographic and family data. A source
//! patient key is permanent. Linking never changes an existing chart.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, optional};
mod balances;
mod care;
pub(crate) use care::RUNS as CARE_RUNS;
const BATCH: &str = "patient_imports";
pub(super) const LINK: &str = "patient_source_ids";
pub(super) const RECORDS: &[&str] = &[
    BATCH,
    LINK,
    balances::OPENINGS,
    balances::CHANGES,
    care::RUNS,
    prior::BATCH,
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(balances::routes())
        .merge(care::routes())
        .route(
            "/import-model.js",
            asset("text/javascript", include_str!("../static/import-model.js")),
        )
        .route(
            "/migration.js",
            asset("text/javascript", include_str!("../static/migration.js")),
        )
        .route(
            "/migration.css",
            asset("text/css", include_str!("../static/migration.css")),
        )
        .route("/api/migration/scan", post(scan))
        .route("/api/migration/preview", post(preview))
        .route("/api/migration/apply", post(commit))
}
pub(super) const KEYS: &[&str] = &[
    "external_id",
    "guarantor_id",
    "name",
    "first_name",
    "last_name",
    "preferred_name",
    "dob",
    "phone",
    "email",
    "address",
    "address2",
    "city",
    "region",
    "postal_code",
    "home_phone",
    "work_phone",
    "mobile_phone",
    "language",
    "contact_preference",
    "recall_preference",
    "primary_provider",
    "secondary_provider",
    "status",
];
pub(super) fn key(s: &str) -> ApiResult<String> {
    let value = s.trim();
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"-_. /:".contains(&x))
    {
        return Err(bad(
            "Use 1–64 letters, numbers, spaces or - _ . / : for each source and identifier",
        ));
    }
    Ok(value.to_ascii_uppercase())
}
fn value<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}
pub(super) fn clean(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, KEYS)?;
    let mut patient = json!({});
    for &k in KEYS {
        let s = optional(v, k)?;
        if s.is_empty() || matches!(k, "external_id" | "guarantor_id") {
            continue;
        }
        if s.len() > 500 || s.chars().any(char::is_control) {
            return Err(bad(&format!(
                "Check {k}. Use a single line of up to 500 bytes."
            )));
        }
        patient[k] = json!(s)
    }
    if value(&patient, "name").is_empty() {
        patient["name"] = json!(format!(
            "{} {}",
            text(&patient, "first_name")?,
            text(&patient, "last_name")?
        ))
    }
    if let Some(s) = patient["dob"].as_str() {
        canonical_day(s).map_err(|_| bad("Use YYYY-MM-DD for date of birth"))?;
    }
    if let Some(s) = patient["status"].as_str() {
        patient["status"] = json!(s.to_ascii_lowercase());
    }
    if let Some(email) = patient["email"].as_str()
        && (!email
            .split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !b.contains('@'))
            || email.contains(char::is_whitespace))
    {
        return Err(bad("Check the email address"));
    }
    defaults("patients", &mut patient);
    validate(c, "patients", &patient, 0)?;
    Ok(patient)
}
pub(super) fn links(c: &Connection, source: &str) -> ApiResult<BTreeMap<String, Value>> {
    let mut map = BTreeMap::new();
    for item in list(c, LINK)?.into_iter().filter(|x| x["source"] == source) {
        let id = text(&item, "external_id")?.to_string();
        if map.insert(id, item).is_some() {
            return Err(conflict("A source identifier has conflicting links"));
        }
    }
    Ok(map)
}
struct Identity {
    names: Vec<String>,
    contact: Vec<String>,
}
impl Identity {
    fn of(p: &Value) -> Self {
        let mut contact = ["phone", "mobile_phone", "home_phone", "work_phone"]
            .into_iter()
            .filter_map(|k| patient_matches::phone_key(value(p, k)))
            .collect::<Vec<_>>();
        let email = value(p, "email");
        if !email.is_empty() {
            contact.push(email.to_lowercase())
        }
        Self {
            names: patient_matches::names(
                value(p, "name"),
                value(p, "first_name"),
                value(p, "last_name"),
                value(p, "preferred_name"),
            ),
            contact,
        }
    }
    fn hits(&self, other: &Self) -> (bool, bool) {
        (
            self.names.iter().any(|s| other.names.contains(s)),
            self.contact.iter().any(|s| other.contact.contains(s)),
        )
    }
}
fn candidate(p: &Value, other: &Value, locked: bool, name: bool, contact: bool) -> Value {
    let dob = value(p, "dob");
    let prior = value(other, "dob");
    let same_dob = !dob.is_empty() && dob == prior;
    let reasons = [
        (name, "name"),
        (contact, "shared contact"),
        (same_dob, "date of birth"),
        (
            !dob.is_empty() && !prior.is_empty() && !same_dob,
            "different birth date",
        ),
        (locked, "already mapped"),
    ]
    .into_iter()
    .filter_map(|(flag, n)| flag.then_some(n))
    .collect::<Vec<_>>();
    json!({"patient_id":other["id"],"name":other["name"],"dob":other["dob"],"status":other["status"],"guarantor_id":other["guarantor_id"],"reasons":reasons,
    "can_link":patient_matches::name_key(value(p,"name"))==patient_matches::name_key(value(other,"name"))&&same_dob&&!locked,"fingerprint":sha256_hex(&other.to_string())})
}
fn input(v: &Value) -> ApiResult<&Vec<Value>> {
    v["rows"]
        .as_array()
        .filter(|a| (1..=500).contains(&a.len()))
        .ok_or_else(|| bad("Use 1–500 patient rows per import"))
}
fn parent(v: &Value, id: &str) -> ApiResult<String> {
    let s = optional(v, "guarantor_id")?;
    if s.is_empty() {
        return Ok(String::new());
    }
    let head = key(s)?;
    Ok(if head == id { String::new() } else { head })
}
fn describe(c: &Connection, v: &Value) -> ApiResult<Value> {
    let source = key(text(v, "source")?)?;
    let rows = input(v)?;
    let patients = list(c, "patients")?;
    let links = links(c, &source)?;
    let linked = links
        .values()
        .filter_map(|v| v["patient_id"].as_i64())
        .collect::<BTreeSet<_>>();
    let mut ids = BTreeMap::new();
    for row in rows {
        object(row, KEYS)?;
        let id = key(text(row, "external_id")?)?;
        if ids
            .insert(
                id.clone(),
                !value(row, "guarantor_id").is_empty()
                    && !id.eq_ignore_ascii_case(value(row, "guarantor_id")),
            )
            .is_some()
        {
            return Err(bad(&format!("Duplicate source identifier {id}")));
        }
    }
    let cleaned = rows.iter().map(|v| clean(c, v)).collect::<Vec<_>>();
    // Precompute contact and spelling keys once for both sides of the scan.
    let known = patients
        .iter()
        .map(|p| (p, Identity::of(p)))
        .collect::<Vec<_>>();
    let batch = cleaned
        .iter()
        .map(|p| p.as_ref().ok().map(Identity::of))
        .collect::<Vec<_>>();
    let mut data = vec![];
    for (i, row) in rows.iter().enumerate() {
        let id = key(text(row, "external_id")?)?;
        let head = parent(row, &id)?;
        let mut errors = vec![];
        let mut candidates = vec![];
        let mut peers = vec![];
        let mut existing = Value::Null;
        let mut parent_chart = Value::Null;
        let action;
        match &cleaned[i] {
            Err(e) => {
                errors.push(e.1.clone());
                action = "skip"
            }
            Ok(p) => {
                if !head.is_empty() {
                    if ids.get(&head) == Some(&true) {
                        errors.push("The guarantor must be a family head".to_string())
                    }
                    if !ids.contains_key(&head) && !links.contains_key(&head) {
                        errors.push(format!("Unknown guarantor {head}"))
                    }
                    if let Some(link) = links.get(&head) {
                        let chart = record(c, "patients", integer(link, "patient_id")?)?;
                        if !chart["guarantor_id"].is_null() {
                            errors.push(format!("{head} is already a dependent"))
                        }
                        parent_chart = json!({"name":chart["name"],"id":chart["id"],"dob":chart["dob"],"fingerprint":sha256_hex(&chart.to_string())});
                    }
                }
                if let Some(link) = links.get(&id) {
                    let other = record(c, "patients", integer(link, "patient_id")?)?;
                    let unchanged = link["row_digest"] == sha256_hex(&row.to_string());
                    existing = json!({"name":other["name"],"dob":other["dob"],"patient_id":other["id"],"guarantor_id":other["guarantor_id"],"same_input":unchanged,"fingerprint":sha256_hex(&other.to_string())});
                    action = if !errors.is_empty() {
                        "skip"
                    } else if unchanged {
                        "reuse"
                    } else {
                        "review"
                    };
                } else {
                    let identity = batch[i].as_ref().unwrap();
                    for (other, keys) in &known {
                        let (name, contact) = identity.hits(keys);
                        if name || contact {
                            candidates.push(candidate(
                                p,
                                other,
                                linked.contains(&integer(other, "id")?),
                                name,
                                contact,
                            ));
                        }
                    }
                    candidates.sort_by_key(|a| a["can_link"] != true);
                    candidates.truncate(25);
                    for (j, q) in cleaned.iter().enumerate() {
                        if i == j {
                            continue;
                        }
                        if let Ok(q) = q {
                            let (name, contact) = identity.hits(batch[j].as_ref().unwrap());
                            if !name && !contact {
                                continue;
                            }
                            peers.push(json!({"external_id":rows[j]["external_id"],"name":q["name"],"same_name":name}));
                            if peers.len() == 10 {
                                break;
                            }
                        }
                    }
                    action = if !errors.is_empty() {
                        "skip"
                    } else if candidates.is_empty() && peers.is_empty() {
                        "create"
                    } else {
                        "review"
                    };
                }
            }
        }
        let name = cleaned[i]
            .as_ref()
            .map(|x| &x["name"])
            .unwrap_or(&Value::Null);
        data.push(json!({"index":i,"external_id":id,"guarantor_id":head,"name":name,"dob":row["dob"],"default":action,"existing":existing,
    "parent_chart":parent_chart,"candidates":candidates,"peers":peers,"errors":errors}));
    }
    let digest = sha256_hex(&json!([source, rows, data]).to_string());
    Ok(json!({"source":source,"digest":digest,"rows":data}))
}
async fn scan(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["source", "rows"])?;
    let c = lock(&db)?;
    Ok(Json(describe(&c, &v)?))
}
struct Batch {
    summary: Value,
    items: Vec<Value>,
}
fn stage(c: &Connection, v: &Value) -> ApiResult<Batch> {
    object(v, &["source", "rows", "digest", "decisions"])?;
    let report = describe(c, v)?;
    if report["digest"] != v["digest"] {
        return Err(conflict(
            "The file, households or candidate records changed. Scan again.",
        ));
    }
    let source = text(&report, "source")?;
    let data = input(v)?;
    let reports = input(&report)?;
    let choices = v["decisions"]
        .as_array()
        .filter(|a| a.len() == data.len())
        .ok_or_else(|| bad("Choose an action for every patient"))?;
    let previous = links(c, source)?;
    let mut assigned = BTreeMap::new();
    let mut targets = BTreeSet::new();
    for (id, item) in &previous {
        let p = integer(item, "patient_id")?;
        assigned.insert(id.clone(), p);
        targets.insert(p);
    }
    let mut items = vec![];
    let mut totals = json!({"create":0,"link":0,"reuse":0,"skip":0,"dependents":0});
    let mut details = vec![];
    // Create heads and resolve links first, so dependents may precede them in the source.
    for dependents in [false, true] {
        for (i, r) in reports.iter().enumerate() {
            let head = value(r, "guarantor_id");
            if dependents == head.is_empty() {
                continue;
            }
            let d = &choices[i];
            object(d, &["action", "patient_id", "reason"])?;
            let id = text(r, "external_id")?;
            let action = text(d, "action")?;
            if !matches!(action, "create" | "link" | "skip" | "reuse") {
                return Err(bad("Resolve every possible match first"));
            }
            totals[action] = json!(totals[action].as_u64().unwrap() + 1);
            if action == "skip" {
                // A dependent must not attach to a disputed link that was skipped in this batch.
                assigned.remove(id);
                continue;
            }
            if !d["patient_id"].is_null() && action != "link" {
                return Err(bad("Choose a chart only when linking"));
            }
            if r["errors"] != json!([]) {
                return Err(bad(&format!("Resolve or skip {id} before importing")));
            }
            let reason = optional(d, "reason")?;
            if reason.len() > 240 || r["default"] == "review" && reason.len() < 3 {
                return Err(bad(&format!(
                    "Record why you selected this match action for {id}"
                )));
            }
            let guarantor = if head.is_empty() {
                None
            } else {
                let parent = assigned.get(head).copied().ok_or_else(|| {
                    bad(&format!(
                        "{id} needs an imported or linked guarantor {head}"
                    ))
                })?;
                if !record(c, "patients", parent)?["guarantor_id"].is_null() {
                    return Err(conflict("A selected guarantor is not a family head"));
                }
                Some(parent)
            };
            if action != "reuse" && assigned.contains_key(id) {
                return Err(conflict("A source ID can only map to one chart"));
            }
            let target = match action {
                "create" => {
                    let mut patient = clean(c, &data[i])?;
                    patient["guarantor_id"] = json!(guarantor);
                    integer(&insert(c, "patients", patient)?, "id")?
                }
                "link" => {
                    let n = integer(d, "patient_id")?;
                    if !r["candidates"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|x| x["patient_id"] == n && x["can_link"] == true)
                        || targets.contains(&n)
                    {
                        return Err(bad(
                            "Link only a matching name and birth date to an available chart",
                        ));
                    }
                    n
                }
                "reuse" => *assigned
                    .get(id)
                    .ok_or_else(|| bad("No prior link exists for this source ID"))?,
                _ => unreachable!(),
            };
            if action != "create"
                && record(c, "patients", target)?["guarantor_id"] != json!(guarantor)
            {
                return Err(conflict(&format!(
                    "The existing household differs for {id}. Resolve it before linking."
                )));
            }
            if dependents {
                totals["dependents"] = json!(totals["dependents"].as_u64().unwrap() + 1)
            }
            if action != "reuse" {
                assigned.insert(id.into(), target);
                targets.insert(target);
            }
            details.push(json!({"external_id":id,"name":r["name"],"action":action,"reason":reason,"guarantor_id":head,"patient_id":(action!="create").then_some(target)}));
            items.push(json!({"external_id":id,"source":source,"patient_id":target,"action":action,"guarantor_id":guarantor,"row_digest":sha256_hex(&data[i].to_string()),"reason":reason}));
        }
    }
    if totals["create"] == 0 && totals["link"] == 0 {
        return Err(bad("No new patients or source links to import"));
    }
    Ok(Batch {
        summary: json!({"source":source,"counts":totals,"lines":details,"digest":report["digest"],"decisions":choices}),
        items,
    })
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let batch = stage(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(
        json!({"review":batch.summary,"digest":sha256_hex(&batch.summary.to_string())}),
    ))
}
async fn commit(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["request_id", "plan", "digest", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Review the import summary and confirm fictional data"));
    }
    let request = json!({"request_id":v["request_id"],"digest":sha256_hex(&v.to_string())});
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(existing) = cashier::previous(&tx, BATCH, &request)? {
        return Ok(Json(existing));
    }
    let batch = stage(&tx, &v["plan"])?;
    if v["digest"] != sha256_hex(&batch.summary.to_string()) {
        return Err(conflict(
            "Import changed. Preview the selected actions again.",
        ));
    }
    let row = create(
        &tx,
        BATCH,
        json!({"request":request,"source":batch.summary["source"],"counts":batch.summary["counts"],"digest":batch.summary["digest"],"items":batch.items}),
    )?;
    for mut item in batch.items {
        if item["action"] == "reuse" {
            continue;
        }
        item["batch_id"] = row["id"].clone();
        create(&tx, LINK, item)?;
    }
    tx.commit()?;
    Ok(Json(row))
}
