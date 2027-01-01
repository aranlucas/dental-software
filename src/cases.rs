//! A case holds competing options until a recorded decision releases one for care.
//! The whole case, including every shared procedure, changes in one transaction.
use super::*;
pub(crate) mod decisions;
pub(crate) mod handout;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, linked, object, on_patient, optional};

pub(super) fn verify_unassigned(c: &Connection, ids: &BTreeSet<i64>) -> ApiResult<()> {
    verify_assignment(c, ids, None)
}
pub(super) fn verify_assignment(
    c: &Connection,
    ids: &BTreeSet<i64>,
    except: Option<i64>,
) -> ApiResult<()> {
    for kind in ["appointments", "appointment_queue", "recalls"] {
        for item in list(c, kind)? {
            if kind == "appointment_queue" && except.is_some_and(|id| item["id"] == id) {
                continue;
            }
            let assigned = match kind {
                "appointments" => active(&item),
                "appointment_queue" => matches!(
                    item["status"].as_str(),
                    Some("planned" | "unscheduled" | "scheduled")
                ),
                _ => item["status"] != "completed",
            };
            if assigned
                && item["procedure_ids"].as_array().is_some_and(|lines| {
                    lines
                        .iter()
                        .any(|p| p.as_i64().is_some_and(|id| ids.contains(&id)))
                })
            {
                return Err(conflict(
                    "A procedure already belongs to a visit, pending queue item or recall. Review its assignment first.",
                ));
            }
        }
    }
    Ok(())
}

fn build_option(
    c: &Connection,
    patient_id: i64,
    input: &Value,
    all: &mut BTreeSet<i64>,
) -> ApiResult<Value> {
    object(
        input,
        &[
            "name",
            "notes",
            "lines",
            "insurance_cents",
            "estimate",
            "membership",
            "discount",
        ],
    )?;
    let requested = input["lines"]
        .as_array()
        .filter(|lines| !lines.is_empty() && lines.len() <= 100)
        .ok_or_else(|| bad("Select 1–100 procedures per option"))?;
    let mut phases = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut lines = Vec::new();
    let mut total = 0;
    for line in requested {
        object(line, &["procedure_id", "phase", "fee_cents"])?;
        let id = integer(line, "procedure_id")?;
        let phase = integer(line, "phase")?;
        if !seen.insert(id) || !(1..=20).contains(&phase) {
            return Err(bad(
                "Use each procedure once per option with a phase from 1 to 20",
            ));
        }
        let p = on_patient(c, patient_id, "procedures", id)?;
        if p["status"] != "planned" || p["fee_cents"] != integer(line, "fee_cents")? {
            return Err(conflict(
                "Only unassigned planned care at the reviewed fee is eligible. Refresh the procedure list.",
            ));
        }
        total += integer(&p, "fee_cents")?;
        if total > 100_000_000 {
            return Err(bad("An option cannot exceed $1,000,000"));
        }
        phases.insert(phase);
        all.insert(id);
        lines.push(json!({"procedure_id":id,"phase":phase,"code":p["code"],"description":p["description"],
           "tooth":p["tooth"],"surfaces":p["surfaces"],"fee_cents":p["fee_cents"],"provider":p["provider"]}));
    }
    if phases.last().copied() != Some(phases.len() as i64) {
        return Err(bad("Number phases consecutively from 1"));
    }
    lines.sort_by_key(|line| line["phase"].as_i64());
    let mut option = json!({
        "name":text(input,"name")?,"notes":optional(input,"notes")?,"lines":lines,
        "total_cents":total
    });
    case_estimates::apply(c, patient_id, input, &mut option)?;
    Ok(option)
}

fn change_procedure(c: &Connection, case_id: i64, id: i64, from: &str, to: &str) -> ApiResult<()> {
    let mut p = record(c, "procedures", id)?;
    if p["status"] != from {
        return Err(conflict(
            "Treatment changed. No changes were made to the case.",
        ));
    }
    p["status"] = json!(to);
    if to == "declined" {
        p["declined_case_id"] = json!(case_id);
    }
    save(c, "procedures", id, &p)?;
    audit(c, &format!("case_{to}"), "procedures", id)
}

