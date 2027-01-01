//! Store new editions of a scheduling handoff. Never rewrite queue items,
//! appointments or the original order a clinician sent to reception.
use super::*;

pub(crate) fn protect_case(c: &Connection, before: &Value, after: &Value) -> ApiResult<()> {
    if before["procedure_ids"] == after["procedure_ids"] {
        return Ok(());
    }
    if current(c)?.values().any(|p| {
        p["status"] == "active"
            && !p["case_id"].is_null()
            && p["patient_id"] == before["patient_id"]
            && p["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|e| e["queue_id"] == before["id"])
    }) {
        return Err(conflict(
            "Keep the accepted case services together or retire the visit sequence before changing its services.",
        ));
    }
    Ok(())
}

fn verify_phases(c: &Connection, plan: &Value, queues: &[Value]) -> ApiResult<()> {
    let Some(case_id) = plan["case_id"].as_i64() else {
        return Ok(());
    };
    let pid = integer(plan, "patient_id")?;
    let case = on_patient(c, pid, "treatment_cases", case_id)?;
    let phases = source(
        c,
        pid,
        &json!({"case_id":case_id,"case_revision":case["revision"]}),
    )?;
    let mut highest = 0;
    for q in queues {
        let prior = highest;
        for service in q["procedure_ids"].as_array().into_iter().flatten() {
            let n = service
                .as_i64()
                .and_then(|id| phases.get(&id))
                .ok_or_else(|| {
                    conflict("A visit no longer matches the accepted option. Review the case.")
                })?;
            if *n < prior {
                return Err(bad("Keep the accepted phase order."));
            }
            highest = highest.max(*n);
        }
    }
    Ok(())
}

fn rearrange(c: &Connection, original: &Value, v: &Value, retire: bool) -> ApiResult<Vec<Value>> {
    let pid = integer(original, "patient_id")?;
    let prior = original["entries"]
        .as_array()
        .ok_or_else(|| bad("No previous visits."))?;
    let proposed = v["entries"]
        .as_array()
        .filter(|e| e.len() == prior.len())
        .ok_or_else(|| bad("Keep all visits in the sequence."))?;
    let mut ids = prior
        .iter()
        .map(|e| integer(e, "queue_id"))
        .collect::<ApiResult<BTreeSet<_>>>()?;
    let mut ordered = Vec::new();
    let mut entries = Vec::new();
    let mut base = canonical_day(text(v, "first_target")?)?;
    for (i, e) in proposed.iter().enumerate() {
        object(
            e,
            &[
                "queue_id",
                "queue_revision",
                "after_days",
                "appointment_start",
            ],
        )?;
        let id = integer(e, "queue_id")?;
        if !ids.remove(&id) {
            return Err(bad("Use every original visit exactly once."));
        }
        let mut q = on_patient(c, pid, "appointment_queue", id)?;
        defaults("appointment_queue", &mut q);
        if q["revision"] != e["queue_revision"] {
            return Err(conflict(
                "A queued visit changed. Refresh the sequence and review again.",
            ));
        }
        let a = if let Some(aid) = q["appointment_id"].as_i64() {
            on_patient(c, pid, "appointments", aid)?
        } else {
            Value::Null
        };
        if a["start"] != e["appointment_start"] {
            return Err(conflict("An appointment moved. Review the new dates."));
        }
        let wait = gap(e, i)?;
        if (retire || !matches!(q["status"].as_str(), Some("planned" | "unscheduled")))
            && (prior[i]["queue_id"] != id
                || prior[i]["after_days"] != wait
                || i == 0 && v["first_target"] != original["first_target"])
        {
            return Err(conflict(
                "Preserve the order and timing of booked, completed or closed visits and retired sequences.",
            ));
        }
        base = later(base, wait)?;
        if let Some(start) = a["start"].as_str().and_then(|s| s.get(..10)) {
            base = canonical_day(start)?;
        }
        entries.push(json!({"queue_id":id,"queue_revision":q["revision"],"after_days":wait}));
        ordered.push(q);
    }
    if !retire {
        verify_phases(c, original, &ordered)?;
    }
    Ok(entries)
}

pub(super) async fn revise(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "previous_id",
            "mode",
            "name",
            "first_target",
            "entries",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    choice(&v, "mode", &["revise", "retire"])?;
    let retire = v["mode"] == "retire";
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, PLAN, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let original = on_patient(&tx, pid, PLAN, integer(&v, "previous_id")?)?;
    let root = original["root_id"]
        .as_i64()
        .unwrap_or(integer(&original, "id")?);
    if original["status"] != "active"
        || current(&tx)?.get(&root).map(|r| &r["id"]) != Some(&v["previous_id"])
    {
        return Err(conflict(
            "The visit sequence changed or was retired. Refresh and review the latest version.",
        ));
    }
    let name = title(&v, "name")?;
    let reason = title(&v, "reason")?;
    if retire && original["name"] != name {
        return Err(bad("Keep the original sequence name when retiring."));
    }
    if !retire {
        check_patient(&tx, pid)?;
    }
    let entries = rearrange(&tx, &original, &v, retire)?;
    if !retire
        && original["name"] == name
        && v["first_target"] == original["first_target"]
        && original["entries"] == json!(entries)
    {
        return Err(bad(
            "Change the name, order or timing of a visit, or review a changed queue entry.",
        ));
    }
    let saved = create(
        &tx,
        PLAN,
        json!({"root_id":root,"previous_id":original["id"],"patient_id":pid,"case_id":original["case_id"],"version":integer(&original,"version")?+1,"name":name,"reason":reason,
        "first_target":v["first_target"],"status":if retire{"retired"}else{"active"},"entries":entries,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
