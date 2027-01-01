//! A clinical orthodontic case has dated, signed plan changes and visit cards.
//! Recording a visit never completes treatment or changes financial records.
use super::*;
use std::collections::BTreeSet;
use workflow::{create, linked, object, on_patient, optional, past_day};
const CASE: &str = "ortho_cases";
const PLAN: &str = "ortho_plans";
const VISIT: &str = "ortho_visits";
pub(super) const RECORDS: &[&str] = &[CASE, PLAN, VISIT];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/ortho.js",
            asset("text/javascript", include_str!("../static/ortho.js")),
        )
        .route(
            "/ortho.css",
            asset("text/css", include_str!("../static/ortho.css")),
        )
        .route("/api/ortho/case", post(case))
        .route("/api/ortho/visit", post(visit))
}
fn short<'a>(v: &'a Value, key: &str) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.len() > 200 {
        return Err(bad(&format!("Keep {key} within 200 bytes")));
    }
    Ok(s)
}
fn provider(v: &Value) -> ApiResult<&str> {
    short(v, "provider")
}
fn consent(v: &Value) -> ApiResult<()> {
    if v["confirm"] != true {
        return Err(bad("Confirm the case or visit record before signing"));
    }
    Ok(())
}
fn open(status: &str) -> bool {
    matches!(status, "consultation" | "active" | "paused" | "retention")
}
fn permitted(before: &str, status: &str) -> bool {
    match before {
        "" => matches!(status, "consultation" | "active"),
        "consultation" => matches!(
            status,
            "consultation" | "active" | "transferred" | "discontinued"
        ),
        "active" => matches!(
            status,
            "active" | "paused" | "retention" | "completed" | "transferred" | "discontinued"
        ),
        "paused" => matches!(
            status,
            "paused" | "active" | "retention" | "transferred" | "discontinued"
        ),
        "retention" => matches!(
            status,
            "retention" | "active" | "completed" | "transferred" | "discontinued"
        ),
        _ => false,
    }
}
pub(super) fn previous(
    c: &Connection,
    kind: &str,
    v: &Value,
) -> ApiResult<(String, Option<Value>)> {
    consent(v)?;
    let id = text(v, "request_id")?;
    if !(16..=128).contains(&id.len()) {
        return Err(bad("Missing request identifier"));
    }
    let fingerprint = sha256_hex(&json!([v, auth::actor_snapshot()]).to_string());
    let prior = list(c, kind)?.into_iter().find(|x| x["request_id"] == id);
    if prior
        .as_ref()
        .is_some_and(|x| x["fingerprint"] != fingerprint)
    {
        return Err(conflict("This request already signed a different record"));
    }
    Ok((fingerprint, prior))
}
pub(super) fn current_visits(c: &Connection, id: i64) -> ApiResult<Vec<Value>> {
    let mut visits = list(c, VISIT)?;
    visits.retain(|v| v["case_id"] == id);
    let outdated = visits
        .iter()
        .filter_map(|v| v["supersedes_id"].as_i64())
        .collect::<BTreeSet<_>>();
    visits.retain(|v| v["status"] != "void" && !outdated.contains(&v["id"].as_i64().unwrap_or(0)));
    Ok(visits)
}
fn next_day(v: &Value, service: NaiveDate) -> ApiResult<&str> {
    let s = optional(v, "next_date")?;
    if !s.is_empty() && canonical_day(s)? <= service {
        return Err(bad("Next visit must follow the service date"));
    }
    Ok(s)
}

