//! Order planned visits for the front desk using existing undated queue
//! entries. A target is guidance only. Booking and attendance stay separate.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, signed_attempt};
mod revision;
pub(super) use revision::protect_case;
pub(crate) const PLAN: &str = "visit_sequences";
pub(super) const RECORDS: &[&str] = &[PLAN];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/planned-model.js",
            asset(
                "text/javascript",
                include_str!("../static/planned-model.js"),
            ),
        )
        .route(
            "/planned.js",
            asset("text/javascript", include_str!("../static/planned.js")),
        )
        .route(
            "/planned.css",
            asset("text/css", include_str!("../static/planned.css")),
        )
        .route(
            "/sequence-revision.js",
            asset(
                "text/javascript",
                include_str!("../static/sequence-revision.js"),
            ),
        )
        .route("/api/sequences/revise", post(revision::revise))
        .route("/api/sequences/preview", post(preview))
        .route("/api/sequences/create", post(publish))
        .route(
            "/sequences.js",
            asset("text/javascript", include_str!("../static/sequences.js")),
        )
        .route(
            "/sequences.css",
            asset("text/css", include_str!("../static/sequences.css")),
        )
}
fn title<'a>(v: &'a Value, key: &str) -> ApiResult<&'a str> {
    let s = text(v, key)?;
    if s.chars().count() > 140 || s.contains(['\n', '\r']) {
        return Err(bad("Use one line of up to 140 characters for staff."));
    }
    Ok(s)
}
fn gap(s: &Value, index: usize) -> ApiResult<i64> {
    let n = integer(s, "after_days")?;
    if !(0..=730).contains(&n) || index == 0 && n != 0 {
        return Err(bad(
            "Use zero days for the first visit and up to 730 days for each later visit.",
        ));
    }
    Ok(n)
}
fn later(d: NaiveDate, n: i64) -> ApiResult<NaiveDate> {
    d.checked_add_signed(chrono::Duration::days(n))
        .ok_or_else(|| bad("Select a date within the calendar."))
}
fn source(c: &Connection, pid: i64, v: &Value) -> ApiResult<BTreeMap<i64, i64>> {
    let mut phases = BTreeMap::new();
    if !v["case_id"].is_null() {
        let item = on_patient(c, pid, "treatment_cases", integer(v, "case_id")?)?;
        if item["status"] != "accepted" || item["revision"] != v["case_revision"] {
            return Err(conflict("Review the accepted treatment option first."));
        }
        let selected = integer(&item, "selected_option")? as usize;
        for line in item["options"][selected]["lines"]
            .as_array()
            .ok_or_else(|| bad("Missing accepted option."))?
        {
            phases.insert(integer(line, "procedure_id")?, integer(line, "phase")?);
        }
    } else if !v["case_revision"].is_null() {
        return Err(bad("Select a treatment case."));
    }
    Ok(phases)
}
fn check_patient(c: &Connection, pid: i64) -> ApiResult<Value> {
    let mut p = record(c, "patients", pid)?;
    defaults("patients", &mut p);
    if p["status"] != "active" {
        return Err(conflict(
            "Review the patient's status before planning visits.",
        ));
    }
    Ok(p)
}
fn current(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut latest = BTreeMap::new();
    for plan in list(c, PLAN)? {
        latest.insert(
            plan["root_id"].as_i64().unwrap_or(integer(&plan, "id")?),
            plan,
        );
    }
    Ok(latest)
}
// Scheduled and unscheduled care can be booked from several workspaces.
// An open sequence keeps its pending service links in a single queue item.
pub(super) fn guard_assignment(c: &Connection, v: &Value, linked: Option<i64>) -> ApiResult<()> {
    let Some(ids) = v["procedure_ids"].as_array().filter(|r| !r.is_empty()) else {
        return Ok(());
    };
    let plans = current(c)?;
    let reserved = plans
        .values()
        .filter(|r| r["patient_id"] == v["patient_id"] && r["status"] == "active")
        .flat_map(|r| {
            r["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["queue_id"].as_i64())
        })
        .filter(|id| Some(*id) != linked)
        .collect::<BTreeSet<_>>();
    if reserved.is_empty() {
        return Ok(());
    }
    for q in list(c, "appointment_queue")? {
        if q["patient_id"] == v["patient_id"]
            && reserved.contains(&integer(&q, "id")?)
            && matches!(
                q["status"].as_str(),
                Some("planned" | "unscheduled" | "scheduled")
            )
            && q["procedure_ids"]
                .as_array()
                .is_some_and(|line| line.iter().any(|id| ids.contains(id)))
        {
            return Err(conflict(
                "A service belongs to a visit sequence. Book the queued visit or review its assignment first.",
            ));
        }
    }
    Ok(())
}
fn build(c: &Connection, v: &Value) -> ApiResult<(Value, Vec<Value>)> {
    object(
        v,
        &[
            "patient_id",
            "name",
            "first_target",
            "case_id",
            "case_revision",
            "entries",
        ],
    )?;
    let pid = integer(v, "patient_id")?;
    let patient = check_patient(c, pid)?;
    let name = title(v, "name")?;
    let mut target = canonical_day(text(v, "first_target")?)?;
    let phases = source(c, pid, v)?;
    let mut phase = 0;
    let entries = v["entries"]
        .as_array()
        .filter(|x| (1..=24).contains(&x.len()))
        .ok_or_else(|| bad("Plan 1 to 24 visits."))?;
    let mut staged = Vec::new();
    let mut seen = BTreeSet::new();
    let mut rows = vec![];
    let mut queue_ids = BTreeSet::new();
    for (i, e) in entries.iter().enumerate() {
        let wait = gap(e, i)?;
        target = later(target, wait)?;
        let existing = !e["queue_id"].is_null();
        let mut queued = if existing {
            object(e, &["queue_id", "revision", "after_days"])?;
            if !v["case_id"].is_null() {
                return Err(bad(
                    "Create new visits when planning from a treatment case.",
                ));
            }
            let id = integer(e, "queue_id")?;
            if !queue_ids.insert(id) {
                return Err(bad("Use a queued visit only once."));
            }
            let mut q = on_patient(c, pid, "appointment_queue", id)?;
            defaults("appointment_queue", &mut q);
            if q["revision"] != e["revision"]
                || !matches!(q["status"].as_str(), Some("planned" | "unscheduled"))
            {
                return Err(conflict("A queued visit has changed or been booked."));
            }
            appointment_queue::validate(c, &q)?;
            q
        } else {
            object(
                e,
                &[
                    "reason",
                    "provider",
                    "operatory",
                    "duration_minutes",
                    "priority",
                    "procedure_ids",
                    "after_days",
                ],
            )?;
            title(e, "reason")?;
            let n = integer(e, "duration_minutes")?;
            if !(5..=720).contains(&n) || n % 5 != 0 {
                return Err(bad("Use 5 to 720 minutes in five-minute steps."));
            }
            choice(e, "priority", &["asap", "normal"])?;
            let rows = e["procedure_ids"]
                .as_array()
                .filter(|r| (1..=100).contains(&r.len()))
                .ok_or_else(|| bad("Attach 1 to 100 unbooked services per new visit."))?;
            json!({"patient_id":pid,"provider":title(e,"provider")?,"operatory":title(e,"operatory")?,"reason":title(e,"reason")?,"priority":e["priority"],
          "procedure_ids":rows,"duration_minutes":n,"time_locked":true,"pattern":"","pattern_secondary":"","secondary_provider":"","is_hygiene":false,"is_mirrored":false})
        };
        defaults("appointment_queue", &mut queued);
        let ids = if existing {
            appointment_queue::progress(c, &queued)?["remaining_procedure_ids"].clone()
        } else {
            queued["procedure_ids"].clone()
        };
        let mut care = vec![];
        let mut selected = BTreeSet::new();
        let previous_phase = phase;
        for raw in ids.as_array().into_iter().flatten() {
            let id = raw
                .as_i64()
                .ok_or_else(|| bad("Invalid service identifier."))?;
            if !seen.insert(id) {
                return Err(bad("Place a service in only one planned visit."));
            }
            let p = on_patient(c, pid, "procedures", id)?;
            if !matches!(p["status"].as_str(), Some("planned" | "accepted")) {
                return Err(conflict(
                    "Review changed, held or completed treatment first.",
                ));
            }
            selected.insert(id);
            if !v["case_id"].is_null() {
                let n = *phases
                    .get(&id)
                    .ok_or_else(|| bad("Use only care from the accepted option."))?;
                if n < previous_phase || p["status"] != "accepted" {
                    return Err(bad("Follow the order of the accepted phases."));
                }
                phase = phase.max(n);
            }
            care.push(json!({"id":id,"code":p["code"],"tooth":p["tooth"],"surfaces":p["surfaces"],"description":p["description"],"phase":phases.get(&id),"status":p["status"]}));
        }
        if !selected.is_empty() {
            cases::verify_assignment(c, &selected, queued["id"].as_i64())?;
        }
        if !existing {
            queued = appointment_queue::create_item(c, queued, "planned", None)?;
        }
        let qid = integer(&queued, "id")?;
        rows.push(json!({"target":target,"after_days":wait,"queue_id":existing.then_some(qid),
        "queue_revision":queued["revision"],"provider":queued["provider"],"secondary_provider":queued["secondary_provider"],"operatory":queued["operatory"],
        "minutes":queued["duration_minutes"],"priority":queued["priority"],"reason":queued["reason"],"services":care}));
        staged.push(json!({"queue_id":qid,"queue_revision":queued["revision"],"after_days":wait}));
    }
    if !queue_ids.is_empty() {
        let latest = current(c)?;
        if latest
            .values()
            .filter(|p| p["status"] == "active")
            .any(|p| {
                p["entries"].as_array().into_iter().flatten().any(|e| {
                    e["queue_id"]
                        .as_i64()
                        .is_some_and(|id| queue_ids.contains(&id))
                })
            })
        {
            return Err(conflict("This visit belongs to an active sequence."));
        }
    }
    let report = json!({"patient_id":pid,"name":name,"patient_name":patient["name"],"case_id":v["case_id"],"rows":rows});
    let digest = sha256_hex(&json!([report, v]).to_string());
    Ok((json!({"preview":report,"digest":digest}), staged))
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (out, _) = build(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(out))
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["plan", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, PLAN, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let input = &v["plan"];
    let (review, steps) = build(&tx, input)?;
    if v["digest"] != review["digest"] {
        return Err(conflict(
            "Review the changed visits before sending them to scheduling.",
        ));
    }
    let saved = create(
        &tx,
        PLAN,
        json!({"patient_id":input["patient_id"],"name":title(input,"name")?,"status":"active","first_target":input["first_target"],"case_id":input["case_id"],
 "version":1,"entries":steps,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
