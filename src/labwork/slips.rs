use super::*;
fn item(c: &Connection, lab: i64, dispatch: NaiveDate, input: &Value) -> ApiResult<Value> {
    object(
        input,
        &[
            "service_id",
            "revision",
            "quantity",
            "teeth",
            "arch",
            "material",
            "shade",
            "instructions",
            "unit_cents",
            "price_reason",
        ],
    )?;
    let service = record(c, SERVICE, integer(input, "service_id")?)?;
    if service["laboratory_id"] != lab || service["status"] != "active" {
        return Err(conflict("Choose an active service for this laboratory"));
    }
    check_revision(&service, input)?;
    let count = range(input, "quantity", 1, 100)?;
    choice(input, "arch", &["Sites", "Upper", "Lower", "Both", "Other"])?;
    let teeth = input["teeth"]
        .as_array()
        .filter(|a| a.len() <= 52)
        .ok_or_else(|| bad("Choose up to 52 sites"))?;
    let mut seen = BTreeSet::new();
    for t in teeth {
        let s = t.as_str().unwrap_or("");
        if !teeth::universal(s) || !seen.insert(s) {
            return Err(bad("Enter distinct Universal tooth identifiers"));
        }
    }
    if !teeth.is_empty() && input["arch"] != "Sites" {
        return Err(bad("Choose individual sites or a whole arch, not both"));
    }
    if teeth.is_empty() && input["arch"] == "Sites" {
        return Err(bad("Choose an arch or enter sites"));
    }
    let fee = range(input, "unit_cents", 0, 100_000_000)?;
    let reason = if input["unit_cents"] != service["unit_cents"] {
        text(input, "price_reason")?
    } else {
        ""
    };
    let due = due_date(&service, dispatch)?;
    Ok(
        json!({"service_id":service["id"],"revision":service["revision"],"code":service["code"],"name":service["name"],
        "work_days":service["work_days"],"travel_days":service["travel_days"],"weekdays":service["weekdays"],"closures":service["closures"],
        "shade_guide":service["shade_guide"],"quantity":count,"teeth":teeth,"arch":input["arch"],"material":line(input,"material",false)?,
        "shade":line(input,"shade",false)?,"instructions":optional(input,"instructions")?,"published_cents":service["unit_cents"],
        "price_reason":reason,"unit_cents":fee,"total_cents":count*fee,"expected":due}),
    )
}
fn references(c: &Connection, pid: i64, v: &Value, key: &str, k: &str) -> ApiResult<Vec<Value>> {
    let ids = v[key]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("Choose up to 100 links"))?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for id in ids {
        let rid = id
            .as_i64()
            .filter(|i| seen.insert(*i))
            .ok_or_else(|| bad("Use distinct links"))?;
        let r = on_patient(c, pid, k, rid)?;
        if k == "procedures" {
            if !matches!(
                r["status"].as_str(),
                Some("planned" | "accepted" | "completed")
            ) {
                return Err(bad("Choose a current procedure"));
            }
            out.push(json!({"id":rid,"tooth":r["tooth"],"code":r["code"],"description":r["description"]}));
        } else {
            out.push(json!({"id":rid,"name":r["name"]}));
        }
    }
    Ok(out)
}
fn build(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "patient_id",
            "laboratory_id",
            "case_id",
            "revision",
            "provider",
            "description",
            "dispatch",
            "lines",
            "appointment_id",
            "document_ids",
            "procedure_ids",
            "shipping",
            "due_date",
            "due_time",
            "reason",
            "instructions",
            "delivery_location",
        ],
    )?;
    let pid = integer(v, "patient_id")?;
    let patient = record(c, "patients", pid)?;
    let lab_id = integer(v, "laboratory_id")?;
    let lab = record(c, "laboratories", lab_id)?;
    if lab["active"] != true {
        return Err(conflict("Choose an active laboratory"));
    }
    let prior = if v["case_id"].is_null() {
        if !v["revision"].is_null() {
            return Err(bad("A new order cannot have a previous revision"));
        }
        None
    } else {
        let case = on_patient(c, pid, "lab_cases", integer(v, "case_id")?)?;
        check_revision(&case, v)?;
        if case["laboratory_id"] != lab_id
            || !matches!(case["status"].as_str(), Some("draft" | "sent"))
        {
            return Err(conflict(
                "Revise only an open order at the same lab before receipt",
            ));
        }
        text(v, "reason")?;
        Some(case)
    };
    let dispatch = canonical_day(text(v, "dispatch")?)?;
    let inputs = v["lines"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 32)
        .ok_or_else(|| bad("Enter one to 32 services"))?;
    let mut expected = dispatch;
    let mut lines = Vec::new();
    let mut cost = 0;
    for raw in inputs {
        let one = item(c, lab_id, dispatch, raw)?;
        expected = expected.max(date(&one, "expected")?);
        cost += integer(&one, "total_cents")?;
        lines.push(one);
    }
    let requested = optional(v, "due_date")?;
    let due = if requested.is_empty() {
        expected
    } else {
        canonical_day(requested)?
    };
    if due < dispatch {
        return Err(bad("Due date cannot precede planned dispatch"));
    }
    let time = optional(v, "due_time")?;
    let at = if time.is_empty() {
        None
    } else {
        let stamp = chrono::NaiveTime::parse_from_str(time, "%H:%M")
            .map_err(|_| bad("Use HH:MM for the due time"))?;
        if stamp.format("%H:%M").to_string() != time {
            return Err(bad("Use HH:MM for the due time"));
        }
        Some(stamp)
    };
    let mut warnings = Vec::new();
    if due != expected {
        warnings.push("Due date differs from published turnaround and travel time.");
    }
    let visit = linked(c, v, "appointment_id", "appointments")?;
    if let Some(a) = &visit {
        if !active(a) {
            return Err(bad("Choose a current appointment"));
        }
        let start = timestamp(a, "start")?;
        if start.date() < due || (start.date() == due && at.is_none_or(|t| start.time() <= t)) {
            warnings.push("Delivery may be too late for the linked appointment.");
        }
    }
    let procedures = references(c, pid, v, "procedure_ids", "procedures")?;
    let documents = references(c, pid, v, "document_ids", "documents")?;
    let mut slip = json!({"patient_id":pid,"chart_name":patient["name"],"case_id":v["case_id"],"case_revision":v["revision"],
      "previous_id":prior.as_ref().and_then(|r|r["slip_id"].as_i64()),"reason":optional(v,"reason")?,
      "laboratory_id":lab_id,"lab_name":lab["name"],"lab_phone":lab["phone"],"lab_email":lab["email"],
      "provider":line(v,"provider",true)?,"description":line(v,"description",true)?,"dispatch":dispatch,"lines":lines,
      "expected":expected,"due_date":due,"due_time":time,"cost_cents":cost,"shipping":line(v,"shipping",false)?,
      "delivery_location":line(v,"delivery_location",false)?,"instructions":optional(v,"instructions")?,"warnings":warnings,
      "appointment_id":v["appointment_id"],"appointment_start":visit.map(|a|a["start"].clone()),
      "procedures":procedures,"documents":documents});
    slip["digest"] = json!(sha256_hex(
        &json!([slip, auth::actor_snapshot()]).to_string()
    ));
    Ok(slip)
}
pub(super) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let view = build(&c, &v)?;
    audit(
        &c,
        "preview_lab_slip",
        "patients",
        integer(&v, "patient_id")?,
    )?;
    Ok(Json(view))
}
pub(super) async fn order(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["input", "digest", "timing_reason", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, SLIP, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let input = &v["input"];
    let mut slip = build(&tx, input)?;
    if slip["digest"] != text(&v, "digest")? {
        return Err(conflict(
            "Case or source data changed. Review the work order again.",
        ));
    }
    if slip["warnings"] != json!([]) {
        slip["timing_reason"] = json!(text(&v, "timing_reason")?);
    }
    let fresh = slip["case_id"].is_null();
    let mut case = if fresh {
        let lab = record(&tx, "laboratories", integer(&slip, "laboratory_id")?)?;
        json!({"laboratory_id":lab["id"],"lab_snapshot":lab,"patient_id":slip["patient_id"],"status":"draft","history":[],"revision":1})
    } else {
        let mut current = record(&tx, "lab_cases", integer(&slip, "case_id")?)?;
        current["revision"] = json!(integer(&current, "revision")? + 1);
        current
    };
    for key in [
        "description",
        "instructions",
        "appointment_id",
        "due_date",
        "due_time",
        "provider",
        "cost_cents",
        "dispatch",
    ] {
        case[key] = slip[key].clone();
    }
    for key in ["procedure_ids", "document_ids"] {
        case[key] = input[key].clone();
    }
    if fresh {
        case = insert(&tx, "lab_cases", case)?;
    } else {
        labs::validate(&tx, "lab_cases", &case, integer(&case, "id")?)?;
    }
    let id = integer(&case, "id")?;
    slip["case_id"] = json!(id);
    slip["case_revision"] = case["revision"].clone();
    slip["request_id"] = v["request_id"].clone();
    slip["fingerprint"] = json!(fingerprint);
    slip.as_object_mut().unwrap().remove("digest");
    let out = create(&tx, SLIP, slip)?;
    let slip_id = integer(&out, "id")?;
    case["slip_id"] = json!(slip_id);
    let message = if fresh {
        format!("Work order #{slip_id} created")
    } else {
        format!("Work order #{slip_id} · {}", text(&out, "reason")?)
    };
    let mut event = labs::event(text(&case, "status")?, &message);
    event["slip_id"] = json!(slip_id);
    case["history"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid case history"))?
        .push(event);
    save(&tx, "lab_cases", id, &case)?;
    audit(&tx, "record_work_order", "lab_cases", id)?;
    tx.commit()?;
    Ok(Json(out))
}