async fn case(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "case_id",
            "revision",
            "status",
            "service_date",
            "title",
            "provider",
            "appliance",
            "goals",
            "expected_end",
            "target_visits",
            "transfer_from",
            "procedure_id",
            "next_date",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replayed) = previous(&tx, PLAN, &v)?;
    if let Some(prior) = replayed {
        return Ok(Json(prior));
    }
    let pid = integer(&v, "patient_id")?;
    record(&tx, "patients", pid)?;
    let old = linked(&tx, &v, "case_id", CASE)?;
    let before = old
        .as_ref()
        .and_then(|c| c["status"].as_str())
        .unwrap_or("");
    let status = text(&v, "status")?;
    if !permitted(before, status) {
        return Err(conflict(
            "Choose an available case transition. Completed and transferred cases remain closed.",
        ));
    }
    let when = past_day(&v, "service_date")?;
    let title = short(&v, "title")?;
    let appliance = short(&v, "appliance")?;
    let provider = provider(&v)?;
    let target = integer(&v, "target_visits")?;
    if !(0..=1000).contains(&target) {
        return Err(bad("Use 0–1,000 planned visits"));
    }
    if v["revision"].as_i64()
        != Some(
            old.as_ref()
                .map_or(0, |x| x["revision"].as_i64().unwrap_or(0)),
        )
    {
        return Err(conflict(
            "The case changed. Review its current plan before signing.",
        ));
    }
    let transfer_from = optional(&v, "transfer_from")?;
    if transfer_from.len() > 300 {
        return Err(bad("Keep the transfer source within 300 bytes"));
    }
    if open(status)
        && list(&tx, CASE)?.iter().any(|s| {
            s["patient_id"] == pid
                && s["id"] != v["case_id"]
                && s["status"].as_str().is_some_and(open)
        })
    {
        return Err(conflict(
            "This patient already has an open orthodontic case",
        ));
    }
    if let Some(case) = &old {
        let recorded_day = text(&v, "service_date")?;
        if when < canonical_day(text(case, "service_date")?)?
            || current_visits(&tx, integer(case, "id")?)?
                .iter()
                .any(|x| x["service_date"].as_str().is_some_and(|d| d > recorded_day))
        {
            return Err(conflict(
                "Date this change on or after the latest case update and visit",
            ));
        }
        if case["transfer_from"] != transfer_from {
            return Err(conflict(
                "The original transfer source is part of the signed case",
            ));
        }
    }
    let start_date = old
        .as_ref()
        .and_then(|s| s["start_date"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if status == "active" {
                when.to_string()
            } else {
                String::new()
            }
        });
    let estimate = optional(&v, "expected_end")?;
    if !estimate.is_empty() {
        let end = canonical_day(estimate)?;
        let first = old
            .as_ref()
            .and_then(|s| s["opened_on"].as_str())
            .unwrap_or(text(&v, "service_date")?);
        if end < canonical_day(first)?
            || (!start_date.is_empty() && end < canonical_day(&start_date)?)
        {
            return Err(bad("The expected end must follow the start of care"));
        }
    }
    let next = next_day(&v, when)?;
    if !open(status) && !next.is_empty() {
        return Err(bad("Clear the follow-up date to close the case"));
    }
    let procedure = linked(&tx, &v, "procedure_id", "procedures")?;
    if let Some(p) = procedure {
        if !matches!(
            p["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        ) {
            return Err(bad("Choose an active planned or completed service"));
        }
        if list(&tx, CASE)?
            .iter()
            .any(|s| s["id"] != v["case_id"] && s["procedure_id"] == p["id"])
        {
            return Err(conflict("This service is already linked to another case"));
        }
    }
    let data = json!({"patient_id":pid,"service_date":when,"provider":provider,"title":title,"appliance":appliance,"goals":text(&v,"goals")?,"expected_end":estimate,"target_visits":target,"status":status,"transfer_from":transfer_from,"opened_on":old.as_ref().map(|c|c["opened_on"].clone()).unwrap_or(json!(when)),"start_date":start_date,"procedure_id":v["procedure_id"],"next_date":next});
    let mut active = if let Some(mut item) = old {
        for (k, val) in data.as_object().unwrap() {
            item[k] = val.clone();
        }
        item["revision"] = json!(integer(&item, "revision")? + 1);
        item
    } else {
        create(&tx, CASE, data.clone())?
    };
    let id = integer(&active, "id")?;
    let mut history = data;
    history["case_id"] = json!(id);
    history["revision"] = active["revision"].clone();
    history["plan_number"] = json!(active["plan_number"].as_i64().unwrap_or(0) + 1);
    history["previous_id"] = active["plan_id"].clone();
    history["reason"] = json!(text(&v, "reason")?);
    history["request_id"] = v["request_id"].clone();
    history["fingerprint"] = json!(fingerprint);
    history["recorded_by"] = json!(auth::actor_snapshot());
    let plan = insert(&tx, PLAN, history)?;
    active["plan_id"] = plan["id"].clone();
    active["plan_number"] = plan["plan_number"].clone();
    active["updated_at"] = json!(Utc::now().to_rfc3339());
    save(&tx, CASE, id, &active)?;
    audit(&tx, "sign_ortho_plan", CASE, id)?;
    tx.commit()?;
    Ok(Json(plan))
}
fn current_plan(c: &Connection, case_id: i64, when: NaiveDate) -> ApiResult<Value> {
    let at = when.to_string();
    list(c, PLAN)?
        .into_iter()
        .filter(|p| {
            p["case_id"] == case_id && p["service_date"].as_str().is_some_and(|d| d <= at.as_str())
        })
        .max_by_key(|p| p["id"].as_i64())
        .ok_or_else(|| bad("This date precedes the first case record"))
}
fn check_links(
    c: &Connection,
    v: &Value,
    day: NaiveDate,
    prior: Option<&Value>,
) -> ApiResult<Value> {
    let mut links = json!({});
    if let Some(a) = linked(c, v, "appointment_id", "appointments")? {
        if timestamp(&a, "start")?.date() != day || !active(&a) {
            return Err(bad("Choose a kept appointment on the visit day"));
        }
        links["appointment_start"] = a["start"].clone();
        links["room"] = a["operatory"].clone();
        if current_visits(c, integer(v, "case_id")?)?
            .iter()
            .any(|x| x["appointment_id"] == a["id"] && prior.is_none_or(|p| p["id"] != x["id"]))
        {
            return Err(conflict(
                "This appointment already has a visit card. Correct the current card instead.",
            ));
        }
    }
    if let Some(p) = linked(c, v, "procedure_id", "procedures")? {
        if !matches!(
            p["status"].as_str(),
            Some("planned" | "accepted" | "completed")
        ) {
            return Err(bad("Choose a planned or completed service on this chart"));
        }
        links["code"] = p["code"].clone();
        links["description"] = p["description"].clone();
    }
    if let Some(s) = linked(c, v, "series_id", "image_series")?
        && s["status"] != "final"
    {
        return Err(bad("Choose a signed image series"));
    }
    if let Some(n) = linked(c, v, "signed_note_id", "signed_notes")?
        && n["service_date"] != json!(day)
    {
        return Err(bad("The progress note must match the visit date"));
    }
    Ok(links)
}
fn snapshot_visit(tx: &Connection, v: &Value, id: i64, old: Option<&Value>) -> ApiResult<Value> {
    let service = past_day(v, "service_date")?;
    let source = if let Some(original) = old.filter(|p| p["service_date"] == v["service_date"]) {
        record(tx, PLAN, integer(original, "plan_id")?)?
    } else {
        current_plan(tx, id, service)?
    };
    if !open(text(&source, "status")?) && old.is_none() {
        return Err(conflict("Choose a date during the case"));
    }
    let links = check_links(tx, v, service, old)?;
    choice(
        v,
        "visit_type",
        &[
            "consultation",
            "records",
            "placement",
            "adjustment",
            "aligners",
            "repair",
            "removal",
            "retention",
            "other",
        ],
    )?;
    let next = next_day(v, service)?;
    let mut record = json!({"patient_id":v["patient_id"],"case_id":id,"plan_id":source["id"],"service_date":service,"provider":provider(v)?,
     "visit_type":v["visit_type"],"appliance":short(v,"appliance")?,"notes":text(v,"notes")?,"next_date":next,"status":"signed",
     "appointment_id":v["appointment_id"],"procedure_id":v["procedure_id"],"series_id":v["series_id"],"signed_note_id":v["signed_note_id"]});
    for (k, val) in links.as_object().unwrap() {
        record[k] = val.clone();
    }
    for key in [
        "assistant",
        "upper",
        "lower",
        "elastics",
        "hygiene",
        "cooperation",
        "aligners",
        "next_steps",
    ] {
        let value = optional(v, key)?;
        if value.len() > 2000 {
            return Err(bad(&format!("Keep {key} within 2,000 bytes")));
        }
        record[key] = json!(value);
    }
    if !v["tray_number"].is_null() || !v["tray_total"].is_null() {
        let tray = integer(v, "tray_number")?;
        let total = integer(v, "tray_total")?;
        if !(1..=1000).contains(&total) || !(1..=total).contains(&tray) {
            return Err(bad(
                "Enter both the aligner number and total in order (1–1,000)",
            ));
        }
        record["tray_number"] = json!(tray);
        record["tray_total"] = json!(total);
    }
    Ok(record)
}

