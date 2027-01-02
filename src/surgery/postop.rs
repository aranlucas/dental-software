//! Follow-up belongs to a specific disposition. A replacement departure
//! creates a fresh work item and never inherits a previous closure.
use super::*;
pub(super) const FOLLOW: &str = "surgery_followups";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/surgery/followup", post(sign))
        .route(
            "/surgery-followup.js",
            asset(
                "text/javascript",
                include_str!("../../static/surgery-followup.js"),
            ),
        )
}
fn follow_time(v: &Value, departure: &Value, previous: Option<&Value>) -> ApiResult<NaiveDateTime> {
    let t = timestamp(v, "at")?;
    if v["at"] != t.format("%Y-%m-%dT%H:%M").to_string()
        || t > Local::now().naive_local()
        || t < timestamp(departure, "at")?
    {
        return Err(bad(
            "Record a contact or review after departure and no later than now.",
        ));
    }
    if let Some(p) = previous
        && timestamp(p, "at")? > t
    {
        return Err(conflict(
            "Keep each follow-up at or after the preceding review.",
        ));
    }
    Ok(t)
}
fn step(
    c: &Connection,
    v: &Value,
    case: &Value,
    d: &Value,
    previous: Option<&Value>,
) -> ApiResult<Value> {
    let pid = integer(case, "patient_id")?;
    let when = follow_time(v, d, previous)?;
    let action = &v["action"];
    let label = match action.as_str() {
        Some("assign") => "Follow-up assigned",
        Some("attempt") => "Contact attempted",
        Some("contact") => "Patient contact",
        Some("review") => "Postoperative review",
        Some("close") => "Follow-up closed",
        Some("reopen") => "Follow-up reopened",
        _ => return Err(bad("Choose a postoperative action.")),
    };
    let closed = action == "close";
    if previous.is_some_and(|p| p["action"] == "close") != (action == "reopen") {
        return Err(conflict(
            "Reopen a closed follow-up before documenting more activity.",
        ));
    }
    let contact = matches!(action.as_str(), Some("contact" | "attempt"));
    if (contact
        && (!matches!(
            v["channel"].as_str(),
            Some("phone" | "video" | "in_person" | "other")
        ) || v["verified"] != true))
        || !contact
            && (!v["channel"].is_null() || !v["contact"].is_null() || !v["verified"].is_null())
    {
        return Err(bad(
            "Choose the contact channel and confirm the documented contact details for a contact or attempt.",
        ));
    }
    let recipient = clinical_links::recipient(c, pid, &v["contact"], when.date())?;
    let owner = clinical_links::owner(c, integer(v, "owner_id")?)?;
    let next = optional(v, "next_date")?;
    if closed {
        if !next.is_empty() || !v["priority"].is_null() || !v["visit"].is_null() {
            return Err(bad("Close a review without scheduling another action."));
        }
    } else if !matches!(v["priority"].as_str(), Some("normal" | "priority"))
        || canonical_day(next)? < when.date()
    {
        return Err(bad(
            "Choose a priority and a next action date on or after the recorded activity.",
        ));
    }
    let visit =
        clinical_links::visit(c, pid, &v["visit"], text(d, "at")?, &case["appointment_id"])?;
    let notes = input(v, "notes", 2500, true)?;
    let plan = input(v, "plan", 1500, !closed)?;
    let mut lines = vec![
        format!("{} · {label}", when.format("%Y-%m-%d %H:%M")),
        format!("Owner · {}", text(&owner, "name")?),
    ];
    if contact {
        let name = if recipient.is_null() {
            "Patient".to_owned()
        } else {
            format!(
                "{} ({})",
                text(&recipient, "name")?,
                text(&recipient, "permission")?
            )
        };
        lines.push(format!(
            "{name} · {}",
            text(v, "channel")?.replace('_', " ")
        ));
    }
    lines.push(notes.to_string());
    if !plan.is_empty() {
        lines.push(format!("Plan · {plan}"));
    }
    if !closed {
        lines.push(format!("Next review · {next} · {}", text(v, "priority")?));
    }
    if !visit.is_null() {
        lines.push(format!(
            "Linked visit #{} · {} · {}",
            visit["id"],
            text(&visit, "start")?.replace('T', " "),
            text(&visit, "provider")?
        ));
    }
    Ok(
        json!({"title":label,"service_date":when.date(),"at":v["at"],"action":action,"owner":owner,"contact":recipient,"channel":v["channel"],"notes":notes,"plan":plan,"priority":v["priority"],"next_date":next,"visit":visit,"surgery_summary":lines.join("\n")}),
    )
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "identity",
            "case_id",
            "revision",
            "departure_id",
            "last_id",
            "supersedes_id",
            "reason",
            "at",
            "action",
            "channel",
            "contact",
            "verified",
            "notes",
            "plan",
            "owner_id",
            "priority",
            "next_date",
            "visit",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, FOLLOW, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, FOLLOW, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    let pid = integer(&v, "patient_id")?;
    clinical_links::identity(&tx, &v)?;
    let case = on_patient(&tx, pid, CASE, integer(&v, "case_id")?)?;
    check_revision(&case, &v)?;
    let timeline = timeline::active_entries(&tx, &case)?;
    let d = timeline
        .values()
        .find(|r| r["action"] == "disposition" && r["id"] == v["departure_id"])
        .ok_or_else(|| conflict("Review the current disposition first."))?;
    let history = list(&tx, FOLLOW)?
        .into_iter()
        .filter(|r| r["case_id"] == case["id"] && r["departure_id"] == d["id"])
        .collect::<Vec<_>>();
    if history.last().map_or(&Value::Null, |r| &r["id"]) != &v["last_id"] {
        return Err(conflict("This follow-up changed. Review the latest entry."));
    }
    let correcting = !v["supersedes_id"].is_null();
    if correcting && v["supersedes_id"] != v["last_id"] {
        return Err(conflict("Choose the latest entry to correct."));
    }
    let reason = input(&v, "reason", 1000, correcting)?;
    if !correcting && !reason.is_empty() {
        return Err(bad("Choose an entry before recording a correction."));
    }
    let replaced = history
        .iter()
        .filter_map(|r| r["supersedes_id"].as_i64())
        .collect::<BTreeSet<_>>();
    let previous = history
        .iter()
        .rev()
        .filter(|r| !replaced.contains(&r["id"].as_i64().unwrap_or_default()))
        .nth(usize::from(correcting));
    let mut entry = step(&tx, &v, &case, d, previous)?;
    for k in [
        "case_id",
        "departure_id",
        "patient_id",
        "last_id",
        "supersedes_id",
        "request_id",
    ] {
        entry[k] = v[k].clone();
    }
    entry["provider"] = case["surgeon"].clone();
    entry["appointment_id"] = case["appointment_id"].clone();
    entry["reason"] = json!(reason);
    entry["fingerprint"] = json!(fp);
    let saved = create(&tx, FOLLOW, entry)?;
    tx.commit()?;
    Ok(Json(saved))
}