pub(super) async fn propose(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    object(
        &v,
        &["patient_id", "exam_id", "name", "options", "follow_up"],
    )?;
    let patient_id = integer(&v, "patient_id")?;
    let requested = v["options"]
        .as_array()
        .filter(|a| (1..=5).contains(&a.len()))
        .ok_or_else(|| bad("Present 1–5 options"))?;
    let follow_up = canonical_day(text(&v, "follow_up")?)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    linked(&tx, &v, "exam_id", "examinations")?;
    let mut all = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut options = Vec::new();
    for input in requested {
        let option = build_option(&tx, patient_id, input, &mut all)?;
        if !names.insert(text(&option, "name")?.to_lowercase()) {
            return Err(bad("Give each option a distinct name"));
        }
        options.push(option);
    }
    verify_unassigned(&tx, &all)?;
    let item = workflow::create(
        &tx,
        "treatment_cases",
        json!({
           "patient_id":patient_id,"name":text(&v,"name")?,"exam_id":v["exam_id"],
           "options":options,"follow_up":follow_up,"status":"presented","events":[]
        }),
    )?;
    for id in all {
        change_procedure(&tx, integer(&item, "id")?, id, "planned", "proposed")?;
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(super) async fn decide(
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
            "revision",
            "status",
            "option_index",
            "signer",
            "signature",
            "note",
            "follow_up",
            "attest",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let item = apply_decision(&tx, id, &mut v)?;
    tx.commit()?;
    Ok(Json(item))
}

pub(super) fn apply_decision(tx: &Connection, id: i64, v: &mut Value) -> ApiResult<Value> {
    normalize(v);
    choice(
        v,
        "status",
        &["accepted", "declined", "deferred", "withdrawn"],
    )?;
    let status = text(v, "status")?;
    let mut item = on_patient(tx, integer(v, "patient_id")?, "treatment_cases", id)?;
    check_revision(&item, v)?;
    if !matches!(item["status"].as_str(), Some("presented" | "deferred")) {
        return Err(conflict(
            "A final decision is already recorded for this case",
        ));
    }
    let options = item["options"]
        .as_array()
        .ok_or_else(|| bad("Invalid case options"))?;
    let mut event = json!({"status":status,"note":optional(v,"note")?});
    if status == "accepted" || status == "declined" {
        if v["attest"] != true {
            return Err(bad(
                "Confirm that the patient or representative reviewed the choice",
            ));
        }
        event["signer"] = json!(text(v, "signer")?);
        event["attested"] = json!(true);
    } else {
        if !v["signature"].is_null() || !v["signer"].is_null() || v["attest"] == true {
            return Err(bad("Only a final patient choice can be signed."));
        }
        text(v, "note")?;
    }
    let selected = if status == "accepted" {
        case_estimates::ensure_current(tx, &item)?;
        let index = integer(v, "option_index")?;
        if index < 0 || index as usize >= options.len() {
            return Err(bad("Select an option from this case"));
        }
        event["option_index"] = json!(index);
        Some(index as usize)
    } else {
        if !v["option_index"].is_null() {
            return Err(bad("Only acceptance can select an option"));
        }
        None
    };
    if status == "deferred" {
        let follow = canonical_day(text(v, "follow_up")?)?;
        if follow < Local::now().date_naive() {
            return Err(bad("Choose today or a future follow-up date"));
        }
        event["previous_follow_up"] = item["follow_up"].clone();
        event["follow_up"] = json!(follow);
        item["follow_up"] = json!(follow);
    } else {
        // A procedure can participate in several options. The chosen one wins
        // even when it is listed before an alternative containing that line.
        let mut treatments = BTreeMap::new();
        for (index, option) in options.iter().enumerate() {
            for line in option["lines"]
                .as_array()
                .ok_or_else(|| bad("Invalid case lines"))?
            {
                let pid = integer(line, "procedure_id")?;
                let target = treatments.entry(pid).or_insert(if status == "withdrawn" {
                    "planned"
                } else {
                    "declined"
                });
                if Some(index) == selected {
                    *target = "accepted";
                }
            }
        }
        for (pid, target) in treatments {
            change_procedure(tx, id, pid, "proposed", target)?;
        }
        item["selected_option"] = json!(selected);
    }
    workflow::transition(tx, "treatment_cases", &mut item, event)?;
    if matches!(status, "accepted" | "declined") {
        discounts::approved(tx, &item)?;
        decisions::capture(tx, &item, v)?;
    }
    Ok(item)
}

pub(super) async fn reconsider(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "case_id", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let patient = integer(&v, "patient_id")?;
    let case_id = integer(&v, "case_id")?;
    let mut case = on_patient(&tx, patient, "treatment_cases", case_id)?;
    let mut p = on_patient(&tx, patient, "procedures", id)?;
    if p["status"] != "declined" || p["declined_case_id"] != case_id {
        return Err(conflict(
            "Only treatment declined in this case can be reconsidered",
        ));
    }
    p["status"] = json!("planned");
    p.as_object_mut().unwrap().remove("declined_case_id");
    save(&tx, "procedures", id, &p)?;
    audit(&tx, "reconsider", "procedures", id)?;
    if case.get("reconsiderations").is_none() {
        case["reconsiderations"] = json!([]);
    }
    case["reconsiderations"].as_array_mut().ok_or_else(||bad("Invalid case history"))?.push(json!({
       "procedure_id":id,"reason":text(&v,"reason")?,"recorded_at":Utc::now().to_rfc3339(),"recorded_by":auth::actor_snapshot()
    }));
    save(&tx, "treatment_cases", case_id, &case)?;
    audit(&tx, "reconsider", "treatment_cases", case_id)?;
    tx.commit()?;
    Ok(Json(p))
}