async fn visit(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "case_id",
            "revision",
            "service_date",
            "provider",
            "assistant",
            "visit_type",
            "appliance",
            "upper",
            "lower",
            "elastics",
            "hygiene",
            "cooperation",
            "aligners",
            "tray_number",
            "tray_total",
            "notes",
            "next_date",
            "next_steps",
            "appointment_id",
            "procedure_id",
            "series_id",
            "signed_note_id",
            "supersedes_id",
            "reason",
            "void",
            "confirm",
            "request_id",
        ],
    )?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = previous(&tx, VISIT, &v)?;
    if let Some(item) = prior {
        return Ok(Json(item));
    }
    let pid = integer(&v, "patient_id")?;
    let id = integer(&v, "case_id")?;
    let mut case = on_patient(&tx, pid, CASE, id)?;
    workflow::check_revision(&case, &v)?;
    let old = linked(&tx, &v, "supersedes_id", VISIT)?;
    let void = match v.get("void") {
        Some(flag) => flag
            .as_bool()
            .ok_or_else(|| bad("Void must be true or false"))?,
        None => false,
    };
    if let Some(prior) = &old {
        if prior["case_id"] != id
            || prior["status"] == "void"
            || !current_visits(&tx, id)?
                .iter()
                .any(|x| x["id"] == prior["id"])
        {
            return Err(conflict(
                "Select the latest visit on this case to correct it",
            ));
        }
        text(&v, "reason")?;
    } else if void || !open(text(&case, "status")?) {
        return Err(conflict("Only corrections are available for closed cases"));
    }
    let mut card = if void {
        let original = old
            .as_ref()
            .ok_or_else(|| bad("Select the entry to void"))?;
        json!({"patient_id":pid,"case_id":id,"plan_id":original["plan_id"],"service_date":original["service_date"],"status":"void","visit_type":original["visit_type"]})
    } else {
        let item = snapshot_visit(&tx, &v, id, old.as_ref())?;
        if !open(text(&case, "status")?)
            && text(&item, "service_date")? > text(&case, "service_date")?
        {
            return Err(bad("A corrected visit cannot follow case closure"));
        }
        item
    };
    card["request_id"] = v["request_id"].clone();
    card["fingerprint"] = json!(fingerprint);
    card["supersedes_id"] = v["supersedes_id"].clone();
    card["reason"] = if old.is_some() {
        v["reason"].clone()
    } else {
        Value::Null
    };
    card["case_revision"] = case["revision"].clone();
    let item = create(&tx, VISIT, card)?;
    case["revision"] = json!(integer(&case, "revision")? + 1);
    case["updated_at"] = json!(Utc::now().to_rfc3339());
    save(&tx, CASE, id, &case)?;
    audit(
        &tx,
        if void {
            "void_ortho_visit"
        } else if old.is_some() {
            "correct_ortho_visit"
        } else {
            "sign_ortho_visit"
        },
        CASE,
        id,
    )?;
    tx.commit()?;
    Ok(Json(item))
}
