//! A clinician chooses which observations describe the same location. Never
//! infer a resolution from a missing measurement or an unmarked region.
use super::*;
use workflow::{check_revision, on_patient};

fn changed() -> ApiError {
    conflict("Review the current examination, finding and latest tracking entry before signing.")
}
fn threads(c: &Connection, pid: i64) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, TRACK)?
        .into_iter()
        .filter(|r| r["patient_id"] == pid)
        .map(|r| Ok((r["thread_id"].as_i64().unwrap_or(integer(&r, "id")?), r)))
        .collect()
}
fn source(c: &Connection, pid: i64, v: &Value, prior: &Value) -> ApiResult<Value> {
    let id = integer(v, "exam_id")?;
    let exam = live(c, pid)?
        .into_iter()
        .find(|e| e["id"] == id)
        .ok_or_else(changed)?;
    let n = integer(v, "number")?;
    let f = if n > 0 {
        exam["findings"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["number"] == n))
            .ok_or_else(changed)?
            .clone()
    } else if n == 0 {
        Value::Null
    } else {
        return Err(bad("Choose a finding or the entire exam."));
    };
    let old = &prior["source"];
    let revisit = !old.is_null()
        && (v["action"] == "review" || (v["action"] == "reopen" && old["exam_id"] != id));
    if revisit {
        let earlier = date(old, "service_date")?;
        let root = exam["original_id"].as_i64().unwrap_or(id);
        let later = date(&exam, "service_date")?;
        if later < earlier || old["exam_id"] == id || later == earlier && old["root_id"] != root {
            return Err(conflict(
                "Choose a later signed exam or a correction of the same exam.",
            ));
        }
    } else if !old.is_null() && (old["exam_id"] != id || old["number"] != n) {
        return Err(changed());
    }
    for photo in exam["photos"].as_array().ok_or_else(changed)? {
        if (n == 0 && old["region"].is_null()) || photo["document_id"] == f["photo_id"] {
            let d = on_patient(c, pid, "documents", integer(photo, "document_id")?)?;
            if d["revision"] != photo["revision"] {
                return Err(conflict(
                    "An exam photo changed. Correct the exam or select a new observation before signing.",
                ));
            }
        }
    }
    let region = if old.is_null() {
        &f["region"]
    } else {
        &old["region"]
    };
    let (name, location) = if region.is_null() {
        if n != 0 {
            return Err(bad(
                "Keep the review at exam level. Start a separate track for a specific finding.",
            ));
        }
        ("Exam review", "Whole exam")
    } else {
        let area = areas::find(region.as_str().ok_or_else(changed)?)?;
        if n == 0 {
            if !exam["reviewed"]
                .as_array()
                .is_some_and(|a| a.contains(region))
            {
                return Err(conflict(
                    "Choose a recorded finding or an exam that explicitly marks this region without a finding.",
                ));
            }
            ("Examined without a finding", area.name.as_str())
        } else {
            if f["region"] != *region {
                return Err(conflict(
                    "Review findings within the original anatomical area.",
                ));
            }
            (text(&f, "name")?, area.name.as_str())
        }
    };
    let root = exam["original_id"].as_i64().unwrap_or(id);
    Ok(
        json!({"exam_id":id,"root_id":root,"number":n,"region":region,"area":location,"name":name,"location":f["location"],"measurements":f["measurements"],"point":f["point"],"photo_id":f["photo_id"],"service_date":exam["service_date"],"provider":exam["provider"],"appointment_id":exam["appointment_id"]}),
    )
}
fn evidence(c: &Connection, pid: i64, v: &Value, src: &Value) -> ApiResult<Value> {
    let d = &v["links"];
    object(d, &["visit", "referral", "specimen"])?;
    let visit = clinical_links::visit(
        c,
        pid,
        &d["visit"],
        text(src, "service_date")?,
        &src["appointment_id"],
    )?;
    let consultation = &d["referral"];
    if !consultation.is_null() {
        object(consultation, &["id", "revision", "contact", "status"])?;
        let r = on_patient(c, pid, "referrals", integer(consultation, "id")?)?;
        check_revision(&r, consultation)?;
        if r["direction"] != "outgoing"
            || r["contact"] != consultation["contact"]
            || r["status"] != consultation["status"]
            || matches!(r["status"].as_str(), Some("cancelled" | "declined"))
        {
            return Err(conflict(
                "Review the selected outgoing referral and its current status.",
            ));
        }
    }
    let specimen = &d["specimen"];
    if !specimen.is_null() {
        object(
            specimen,
            &[
                "id",
                "revision",
                "order_id",
                "reference",
                "label",
                "site",
                "stage",
            ],
        )?;
        let r = on_patient(c, pid, pathology::CASE, integer(specimen, "id")?)?;
        check_revision(&r, specimen)?;
        let order = on_patient(c, pid, pathology::EVENT, integer(&r, "order_id")?)?;
        if r["stage"] == "cancelled"
            || ["order_id", "reference", "stage"]
                .iter()
                .any(|k| r[*k] != specimen[*k])
            || !order["items"].as_array().is_some_and(|items| {
                items.iter().any(|item| {
                    item["label"] == specimen["label"] && item["site"] == specimen["site"]
                })
            })
        {
            return Err(conflict(
                "Review the current pathology request, label and site.",
            ));
        }
    }
    Ok(json!({"visit":visit,"referral":consultation,"specimen":specimen}))
}
fn context(links: &Value) -> ApiResult<Vec<String>> {
    let mut lines = vec![];
    if let Some(id) = links["visit"]["id"].as_i64() {
        lines.push(format!(
            "Visit #{id} · {} · {}",
            text(&links["visit"], "start")?.replace('T', " "),
            text(&links["visit"], "provider")?
        ));
    }
    if let Some(id) = links["referral"]["id"].as_i64() {
        lines.push(format!(
            "Referral #{id} · {} · {}",
            text(&links["referral"], "contact")?,
            text(&links["referral"], "status")?
        ));
    }
    let s = &links["specimen"];
    if s.is_object() {
        lines.push(format!(
            "Pathology · {} · {} · {} · {}",
            text(s, "reference")?,
            text(s, "label")?,
            text(s, "site")?,
            text(s, "stage")?
        ));
    }
    Ok(lines)
}
fn event(c: &Connection, v: &Value) -> ApiResult<Value> {
    let pid = integer(v, "patient_id")?;
    let all = threads(c, pid)?;
    let (action, label) = match v["action"].as_str() {
        Some("start") => ("start", "Tracking started"),
        Some("review") => ("review", "Finding reviewed"),
        Some("plan") => ("plan", "Plan updated"),
        Some("close") => ("close", "Tracking completed"),
        Some("reopen") => ("reopen", "Tracking reopened"),
        Some("void") => ("void", "Tracking retired"),
        _ => return Err(bad("Choose a follow-up action.")),
    };
    let empty = Value::Null;
    let prior = if action == "start" {
        if !v["thread_id"].is_null() || !v["previous_id"].is_null() {
            return Err(changed());
        }
        &empty
    } else {
        let r = all
            .get(&integer(v, "thread_id")?)
            .filter(|r| r["id"] == v["previous_id"] && r["action"] != "void")
            .ok_or_else(changed)?;
        if action != "void" && (r["action"] == "close") != (action == "reopen") {
            return Err(changed());
        }
        r
    };
    let note = input(v, "note", 2000, true)?;
    if action == "void"
        && (v["complete"] != true
            || v["links"] != prior["links"]
            || !auth::current_actor()
                .is_some_and(|a| a.role == "admin" || prior["owner"]["id"] == a.id))
    {
        return Err(conflict(
            "Only the owner or an administrator can retire tracking in error. Keep the original links and confirm the reason.",
        ));
    }
    let ended = matches!(action, "close" | "void");
    let src = if action == "void" {
        if prior["source"]["exam_id"] != v["exam_id"] || prior["source"]["number"] != v["number"] {
            return Err(changed());
        }
        prior["source"].clone()
    } else {
        source(c, pid, v, prior)?
    };
    // More than one previously tracked spot can reference the same clear region.
    if (src["number"] != 0 || src["region"].is_null())
        && matches!(action, "start" | "review" | "reopen")
        && all.iter().any(|(id, h)| {
            v["thread_id"] != *id
                && !matches!(h["action"].as_str(), Some("close" | "void"))
                && h["source"]["number"] == src["number"]
                && h["source"]["exam_id"] == src["exam_id"]
                && h["source"]["region"] == src["region"]
        })
    {
        return Err(conflict("This observation already has an active review."));
    }
    let owner = if ended {
        if !v["owner_id"].is_null()
            || !optional(v, "next_date")?.is_empty()
            || !v["priority"].is_null()
        {
            return Err(bad("A finished track has no new date or assignment."));
        }
        prior["owner"].clone()
    } else {
        clinical_links::owner(c, integer(v, "owner_id")?)?
    };
    let next = if ended {
        Value::Null
    } else {
        let day = canonical_day(text(v, "next_date")?)?;
        if day < date(&src, "service_date")?
            || !matches!(v["priority"].as_str(), Some("routine" | "priority"))
        {
            return Err(bad(
                "Choose a priority and review date on or after the exam.",
            ));
        }
        json!(day)
    };
    let links = if action == "void" {
        prior["links"].clone()
    } else {
        evidence(c, pid, v, &src)?
    };
    if action == "close"
        && (v["complete"] != true
            || prior["links"] != links
            || !auth::current_actor().is_some_and(|a| owner["id"] == a.id)
            || !matches!(links["visit"]["status"].as_str(), None | Some("completed"))
            || !matches!(links["referral"]["status"].as_str(), None | Some("closed"))
            || !matches!(links["specimen"]["stage"].as_str(), None | Some("closed")))
    {
        return Err(conflict(
            "The owner must recheck completed follow-up. Review the current links before closing.",
        ));
    }
    let day = Local::now().date_naive();
    let mut lines = vec![
        format!(
            "Exam #{} · {} · {}",
            src["exam_id"],
            text(&src, "service_date")?,
            text(&src, "name")?
        ),
        note.to_string(),
    ];
    if let Some(when) = next.as_str() {
        lines.push(format!("Review · {when} · {}", text(&owner, "name")?));
    }
    lines.extend(context(&links)?);
    let title = format!("{label} · {}", text(&src, "area")?);
    Ok(
        json!({"patient_id":pid,"thread_id":v["thread_id"],"previous_id":v["previous_id"],"action":action,"source":src,"title":title,"description":lines.join("\n"),"note":note,"service_date":day,"owner":owner,"priority":v["priority"],"next_date":next,"links":links,"status":if ended{"closed"}else{"open"}}),
    )
}
pub(super) async fn sign(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "identity",
            "exam_id",
            "number",
            "action",
            "thread_id",
            "previous_id",
            "owner_id",
            "priority",
            "next_date",
            "note",
            "links",
            "complete",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, TRACK, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, TRACK, &v)?;
    if let Some(p) = prior {
        return Ok(Json(p));
    }
    clinical_links::identity(&tx, &v)?;
    let mut item = event(&tx, &v)?;
    item["request_id"] = v["request_id"].clone();
    item["fingerprint"] = json!(fp);
    let signed = create(&tx, TRACK, item)?;
    tx.commit()?;
    Ok(Json(signed))
}
