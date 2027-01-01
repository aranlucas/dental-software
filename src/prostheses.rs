//! Dated prosthesis registrations, replacements and subsequent services.
//! Signed events remain intact. The current chart is a derived summary.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, linked, object, on_patient, optional, past_day};
mod details;
const DEVICE: &str = "prostheses";
const EVENT: &str = "prosthetic_events";
pub(super) const RECORDS: &[&str] = &[DEVICE, EVENT];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/prostheses.js",
            asset("text/javascript", include_str!("../static/prostheses.js")),
        )
        .route(
            "/prostheses.css",
            asset("text/css", include_str!("../static/prostheses.css")),
        )
        .route("/api/prostheses/record", post(record_event))
}
fn effective(c: &Connection, pid: i64) -> ApiResult<BTreeMap<(i64, i64), Value>> {
    let mut map = BTreeMap::new();
    for row in list(c, EVENT)?
        .into_iter()
        .filter(|e| e["patient_id"] == pid)
    {
        map.insert(
            (integer(&row, "prosthesis_id")?, integer(&row, "sequence")?),
            row,
        );
    }
    Ok(map)
}
pub(super) fn verify_delivery(c: &Connection, pid: i64, case_id: i64) -> ApiResult<()> {
    if effective(c, pid)?
        .values()
        .any(|e| e["void"] != true && e["lab_case_id"] == case_id)
    {
        return Err(conflict(
            "Correct the linked prosthesis record before reversing this delivery",
        ));
    }
    Ok(())
}
fn summary(device: &Value, rows: &BTreeMap<i64, Value>) -> ApiResult<Value> {
    let first = rows.get(&1).ok_or_else(|| bad("Missing registration"))?;
    let mut out = json!({"id":device["id"],"patient_id":device["patient_id"],"created_at":device["created_at"],
       "recorded_by":device["recorded_by"],"registration_id":first["id"],"revision":integer(device,"revision")?+1});
    for key in [
        "label",
        "kind",
        "arch",
        "sites",
        "supports",
        "coverage",
        "placement",
        "placed_on",
        "previous_id",
        "prior_date",
        "replacement_reason",
        "source",
        "lab_case_id",
        "laboratory",
        "reference",
        "material",
        "shade",
        "serial",
        "maker",
        "warranty_end",
        "implant_ids",
        "fixture_details",
        "procedure_ids",
        "legacy_id",
        "provider",
        "service_date",
    ] {
        out[key] = first[key].clone();
    }
    let mut last = None;
    let mut state = "void";
    for row in rows.values().filter(|e| e["void"] != true) {
        let day = date(row, "service_date")?;
        if last.is_some_and(|prev| day < prev) {
            return Err(conflict("Keep services in chronological order"));
        }
        let current = text(row, "action")?;
        state = match (state, current) {
            ("void", "register") if last.is_none() => "in_use",
            ("in_use", "adjust" | "review" | "repair" | "reline" | "rebase") => "in_use",
            ("in_use", "send") => "at_lab",
            ("at_lab", "return") => "in_use",
            ("at_lab", "review") => "at_lab",
            ("in_use" | "at_lab", "remove") => "removed",
            ("in_use" | "at_lab", "lost") => "lost",
            _ => {
                return Err(conflict(
                    "This would leave an invalid service history. Check placement, repairs and retirement.",
                ));
            }
        };
        last = Some(day);
        out["last_event_id"] = row["id"].clone();
        out["last_action"] = row["action"].clone();
        out["last_date"] = row["service_date"].clone();
        out["review_date"] = row["review_date"].clone();
        out["last_provider"] = row["provider"].clone();
    }
    out["status"] = json!(state);
    Ok(out)
}
/// Maintain a single replacement chain. An earlier chart row can have only one
/// successor. Require that its placement date, arch and chronology stay valid.
fn check_chain(c: &Connection, device: &Value) -> ApiResult<()> {
    let id = integer(device, "id")?;
    let pid = integer(device, "patient_id")?;
    let mut all = list(c, DEVICE)?
        .into_iter()
        .filter(|d| d["patient_id"] == pid && d["id"] != id)
        .collect::<Vec<_>>();
    all.push(device.clone());
    let mut earlier = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut source = BTreeSet::new();
    for d in all.iter().filter(|d| d["status"] != "void") {
        if let Some(old) = d["previous_id"].as_i64() {
            let prev = all
                .iter()
                .find(|r| r["id"] == old && r["status"] != "void")
                .ok_or_else(|| {
                    conflict("A replacement references this device. Update the replacement first.")
                })?;
            if old >= integer(d, "id")?
                || !earlier.insert(old)
                || prev["arch"] != d["arch"]
                || prev["status"] == "at_lab"
                || prev["placed_on"] != d["prior_date"]
                || date(prev, "last_date")? > date(d, "service_date")?
            {
                return Err(conflict(
                    "Choose an earlier device in this arch with no later services or other replacement",
                ));
            }
        }
        if let Some(legacy) = d["legacy_id"].as_i64()
            && !source.insert(legacy)
        {
            return Err(conflict("This specialty record is already linked"));
        }
        for procedure in d["procedure_ids"].as_array().into_iter().flatten() {
            if !used.insert(
                procedure
                    .as_i64()
                    .ok_or_else(|| bad("Invalid procedure link"))?,
            ) {
                return Err(conflict(
                    "This treatment is already on another registration",
                ));
            }
        }
    }
    Ok(())
}
async fn record_event(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "prosthesis_id",
            "revision",
            "service_date",
            "action",
            "provider",
            "notes",
            "review_date",
            "details",
            "lab_case_id",
            "procedure_ids",
            "appointment_id",
            "document_id",
            "reason",
            "supersedes_id",
            "void",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, replay) = workflow::signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    let action = text(&v, "action")?;
    choice(
        &v,
        "action",
        &[
            "register", "adjust", "review", "repair", "reline", "rebase", "send", "return",
            "remove", "lost",
        ],
    )?;
    let prior = linked(&tx, &v, "supersedes_id", EVENT)?;
    let void = match v.get("void") {
        None => false,
        Some(b) => b
            .as_bool()
            .ok_or_else(|| bad("Expected a boolean void flag"))?,
    };
    let device = if let Some(r) = linked(&tx, &v, "prosthesis_id", DEVICE)? {
        if r["status"] == "void" {
            return Err(conflict("This registration has been voided"));
        }
        r
    } else {
        if action != "register" || prior.is_some() || void {
            return Err(bad("Start with a registration"));
        }
        insert(
            &tx,
            DEVICE,
            json!({"patient_id":pid,"revision":0,"recorded_by":auth::actor_snapshot()}),
        )?
    };
    workflow::check_revision(&device, &v)?;
    let id = integer(&device, "id")?;
    let mut history = effective(&tx, pid)?
        .into_iter()
        .filter_map(|((did, n), r)| (did == id).then_some((n, r)))
        .collect::<BTreeMap<_, _>>();
    let sequence = if let Some(ref original) = prior {
        let n = integer(original, "sequence")?;
        if original["prosthesis_id"] != id
            || original["void"] == true
            || original["action"] != action
            || history.get(&n).is_none_or(|r| r["id"] != original["id"])
        {
            return Err(conflict("Choose the current version of this entry"));
        }
        text(&v, "reason")?;
        n
    } else {
        if void || action == "register" && !history.is_empty() {
            return Err(bad("Choose a current service to correct"));
        }
        history.keys().next_back().copied().unwrap_or(0) + 1
    };
    let mut row = if void {
        let old = prior.as_ref().unwrap();
        json!({"label":old["label"],"kind":old["kind"],"arch":old["arch"],"sites":old["sites"],"supports":old["supports"],"coverage":old["coverage"],
            "service_date":old["service_date"],"provider":old["provider"],"notes":"Voided"})
    } else {
        if prior.is_none()
            && action != "register"
            && list(&tx, DEVICE)?
                .iter()
                .any(|d| d["previous_id"] == id && d["status"] != "void")
        {
            return Err(conflict("Record further service against the replacement"));
        }
        details::prepare(&tx, &v, &device)?
    };
    if action == "register"
        && !void
        && history.values().any(|e| {
            e["sequence"] != 1
                && e["void"] != true
                && ["arch", "sites", "supports", "kind"]
                    .iter()
                    .any(|k| e[*k] != row[*k])
        })
    {
        return Err(conflict(
            "Correct later services before changing the registered sites or type",
        ));
    }
    row["patient_id"] = json!(pid);
    row["prosthesis_id"] = json!(id);
    row["sequence"] = json!(sequence);
    row["action"] = json!(action);
    row["void"] = json!(void);
    row["supersedes_id"] = v["supersedes_id"].clone();
    row["reason"] = json!(optional(&v, "reason")?);
    row["request_id"] = v["request_id"].clone();
    row["fingerprint"] = json!(fingerprint);
    let saved = create(&tx, EVENT, row)?;
    history.insert(sequence, saved.clone());
    let updated = summary(&device, &history)?;
    check_chain(&tx, &updated)?;
    save(&tx, DEVICE, id, &updated)?;
    audit(
        &tx,
        if void {
            "void_prosthesis"
        } else if prior.is_some() {
            "correct_prosthesis"
        } else {
            "record_prosthesis"
        },
        DEVICE,
        id,
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
