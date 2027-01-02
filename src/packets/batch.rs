//! Bulk preparation from one day's eligible, visible packets. The reviewed
//! assignments are rebuilt in the same transaction as the blank forms.
use super::*;

#[derive(Default)]
struct Needs {
    // A per-visit packet always gets its own copy for that appointment.
    each: BTreeMap<i64, Vec<Value>>,
    shared: Vec<Value>,
}
fn group(idx: &Index, day: NaiveDate, inputs: &[Value]) -> ApiResult<Value> {
    let mut seen = BTreeSet::new();
    let mut requirements = BTreeMap::<(i64, i64), Needs>::new();
    let mut starts = BTreeMap::<i64, String>::new();
    let mut people = BTreeSet::new();
    let mut total = 0;
    for q in inputs {
        let pid = integer(q, "patient_id")?;
        let visit = integer(q, "appointment_id")?;
        if !seen.insert((visit, integer(q, "packet_id")?)) {
            return Err(bad("Select each packet once per appointment."));
        }
        let cfg = idx.review(q, day)?;
        starts.insert(visit, text(q, "start")?.into());
        people.insert(pid);
        let prior = total;
        for item in q["lines"].as_array().ok_or_else(invalid_preview)? {
            match item["status"].as_str() {
                Some("unavailable") => {
                    return Err(conflict(
                        "Update packets with retired templates before preparing them.",
                    ));
                }
                Some("due") => {}
                _ => continue,
            }
            total += 1;
            let tpl = integer(item, "template_id")?;
            let need = requirements.entry((pid, tpl)).or_default();
            let reason = json!({"packet_id":cfg["id"],"name":cfg["name"],"version":cfg["version"],"appointment_id":visit,"frequency":cfg["frequency"]});
            if cfg["frequency"] == "visit" {
                need.each.entry(visit).or_default().push(reason);
            } else {
                need.shared.push(reason);
            }
        }
        if total == prior {
            return Err(conflict(
                "Choose packets that still need at least one draft.",
            ));
        }
    }
    // A once-only or interval request can reuse a blank draft prepared for
    // that patient today. Prefer a per-visit draft, then the earliest start.
    let mut forms = BTreeMap::<(i64, i64), Vec<Value>>::new();
    let mut count = 0;
    for ((pid, tpl), mut need) in requirements {
        if !need.shared.is_empty() {
            let preferred = need
                .each
                .keys()
                .copied()
                .min_by_key(|id| (&starts[id], *id))
                .or_else(|| {
                    need.shared
                        .iter()
                        .filter_map(|s| s["appointment_id"].as_i64())
                        .min_by_key(|id| (&starts[id], *id))
                })
                .ok_or_else(invalid_preview)?;
            for reason in need.shared {
                let own = integer(&reason, "appointment_id")?;
                let chosen = if need.each.contains_key(&own) {
                    own
                } else {
                    preferred
                };
                need.each.entry(chosen).or_default().push(reason);
            }
        }
        let version = idx.templates.get(&tpl).ok_or_else(invalid_preview)?;
        for (visit, sources) in need.each {
            count += 1;
            if count > 250 {
                return Err(bad("Reduce the selection to 250 new forms or fewer."));
            }
            let mut entry = json!({
                "template_id":tpl,"version_id":version["id"],"title":version["title"],
                "version":version["version"],"sources":sources
            });
            let choice = idx.language(pid, version);
            if !choice.is_null() {
                entry["translation"] = choice;
            }
            forms.entry((pid, visit)).or_default().push(entry);
        }
    }
    let mut visits = Vec::new();
    for ((pid, aid), forms) in forms {
        visits.push(
            json!({"patient_id":pid,"appointment_id":aid,"start":starts[&aid],
            "person":idx.available[&pid].preview,"forms":forms}),
        );
    }
    visits.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
    Ok(
        json!({"day":day,"people":people.len(),"packets":inputs.len(),"forms":count,"shared":total-count,"visits":visits}),
    )
}
fn plan(c: &Connection, v: &Value) -> ApiResult<Value> {
    let day = canonical_day(text(v, "day")?)?;
    let inputs = v["previews"]
        .as_array()
        .filter(|rows| (1..=50).contains(&rows.len()))
        .ok_or_else(|| bad("Choose between 1 and 50 scheduled packets for the same date."))?;
    let index = Index::load(c, day, None)?;
    let preview = group(&index, day, inputs)?;
    let digest = sha256_hex(&json!([inputs, preview]).to_string());
    Ok(json!({"preview":preview,"digest":digest}))
}
pub(super) async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["day", "previews"])?;
    let c = lock(&db)?;
    let result = plan(&c, &v)?;
    audit(&c, "review_form_preparation", BATCH, 0)?;
    Ok(Json(result))
}
pub(super) async fn prepare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["day", "previews", "digest", "confirm", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, BATCH, &v)?;
    if let Some(entry) = replay {
        return Ok(Json(entry));
    }
    let result = plan(&tx, &v)?;
    if text(&v, "digest")? != result["digest"] {
        return Err(invalid_preview());
    }
    let batch = &result["preview"];
    let mut dispatch_ids = vec![];
    for item in batch["visits"].as_array().ok_or_else(invalid_preview)? {
        let pid = integer(item, "patient_id")?;
        let person = record(&tx, "patients", pid)?;
        let mut prepared = vec![];
        let mut form_ids = vec![];
        for line in item["forms"].as_array().ok_or_else(invalid_preview)? {
            let form = create_reviewed(&tx, &person, line)?;
            form_ids.push(form["id"].clone());
            prepared.push(json!({"form_id":form["id"],"template_id":line["template_id"],"sources":line["sources"]}));
        }
        let event = create(
            &tx,
            "form_dispatches",
            json!({"day":batch["day"],"patient_id":pid,"appointment_id":item["appointment_id"],
           "form_ids":form_ids,"assignments":prepared}),
        )?;
        dispatch_ids.push(event["id"].clone());
    }
    let entry = create(
        &tx,
        BATCH,
        json!({"day":batch["day"],"people":batch["people"],"packets":batch["packets"],
      "forms":batch["forms"],"shared":batch["shared"],"dispatch_ids":dispatch_ids,
      "digest":result["digest"],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(entry))
}
