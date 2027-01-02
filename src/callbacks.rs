//! Clinical callbacks after appointments, including missed visits. No
//! automatic contact, shared task or change to schedule or checkout.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, optional, signed_attempt};
mod rules;
pub(super) const RULE: &str = "visit_callback_rules";
pub(super) const RUN: &str = "visit_callback_runs";
pub(super) const ENTRY: &str = "visit_callbacks";
pub(super) const RECORDS: &[&str] = &[RULE, RUN, ENTRY];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/callbacks/policy", post(rules::publish))
        .route("/api/callbacks/log", post(log))
        .route(
            "/callbacks.js",
            asset("text/javascript", include_str!("../static/callbacks.js")),
        )
        .route(
            "/callbacks.css",
            asset("text/css", include_str!("../static/callbacks.css")),
        )
        .route(
            "/clinical-links.js",
            asset(
                "text/javascript",
                include_str!("../static/clinical-links.js"),
            ),
        )
}
fn words<'a>(v: &'a Value, k: &str, max: usize, required: bool) -> ApiResult<&'a str> {
    let s = if required {
        text(v, k)?
    } else {
        optional(v, k)?
    };
    if s.chars().count() > max
        || s.chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
    {
        return Err(bad(&format!("Check {k} and use up to {max} characters.")));
    }
    Ok(s)
}
fn priority(v: &Value) -> ApiResult<Value> {
    match v["priority"].as_str() {
        Some("normal" | "priority") => Ok(v["priority"].clone()),
        _ => Err(bad("Choose a callback priority.")),
    }
}
fn owner(c: &Connection, v: &Value) -> ApiResult<Value> {
    if v["owner_id"].is_null() {
        return Ok(Value::Null);
    }
    clinical_links::owner(c, integer(v, "owner_id")?)
}
pub(super) fn snapshot(a: &Value) -> Value {
    json!({"id":a["id"],"patient_id":a["patient_id"],"start":a["start"],"end":a["end"],"provider":a["provider"],"status":a["status"],
 "visit_type_id":a["visit_type_id"],"office_id":a["office_id"],"operatory":a["operatory"],"reason":a["reason"],"procedure_ids":a["procedure_ids"]})
}
fn eligible(a: &Value, now: NaiveDateTime) -> ApiResult<bool> {
    Ok(timestamp(a, "end")? <= now
        || matches!(
            a["status"].as_str(),
            Some("completed" | "broken" | "cancelled")
        ) && timestamp(a, "start")? <= now)
}
fn describe(action: &str) -> ApiResult<&'static str> {
    match action {
        "flag" => Ok("Callback requested"),
        "assign" => Ok("Callback assigned"),
        "attempt" => Ok("Contact attempted"),
        "reached" => Ok("Patient contact"),
        "complete" => Ok("Callback completed"),
        "dismiss" => Ok("Callback removed"),
        "reopen" => Ok("Callback reopened"),
        "addendum" => Ok("Callback addendum"),
        _ => Err(bad("Choose a callback action.")),
    }
}
fn contact(c: &Connection, pid: i64, v: &Value, a: &Value, now: NaiveDateTime) -> ApiResult<Value> {
    if !matches!(
        v["channel"].as_str(),
        Some("phone" | "in_person" | "video" | "other")
    ) || v["verified"] != true
    {
        return Err(bad(
            "Record the channel and confirm the recipient and preferences.",
        ));
    }
    let t = timestamp(v, "at")?;
    if t > now || v["at"] != t.format("%Y-%m-%dT%H:%M").to_string() || !eligible(a, t)? {
        return Err(bad(
            "Document a past contact after the visit or recorded attendance outcome.",
        ));
    }
    let recipient = clinical_links::recipient(c, pid, &v["contact"], t.date())?;
    Ok(json!({"at":v["at"],"channel":v["channel"],"recipient":recipient}))
}
fn event(
    c: &Connection,
    v: &Value,
    item: &Value,
    rules: &[Value],
    current: &BTreeMap<i64, Value>,
    now: NaiveDateTime,
) -> ApiResult<Value> {
    object(
        item,
        &[
            "patient_id",
            "identity",
            "appointment_id",
            "visit",
            "last_id",
            "rule_id",
        ],
    )?;
    let p = clinical_links::identity(c, item)?;
    let pid = integer(&p, "id")?;
    let aid = integer(item, "appointment_id")?;
    let mut a = on_patient(c, pid, "appointments", aid)?;
    defaults("appointments", &mut a);
    let snap = snapshot(&a);
    let prior = current.get(&aid).filter(|p| p["patient_id"] == pid);
    let rule = rules::effective(rules, &a)?;
    if item["visit"] != snap
        || prior.map_or(&Value::Null, |p| &p["id"]) != &item["last_id"]
        || rule.map_or(&Value::Null, |r| &r["id"]) != &item["rule_id"]
    {
        return Err(conflict(
            "A visit, callback or applicable rule changed. Review the current list.",
        ));
    }
    let action = text(v, "action")?;
    let label = describe(action)?;
    let linked = prior.is_some() || rule.is_some();
    let old = prior.unwrap_or(&Value::Null);
    let closed = old["closed"] == true && old["visit"] == snap;
    if action == "addendum" {
        if prior.is_none() {
            return Err(bad("Choose a signed callback entry first."));
        }
    } else if (action == "flag") == linked || (action == "reopen") != closed {
        return Err(conflict(
            "Flag an unlisted visit or reopen a closed callback before updating it.",
        ));
    }
    if matches!(action, "attempt" | "reached" | "complete") && !eligible(&a, now)? {
        return Err(conflict(
            "Wait until the visit ends or record the attendance outcome first.",
        ));
    }
    let mut entry = json!({"patient_id":pid,"appointment_id":aid,"provider":a["provider"],"visit":snap,"action":action,"title":label,"service_date":now.date(),"previous_id":item["last_id"],"rule_id":item["rule_id"]});
    let notes = words(v, "notes", 2000, true)?;
    let mut lines = vec![
        format!(
            "{} · Visit #{aid} · {}",
            label,
            text(&a, "start")?.replace('T', " ")
        ),
        notes.to_owned(),
    ];
    if matches!(action, "attempt" | "reached") {
        let detail = contact(c, pid, v, &a, now)?;
        let recipient = &detail["recipient"];
        let target = if recipient.is_null() {
            "Patient".to_string()
        } else {
            format!(
                "{} ({})",
                text(recipient, "name")?,
                text(recipient, "permission")?
            )
        };
        entry["service_date"] = json!(timestamp(&detail, "at")?.date());
        lines.push(format!(
            "{} · {} · {target}",
            text(&detail, "at")?.replace('T', " "),
            text(&detail, "channel")?.replace('_', " ")
        ));
        entry["contact"] = detail;
    }
    entry["closed"] = json!(match action {
        "addendum" => closed,
        "dismiss" | "complete" => true,
        "reached" => v["resolved"]
            .as_bool()
            .ok_or_else(|| bad("Record whether follow-up is complete."))?,
        _ => false,
    });
    if action == "addendum" {
        for k in ["owner", "priority", "due_date"] {
            entry[k] = old[k].clone();
        }
        if old["visit"] != snap {
            return Err(conflict(
                "Review the changed visit before appending a correction.",
            ));
        }
        lines.push(format!("Regarding callback #{}", old["id"]));
    } else if entry["closed"] == true {
        entry["owner"] = old["owner"].clone();
        if entry["owner"].is_null() {
            entry["owner"] = rule.map_or(Value::Null, |r| r["owner"].clone());
        }
    } else {
        let due = canonical_day(text(v, "due_date")?)?;
        if due < timestamp(&a, "start")?.date() || due < date(&entry, "service_date")? {
            return Err(bad(
                "Choose a next action date on or after the visit and this entry.",
            ));
        }
        entry["owner"] = owner(c, v)?;
        entry["priority"] = priority(v)?;
        entry["due_date"] = json!(due);
        lines.push(format!(
            "Next action · {due} · {} · {}",
            text(v, "priority")?,
            entry["owner"]["name"].as_str().unwrap_or("Unassigned")
        ));
    }
    entry["description"] = json!(lines.join("\n"));
    Ok(entry)
}
async fn log(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let action = text(&v, "action")?;
    let mut keys = vec!["items", "action", "notes", "confirm", "request_id"];
    if matches!(action, "attempt" | "reached") {
        keys.extend(["channel", "at", "verified", "contact"]);
    }
    if action == "reached" {
        keys.push("resolved");
    }
    if matches!(action, "flag" | "assign" | "reopen" | "attempt")
        || action == "reached" && v["resolved"] == false
    {
        keys.extend(["owner_id", "priority", "due_date"]);
    }
    object(&v, &keys)?;
    if v["action"] != action {
        return Err(bad("Check the callback action."));
    }
    let max = if matches!(action, "complete" | "dismiss") {
        50
    } else {
        1
    };
    let items = v["items"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= max)
        .ok_or_else(|| bad("Select one visit, or up to 50 for completion or removal."))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, ENTRY, None, &v)?;
    let (fp, replay) = signed_attempt(&tx, RUN, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let rules = list(&tx, RULE)?;
    let current = list(&tx, ENTRY)?
        .into_iter()
        .map(|e| Ok((integer(&e, "appointment_id")?, e)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let now = Local::now().naive_local();
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for item in items {
        if !seen.insert(integer(item, "appointment_id")?) {
            return Err(bad("Select each visit once."));
        }
        let detail = event(&tx, &v, item, &rules, &current, now)?;
        ids.push(create(&tx, ENTRY, detail)?["id"].clone());
    }
    let result = create(
        &tx,
        RUN,
        json!({"action":action,"entry_ids":ids,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
