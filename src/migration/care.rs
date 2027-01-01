//! Native planned procedures, recalls and visits linked by identifiers in
//! one source system. The preview executes the same saves under rollback.
use super::*;
pub(super) const RUNS: &str = "care_imports";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/care-import.js",
            asset(
                "text/javascript",
                include_str!("../../static/care-import.js"),
            ),
        )
        .route("/api/migration/care/preview", post(preview_batch))
        .route("/api/migration/care/apply", post(apply_batch))
}
type Keys = BTreeMap<(i64, String), (&'static str, i64)>;
fn collection(kind: &str) -> ApiResult<&'static str> {
    match kind {
        "planned" | "accepted" => Ok("procedures"),
        "recall" => Ok("recalls"),
        "appointment" => Ok("appointments"),
        _ => Err(bad(
            "Use planned, accepted, recall or appointment. Completed history cannot be billed through import.",
        )),
    }
}
fn seen(c: &Connection, source: &str) -> ApiResult<Keys> {
    let mut keys = Keys::new();
    for batch in list(c, RUNS)?.iter().filter(|b| b["source"] == source) {
        for row in batch["items"]
            .as_array()
            .ok_or_else(|| bad("Invalid import receipt"))?
        {
            keys.insert(
                (integer(row, "patient_id")?, text(row, "record_id")?.into()),
                (collection(text(row, "type")?)?, integer(row, "target_id")?),
            );
        }
    }
    Ok(keys)
}
fn find(keys: &Keys, patient: i64, reference: &str, expected: &str) -> ApiResult<i64> {
    let name = key(reference)?;
    let (kind, id) = keys
        .get(&(patient, name.clone()))
        .ok_or_else(|| bad(&format!("No {expected} match for {name} on this chart")))?;
    if *kind != expected {
        return Err(bad(&format!("Wrong record type for {name}")));
    }
    Ok(*id)
}
fn related_services(c: &Connection, r: &Value, keys: &Keys, pid: i64) -> ApiResult<Vec<i64>> {
    let Some(array) = r.get("service_ids") else {
        return Ok(vec![]);
    };
    let rows = array
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("Use up to 100 treatment references"))?;
    let mut ids = vec![];
    for service in rows {
        let id = find(
            keys,
            pid,
            service
                .as_str()
                .ok_or_else(|| bad("Use text for a source line ID"))?,
            "procedures",
        )?;
        let item = record(c, "procedures", id)?;
        if item["patient_id"] != pid
            || !matches!(item["status"].as_str(), Some("planned" | "accepted"))
        {
            return Err(conflict(
                "Linked treatment must still be planned or accepted for this patient",
            ));
        }
        if ids.contains(&id) {
            return Err(bad("Do not attach a service twice"));
        }
        ids.push(id)
    }
    Ok(ids)
}
fn labels(r: &Value, k: &str) -> ApiResult<()> {
    let allowed = match k {
        "procedures" => &[
            "code",
            "description",
            "provider",
            "fee_cents",
            "tooth",
            "surfaces",
            "priority",
        ][..],
        "recalls" => &["description", "due_date", "interval_months", "service_ids"],
        "appointments" => &[
            "description",
            "provider",
            "operatory",
            "start",
            "end",
            "service_ids",
            "recall_id",
            "confirmation",
        ],
        _ => unreachable!(),
    };
    let mut fields = vec!["external_id", "record_id", "type"];
    fields.extend(allowed);
    object(r, &fields)?;
    for &field in &fields {
        if matches!(
            field,
            "service_ids" | "fee_cents" | "priority" | "interval_months"
        ) {
            continue;
        }
        let s = optional(r, field)?;
        if s.len() > 500 || s.chars().any(char::is_control) {
            return Err(bad(&format!(
                "Check {field}. Use a single line up to 500 bytes."
            )));
        }
    }
    text(r, "description")?;
    Ok(())
}
fn procedure(
    c: &Connection,
    r: &Value,
    pid: i64,
    existing: &[Value],
    duplicates: &mut Vec<Value>,
) -> ApiResult<Value> {
    let provider = optional(r, "provider")?;
    if !provider.is_empty() {
        scheduling::catalog(c, "providers", provider)?
    }
    let tooth = optional(r, "tooth")?.to_ascii_uppercase();
    let surfaces = optional(r, "surfaces")?.to_ascii_uppercase();
    let surface_set = surfaces.chars().collect::<BTreeSet<_>>();
    if (!surfaces.is_empty() && tooth.is_empty()) || surface_set.len() != surfaces.chars().count() {
        return Err(bad("Specify a tooth and unique surface letters"));
    }
    let code = text(r, "code")?;
    for p in existing {
        if p["patient_id"] != pid || !matches!(p["status"].as_str(), Some("planned" | "accepted")) {
            continue;
        }
        if code.eq_ignore_ascii_case(value(p, "code"))
            && tooth.eq_ignore_ascii_case(value(p, "tooth"))
            && surface_set
                == value(p, "surfaces")
                    .to_ascii_uppercase()
                    .chars()
                    .collect::<BTreeSet<_>>()
        {
            if duplicates.len() >= 500 {
                return Err(bad(
                    "More than 500 possible duplicates. Review the repeated services or split this file.",
                ));
            }
            duplicates.push(json!({"record_id":r["record_id"],"patient_id":pid,"description":p["description"],"fee_cents":p["fee_cents"],"status":p["status"]}));
        }
    }
    let mut v = json!({"patient_id":pid,"status":r["type"],"provider":provider,"tooth":tooth,"surfaces":surfaces,
 "code":code,"description":text(r,"description")?,"priority":r.get("priority").cloned().unwrap_or(json!(1)),"fee_cents":integer(r,"fee_cents")?});
    procedure_catalog::prepare(c, &mut v)?;
    insert(c, "procedures", v)
}
fn recall(c: &Connection, r: &Value, keys: &Keys, pid: i64) -> ApiResult<Value> {
    let ids = related_services(c, r, keys, pid)?;
    let mut v = json!({"patient_id":pid,"kind":text(r,"description")?,"due_date":canonical_day(text(r,"due_date")?)?,
  "interval_months":r.get("interval_months").cloned().unwrap_or(json!(0)),"procedure_ids":ids});
    recalls::prepare_create(&mut v);
    insert(c, "recalls", v)
}
fn appointment(c: &Connection, r: &Value, keys: &Keys, pid: i64) -> ApiResult<Value> {
    let start = timestamp(r, "start")?;
    let end = timestamp(r, "end")?;
    if start < Local::now().naive_local() {
        return Err(bad("Import only future appointments"));
    }
    let mut ids = related_services(c, r, keys, pid)?;
    let recall = match optional(r, "recall_id")? {
        "" => None,
        id => {
            let recall = record(c, "recalls", find(keys, pid, id, "recalls")?)?;
            if recall["patient_id"] != pid || recall["status"] != "due" {
                return Err(conflict("The referenced recall is no longer available"));
            }
            if ids.is_empty() {
                ids = serde_json::from_value(recall["procedure_ids"].clone())
                    .map_err(|_| bad("Invalid recall procedures"))?;
            }
            Some(recall)
        }
    };
    let mut v = json!({"patient_id":pid,"start":start.format("%Y-%m-%dT%H:%M").to_string(),"end":end.format("%Y-%m-%dT%H:%M").to_string(),
   "provider":text(r,"provider")?,"operatory":text(r,"operatory")?,"reason":text(r,"description")?,"time_locked":true,
   "procedure_ids":ids,"confirmation":r.get("confirmation").cloned().unwrap_or(json!("unconfirmed"))});
    if timestamp(&v, "start")? != start || timestamp(&v, "end")? != end {
        return Err(bad("Use appointments timed to the minute"));
    }
    if let Some(rec) = &recall {
        v["recall_id"] = rec["id"].clone();
    }
    defaults("appointments", &mut v);
    procedure_timing::validate_save(c, &mut v, None)?;
    let appointment = insert(c, "appointments", v)?;
    if let Some(rec) = recall {
        recalls::attach(c, rec, &appointment)?;
    }
    Ok(appointment)
}
fn identity(c: &Connection, id: i64) -> ApiResult<Value> {
    let p = record(c, "patients", id)?;
    if !matches!(
        p["status"].as_str().unwrap_or("active"),
        "active" | "prospective"
    ) {
        return Err(conflict(
            "Verify this chart’s status before importing active care",
        ));
    }
    Ok(
        json!({"patient_id":id,"name":p["name"],"dob":p["dob"],"status":p["status"],"revision":sha256_hex(&p.to_string())}),
    )
}
fn active_reference(c: &Connection, r: &Value, old: &Keys, pid: i64) -> ApiResult<Vec<Value>> {
    let mut checked = vec![];
    let mut refs = r["service_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(key)
        .collect::<ApiResult<Vec<_>>>()?;
    if !value(r, "recall_id").is_empty() {
        refs.push(key(text(r, "recall_id")?)?)
    }
    for name in refs {
        if let Some(&(kind, id)) = old.get(&(pid, name.clone())) {
            let v = record(c, kind, id)?;
            let mut snapshots = vec![v.clone()];
            for proc_id in v["procedure_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
            {
                let item = record(c, "procedures", proc_id)?;
                if item["patient_id"] != pid
                    || !matches!(item["status"].as_str(), Some("planned" | "accepted"))
                {
                    return Err(conflict(
                        "A recall contains unavailable care. Review its treatments.",
                    ));
                }
                snapshots.push(item)
            }
            checked.push(json!({"reference":name,"kind":kind,"id":id,"title":v.get("description").unwrap_or(&v["kind"]),"status":v["status"],"revision":sha256_hex(&json!(snapshots).to_string())}));
        }
    }
    Ok(checked)
}
struct Plan {
    review: Value,
    records: Vec<Value>,
}
fn process(c: &Connection, v: &Value) -> ApiResult<Plan> {
    object(v, &["source", "rows"])?;
    let source = key(text(v, "source")?)?;
    let links = links(c, &source)?;
    let previous = seen(c, &source)?;
    let mut keys = previous.clone();
    let mut existing = list(c, "procedures")?;
    let mut items = vec![];
    let mut records = vec![];
    let mut duplicates = vec![];
    let mut fee_total = 0i64;
    let mut counts = json!({"planned":0,"accepted":0,"appointment":0,"recall":0});
    let mut patients = BTreeMap::new();
    let mut work = vec![];
    for (i, r) in input(v)?.iter().enumerate() {
        let kind = collection(text(r, "type")?)?;
        labels(r, kind).map_err(|e| ApiError(e.0, format!("Row {} · {}", i + 2, e.1)))?;
        work.push((
            match kind {
                "procedures" => 0,
                "recalls" => 1,
                _ => 2,
            },
            i,
            kind,
            r,
        ))
    }
    work.sort_by_key(|(rank, ..)| *rank);
    for (_, i, kind, r) in work {
        let external = key(text(r, "external_id")?)?;
        let code = key(text(r, "record_id")?)?;
        let link = links.get(&external).ok_or_else(|| {
            bad(&format!(
                "Row {} · No patient link for {external} in {source}",
                i + 2
            ))
        })?;
        let pid = integer(link, "patient_id")?;
        if keys.contains_key(&(pid, code.clone())) {
            return Err(conflict(&format!(
                "Record {code} already used on {external}. Check the import history."
            )));
        }
        let person = identity(c, pid)?;
        patients.insert(pid, person.clone());
        let refs = active_reference(c, r, &previous, pid)?;
        let result = match kind {
            "procedures" => procedure(c, r, pid, &existing, &mut duplicates),
            "recalls" => recall(c, r, &keys, pid),
            _ => appointment(c, r, &keys, pid),
        }
        .map_err(|e| {
            ApiError(
                e.0,
                format!("Row {} · {external} / {code} · {}", i + 2, e.1),
            )
        })?;
        let target = integer(&result, "id")?;
        keys.insert((pid, code.clone()), (kind, target));
        if kind == "procedures" {
            fee_total += integer(&result, "fee_cents")?;
            existing.push(result.clone());
        }
        let mode = text(r, "type")?;
        counts[mode] = json!(counts[mode].as_u64().unwrap() + 1);
        let mut line = json!({"patient_id":pid,"external_id":external,"record_id":code,"type":mode,"details":r,
     "name":person["name"],"dob":person["dob"],"references":refs});
        items.push(line.clone());
        line["target_id"] = json!(target);
        records.push(line);
    }
    Ok(Plan {
        review: json!({"source":source,"counts":counts,"patients":patients.len(),"identity":sha256_hex(&json!(patients).to_string()),"fee_cents":fee_total,"items":items,"duplicates":duplicates}),
        records,
    })
}
async fn preview_batch(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let plan = process(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(
        json!({"review":plan.review,"digest":sha256_hex(&plan.review.to_string())}),
    ))
}
async fn apply_batch(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &["request_id", "plan", "digest", "confirm", "match_review"],
    )?;
    if v["confirm"] != true {
        return Err(bad(
            "Confirm patient identity, care status, fees and scheduling",
        ));
    }
    let review = optional(&v, "match_review")?;
    let request = json!({"request_id":v["request_id"],"digest":sha256_hex(&v.to_string())});
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if let Some(saved) = cashier::previous(&tx, RUNS, &request)? {
        return Ok(Json(saved));
    }
    let mut batch = process(&tx, &v["plan"])?;
    if v["digest"] != sha256_hex(&batch.review.to_string()) {
        return Err(conflict(
            "The patients, linked care or source data changed. Review again.",
        ));
    }
    if review.len() > 500 || batch.review["duplicates"] != json!([]) && review.len() < 5 {
        return Err(bad(
            "Explain why the matching items are separate treatments",
        ));
    }
    batch.review["match_review"] = json!(review);
    batch.review["request"] = request;
    batch.review["items"] = json!(batch.records);
    let receipt = create(&tx, RUNS, batch.review)?;
    tx.commit()?;
    Ok(Json(receipt))
}
