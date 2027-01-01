//! Scan then review the chart and encounter before linking one or more
//! packs. A corrected scan leaves a permanent trace and never puts the pack
//! back on the shelf. Only an admin can reassign a corrected code.
use super::*;
use workflow::on_patient;
pub(crate) const EVENT: &str = "instrument_pack_events";
pub(crate) const ACTION: &str = "instrument_pack_actions";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/instruments/preview", post(preview))
        .route("/api/instruments/use", post(assign))
        .route("/api/instruments/correct", post(correct))
        .route(
            "/instrument-visits.js",
            asset(
                "text/javascript",
                include_str!("../../static/instrument-visits.js"),
            ),
        )
}
pub(super) fn latest_by_pack(c: &Connection) -> ApiResult<BTreeMap<String, Value>> {
    list(c, EVENT)?
        .into_iter()
        .map(|v| Ok((text(&v, "code")?.to_owned(), v)))
        .collect()
}
pub(super) fn recorded(c: &Connection) -> ApiResult<BTreeSet<String>> {
    Ok(latest_by_pack(c)?.into_keys().collect())
}
// Normal check-in and seating record timestamps independently of status.
fn attended(v: &Value) -> bool {
    active(v)
        && (v["status"] == "completed" || v["arrived_at"].is_string() || v["seated_at"].is_string())
}
pub(crate) fn guard(c: &Connection, id: i64, before: &Value, after: &Value) -> ApiResult<()> {
    let changed = ["patient_id", "start", "end", "provider", "operatory"]
        .iter()
        .any(|k| before[*k] != after[*k]);
    if !changed && (attended(after) || !attended(before)) {
        return Ok(());
    }
    let linked:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE kind=? AND json_extract(data,'$.appointment_id')=?)",params![EVENT,id],|row|row.get(0))?;
    if linked
        && latest_by_pack(c)?
            .values()
            .any(|r| r["action"] == "used" && r["appointment_id"] == id)
    {
        return Err(conflict(
            "This visit has a signed clinical record. Ask a clinical team member to review it before changing the visit.",
        ));
    }
    Ok(())
}
fn checked_codes(v: &Value) -> ApiResult<Vec<String>> {
    let raw = v["codes"]
        .as_array()
        .filter(|l| (1..=20).contains(&l.len()))
        .ok_or_else(|| bad("Scan or enter 1–20 pack codes."))?;
    let mut unique = BTreeSet::new();
    let mut codes = vec![];
    for s in raw {
        let normalized = identifier(s.as_str().unwrap_or_default())?;
        if !unique.insert(normalized.clone()) {
            return Err(bad("Each pack may appear only once."));
        }
        codes.push(normalized);
    }
    Ok(codes)
}
fn visit(c: &Connection, q: &Value) -> ApiResult<Value> {
    object(q, &["patient_id", "appointment_id", "codes", "used_at"])?;
    let pid = integer(q, "patient_id")?;
    let chart = record(c, "patients", pid)?;
    let visit = on_patient(c, pid, "appointments", integer(q, "appointment_id")?)?;
    let at = when(q, "used_at")?;
    if !attended(&visit) || timestamp(&visit, "start")?.date() != at.date_naive() {
        return Err(conflict(
            "Choose an attended appointment and enter the time on its service date.",
        ));
    }
    let site = office::visit_site(c, &visit)?;
    Ok(
        json!({"appointment_id":visit["id"],"patient_id":pid,"name":chart["name"],"dob":chart["dob"],"provider":visit["provider"],
    "start":visit["start"],"end":visit["end"],"status":visit["status"],"room":visit["operatory"],
    "attendance_revision":visit["attendance_revision"],"site_id":site.as_ref().map(|r|&r["id"]),"site":site.as_ref().map(|r|&r["name"]),"used_at":q["used_at"],"service_date":at.date_naive()}),
    )
}
fn review(c: &Connection, q: &Value) -> ApiResult<Value> {
    let encounter = visit(c, q)?;
    let codes = checked_codes(q)?;
    let used = when(q, "used_at")?;
    let mut inventory = BTreeMap::new();
    let loads = list(c, LOAD)?;
    for l in &loads {
        for pack in l["packs"].as_array().into_iter().flatten() {
            if inventory.insert(text(pack, "code")?, (l, pack)).is_some() {
                return Err(conflict("Review duplicate instrument pack codes."));
            }
        }
    }
    let decisions = list(c, DECISION)?
        .into_iter()
        .map(|v| Ok((integer(&v, "load_id")?, v)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let prior = latest_by_pack(c)?;
    let withdrawn = trace::removed(c)?;
    let mut matches = vec![];
    for code in codes {
        let &(load, pack) = inventory
            .get(code.as_str())
            .ok_or_else(|| bad("Check the scanned code. No such instrument pack was recorded."))?;
        let load_id = integer(load, "id")?;
        let decision = decisions
            .get(&load_id)
            .filter(|v| v["status"] == "released")
            .ok_or_else(|| conflict("A selected pack is on hold or has no current release."))?;
        let at = chrono::DateTime::parse_from_rfc3339(text(decision, "created_at")?)
            .map_err(|_| bad("Review the recorded release date."))?;
        if at.timestamp().div_euclid(60) > used.timestamp().div_euclid(60)
            || when(load, "ran_at")? > used
        {
            return Err(conflict(
                "The recorded use predates the current release or the load.",
            ));
        }
        let expires = optional(pack, "expires")?;
        if !expires.is_empty() && canonical_day(expires)? < used.date_naive() {
            return Err(conflict("A pack was expired on the recorded use date."));
        }
        if !load["site"].is_null() && load["site"]["id"] != encounter["site_id"] {
            return Err(conflict(
                "A pack and the appointment belong to different offices.",
            ));
        }
        if withdrawn.contains(&code) {
            return Err(conflict(
                "A pack was permanently withdrawn during a trace review.",
            ));
        }
        let previous = prior.get(&code);
        if let Some(prev) = previous {
            if prev["action"] != "retracted" {
                return Err(conflict(
                    "A pack was already recorded on a visit. Check the pack history.",
                ));
            }
            if auth::current_actor().is_none_or(|a| a.role != "admin") {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "Ask an administrator to review a corrected pack.".into(),
                ));
            }
        }
        matches.push(json!({"code":code,"load_id":load_id,"reference":load["reference"],"decision_id":decision["id"],
        "pack_id":pack["pack_id"],"label":pack["name"],"expires":expires,"reassign":previous.is_some(),"prior_id":previous.map(|r|&r["id"])}));
    }
    let digest = sha256_hex(&json!([encounter, matches]).to_string());
    Ok(json!({"digest":digest,"visit":encounter,"packs":matches}))
}
async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let view = review(&c, &q)?;
    audit(
        &c,
        "instrument_review",
        "appointments",
        integer(&q, "appointment_id")?,
    )?;
    Ok(Json(view))
}
async fn assign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "query",
            "digest",
            "note",
            "reassign",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, ACTION, &v)?;
    if let Some(done) = old {
        return Ok(Json(done));
    }
    let snapshot = review(&tx, &v["query"])?;
    if snapshot["digest"] != v["digest"] {
        return Err(conflict("Review the chart, visit and packs again."));
    }
    let list = snapshot["packs"].as_array().unwrap();
    let fix = list.iter().any(|p| p["reassign"] == true);
    if v["reassign"] != fix {
        return Err(conflict(
            "Review whether this includes any corrected packs.",
        ));
    }
    let visit = &snapshot["visit"];
    let note = if fix {
        text(&v, "note")?
    } else {
        optional(&v, "note")?
    };
    let batch = create(
        &tx,
        ACTION,
        json!({"patient_id":visit["patient_id"],"appointment_id":visit["appointment_id"],
    "codes":list.iter().map(|p|&p["code"]).collect::<Vec<_>>(),"digest":snapshot["digest"],"confirm_reassignment":fix,
    "note":note,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    for p in list {
        create(
            &tx,
            EVENT,
            json!({"patient_id":visit["patient_id"],"appointment_id":visit["appointment_id"],
       "service_date":visit["service_date"],"used_at":visit["used_at"],"provider":visit["provider"],"room":visit["room"],
       "site":visit["site"],"visit_start":visit["start"],"visit_end":visit["end"],"code":p["code"],"label":p["label"],
       "pack_id":p["pack_id"],"load_id":p["load_id"],"reference":p["reference"],"decision_id":p["decision_id"],
       "prior_id":p["prior_id"],"batch_id":batch["id"],"action":"used","title":format!("{} · {}",text(p,"label")?,text(p,"code")?)}),
        )?;
    }
    tx.commit()?;
    Ok(Json(batch))
}
async fn correct(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "event_id",
            "code",
            "reason",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, old) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(done) = old {
        return Ok(Json(done));
    }
    let pid = integer(&v, "patient_id")?;
    let used = on_patient(&tx, pid, EVENT, integer(&v, "event_id")?)?;
    let code = text(&used, "code")?;
    if identifier(text(&v, "code")?)? != code
        || used["action"] != "used"
        || latest_by_pack(&tx)?.get(code) != Some(&used)
    {
        return Err(conflict(
            "Check the pack code and latest visit record before correcting it.",
        ));
    }
    let mut row = json!({"action":"retracted","prior_id":used["id"],"reason":text(&v,"reason")?,
      "request_id":v["request_id"],"fingerprint":fp});
    for key in [
        "patient_id",
        "appointment_id",
        "service_date",
        "used_at",
        "provider",
        "room",
        "site",
        "visit_start",
        "visit_end",
        "code",
        "label",
        "pack_id",
        "load_id",
        "reference",
        "decision_id",
        "title",
    ] {
        row[key] = used[key].clone();
    }
    let result = create(&tx, EVENT, row)?;
    tx.commit()?;
    Ok(Json(result))
}
