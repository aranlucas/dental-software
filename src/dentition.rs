//! A signed review writes ordinary tooth findings. The permanent, primary and
//! supernumerary identities are independent. Chart visibility is a separate choice.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, optional, past_day, signed_attempt};
const REVIEW: &str = "dentition_reviews";
pub(super) const RECORDS: &[&str] = &[REVIEW];
const OBSERVATIONS: &[&str] = &[
    "present",
    "missing",
    "unerupted",
    "implant",
    "extraction_planned",
    "undetermined",
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/dentition.js",
            asset("text/javascript", include_str!("../static/dentition.js")),
        )
        .route(
            "/dentition.css",
            asset("text/css", include_str!("../static/dentition.css")),
        )
        .route("/api/dentition/sign", post(sign))
}

// A review can reconcile more than one active status on the same tooth.
// Every independent observation such as restoration or fracture stays in place.
pub(super) fn previous(f: &Value) -> impl Iterator<Item = i64> + '_ {
    f["supersedes_id"].as_i64().into_iter().chain(
        f["additional_status_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64),
    )
}
pub(super) fn current(rows: &[Value], pid: i64) -> BTreeMap<&str, Vec<&Value>> {
    let old = rows
        .iter()
        .filter(|r| r["patient_id"] == pid)
        .flat_map(previous)
        .collect::<BTreeSet<_>>();
    let mut sites = BTreeMap::<&str, Vec<&Value>>::new();
    for f in rows {
        if f["patient_id"] == pid
            && OBSERVATIONS.contains(&f["finding"].as_str().unwrap_or(""))
            && !old.contains(&f["id"].as_i64().unwrap_or_default())
            && let Some(tooth) = f["tooth"].as_str()
        {
            sites.entry(tooth).or_default().push(f);
        }
    }
    sites
}
fn ids(entry: &Value, key: &str) -> ApiResult<BTreeSet<i64>> {
    let mut unique = BTreeSet::new();
    for value in entry[key]
        .as_array()
        .ok_or_else(|| bad("Choose the reviewed findings"))?
    {
        let id = value
            .as_i64()
            .filter(|x| *x > 0)
            .ok_or_else(|| bad("Use a finding identifier"))?;
        if !unique.insert(id) {
            return Err(bad("Choose each finding once"));
        }
    }
    Ok(unique)
}
fn entry(c: &Connection, v: &Value, change: &Value, active: &[&Value]) -> ApiResult<Value> {
    object(
        change,
        &[
            "tooth",
            "status",
            "prior_ids",
            "procedure_id",
            "exclude_claim",
        ],
    )?;
    let tooth = text(change, "tooth")?;
    let day = date(v, "observed_date")?;
    let prior = ids(change, "prior_ids")?;
    let expected = active
        .iter()
        .map(|f| integer(f, "id"))
        .collect::<ApiResult<BTreeSet<_>>>()?;
    if prior != expected {
        return Err(conflict(
            "A tooth status changed. Refresh the chart before signing.",
        ));
    }
    for old in active {
        if date(old, "observed_date")? > day {
            return Err(bad("A new status cannot predate a status it replaces"));
        }
    }
    let status = text(change, "status")?;
    if change["status"] != status || !OBSERVATIONS.contains(&status) && status != "extracted" {
        return Err(bad("Choose a tooth status"));
    }
    let excluded = if let Some(raw) = change.get("exclude_claim") {
        raw.as_bool()
            .ok_or_else(|| bad("Review the claim exclusion"))?
    } else {
        false
    };
    if excluded && !matches!(status, "missing" | "extracted" | "extraction_planned") {
        return Err(bad(
            "Only missing and planned extraction statuses can be withheld from claim review",
        ));
    }
    if status == "undetermined" && prior.is_empty() {
        return Err(bad("Choose a prior tooth status to clear"));
    }
    if matches!(status, "extraction_planned" | "extracted") {
        let p = on_patient(
            c,
            integer(v, "patient_id")?,
            "procedures",
            integer(change, "procedure_id")?,
        )?;
        if p["tooth"] != tooth
            || if status == "extracted" {
                p["status"] != "completed"
                    || chrono::DateTime::parse_from_rfc3339(text(&p, "completed_at")?)
                        .map_err(|_| bad("Invalid completion date"))?
                        .with_timezone(&Local)
                        .date_naive()
                        > day
            } else {
                !matches!(p["status"].as_str(), Some("accepted" | "planned"))
            }
        {
            return Err(bad(
                "Choose treatment on this tooth in the matching stage and check its date",
            ));
        }
    } else if !change["procedure_id"].is_null() {
        return Err(bad(
            "Link a treatment only for a planned or completed extraction",
        ));
    }
    let mut links = prior.into_iter();
    let finding = if status == "extracted" {
        "missing"
    } else {
        status
    };
    create(
        c,
        "tooth_findings",
        json!({"patient_id":v["patient_id"],"observed_date":v["observed_date"],"tooth":tooth,
        "finding":finding,"note":optional(v,"note")?,"provider":v["provider"],"supersedes_id":links.next(),
        "additional_status_ids":links.collect::<Vec<_>>(),"exclude_claim":excluded,"status_procedure_id":change["procedure_id"]}),
    )
}
async fn sign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut v);
    object(
        &v,
        &[
            "patient_id",
            "observed_date",
            "provider",
            "note",
            "entries",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(row) = prior {
        return Ok(Json(row));
    }
    let pid = integer(&v, "patient_id")?;
    let patient = record(&tx, "patients", pid)?;
    let day = past_day(&v, "observed_date")?;
    if date(&patient, "dob").is_ok_and(|d| d > day) {
        return Err(bad("A tooth status cannot precede the date of birth"));
    }
    let provider = text(&v, "provider")?;
    if provider.len() > 140
        || provider.chars().any(char::is_control)
        || optional(&v, "note")?.len() > 2000
    {
        return Err(bad("Keep provider and note within their limits"));
    }
    let findings = list(&tx, "tooth_findings")?;
    let source = current(&findings, pid);
    let mut sites = BTreeSet::new();
    let mut reviewed = vec![];
    for change in v["entries"]
        .as_array()
        .filter(|a| (1..=104).contains(&a.len()))
        .ok_or_else(|| bad("Choose at least one tooth to update"))?
    {
        let tooth = text(change, "tooth")?;
        if change["tooth"] != tooth || !teeth::universal(tooth) || !sites.insert(tooth) {
            return Err(bad("Choose a distinct Universal tooth ID for each status"));
        }
        let active = source.get(tooth).map(Vec::as_slice).unwrap_or_default();
        if !active.is_empty() && optional(&v, "note")?.is_empty() {
            return Err(bad("Add a note explaining the change to existing statuses"));
        }
        let item = entry(&tx, &v, change, active)?;
        reviewed.push(json!({"tooth":tooth,"finding_id":item["id"],"status":change["status"],"prior_ids":change["prior_ids"],"procedure_id":change["procedure_id"],"exclude_claim":item["exclude_claim"]}));
    }
    let out = create(
        &tx,
        REVIEW,
        json!({"patient_id":pid,"provider":provider,"observed_date":day,"note":optional(&v,"note")?,"entries":reviewed,"fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
// Only a reviewed, unambiguous observation can seed a new blank exam.
// A later edit to chart findings never rewrites existing periodontal evidence.
pub(super) fn seed_exam(c: &Connection, v: &mut Value) -> ApiResult<()> {
    if v.get("chart_status_ids").is_none() {
        return Ok(());
    }
    let mut selected = ids(v, "chart_status_ids")?;
    if selected.is_empty() || selected.len() > 32 || v["teeth"] != json!([]) {
        return Err(bad("Start a blank exam and choose the reviewed teeth"));
    }
    let pid = integer(v, "patient_id")?;
    let day = date(v, "exam_date")?;
    let devices = list(c, "implant_devices")?;
    let findings = list(c, "tooth_findings")?;
    let mut rows = vec![];
    let mut source = vec![];
    for (tooth, group) in current(&findings, pid) {
        if !teeth::permanent(tooth)
            || group.len() != 1
            || devices.iter().any(|d| {
                d["patient_id"] == pid
                    && d["tooth"] == tooth
                    && d["component"] == "fixture"
                    && !matches!(d["status"].as_str(), Some("removed" | "void"))
            })
        {
            continue;
        }
        let f = group[0];
        if date(f, "observed_date")? > day
            || !matches!(f["finding"].as_str(), Some("missing" | "unerupted"))
            || !selected.remove(&integer(f, "id")?)
        {
            continue;
        }
        let missing = f["finding"] == "missing";
        rows.push(json!({"tooth":tooth,"missing":missing,"skip_reason":if missing{""}else{"Unerupted"},"sites":[],"mobility":null,"furcation":null}));
        source.push(json!({"tooth":tooth,"finding_id":f["id"],"finding":f["finding"],"observed_date":f["observed_date"]}));
    }
    if !selected.is_empty() {
        return Err(conflict(
            "The selected statuses do not match this exam. Refresh the chart and check its date.",
        ));
    }
    v.as_object_mut().unwrap().remove("chart_status_ids");
    v["teeth"] = json!(rows);
    v["initial_statuses"] = json!(source);
    Ok(())
}
