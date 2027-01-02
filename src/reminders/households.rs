//! A shared destination is insufficient authority for a combined reminder.
//! Check the household, named scheduling permission, contact and per-patient
//! opt-ins at every preview, print/export and outside contact record.
use super::*;
pub(super) const RECEIPT: &str = "household_reminder_receipts";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/reminder-households.js",
            asset(
                "text/javascript",
                include_str!("../../static/reminder-households.js"),
            ),
        )
        .route("/api/reminders/household/check", post(preview))
        .route("/api/reminders/household/record", post(commit))
}
fn head_id(patient: &Value) -> ApiResult<i64> {
    Ok(patient["guarantor_id"]
        .as_i64()
        .unwrap_or(integer(patient, "id")?))
}
fn allowed_contact(c: &Connection, p: &Value, head: &Value, id: &Value) -> ApiResult<Value> {
    if head_id(p)? != head["id"].as_i64().unwrap_or(0)
        || !head["guarantor_id"].is_null()
        || head["status"] != "active"
    {
        return Err(conflict(
            "Review this patient's current household and guarantor.",
        ));
    }
    if p["id"] == head["id"] {
        if !id.is_null() {
            return Err(bad("A guarantor uses their own contact information."));
        }
        return Ok(Value::Null);
    }
    let contact_id = id
        .as_i64()
        .ok_or_else(|| bad("Choose a linked scheduling contact for this patient."))?;
    let row = on_patient(c, integer(p, "id")?, "patient_contacts", contact_id)?;
    if row["relative_id"] != head["id"]
        || row["name"] != head["name"]
        || !relatives::in_effect(&row)?
        || !row["permissions"]
            .as_array()
            .is_some_and(|s| s.contains(&json!("scheduling")))
    {
        return Err(conflict(
            "The guarantor needs current, linked scheduling permission for this patient.",
        ));
    }
    Ok(row)
}
fn address(p: &Value, head: &Value, contact: &Value, channel: &str) -> ApiResult<(String, String)> {
    let r = json!({"channel":channel});
    let today = Local::now().date_naive();
    let dest = recipient(p, &Value::Null, &r, today)?;
    let other = recipient(head, &Value::Null, &r, today)?;
    if channel == "text"
        && (!dest
            .trim_start_matches('+')
            .chars()
            .all(|x| x.is_ascii_digit() || " .()-".contains(x))
            || !(7..=15).contains(&dest.bytes().filter(u8::is_ascii_digit).count()))
    {
        return Err(conflict(
            "Review the shared mobile number for household texts.",
        ));
    }
    let field = if channel == "email" { "email" } else { "phone" };
    if dest != other
        || (!contact.is_null() && contact[field] != dest)
        || dest.chars().any(char::is_control)
        || (channel == "email"
            && (!dest.contains('@')
                || dest.contains([',', ';'])
                || dest.contains(char::is_whitespace)))
    {
        return Err(conflict(
            "Use one identical destination on the patient, guarantor and scheduling contact.",
        ));
    }
    let digest = sha256_hex(
        &json!([
            channel,
            &dest,
            p["id"],
            p["name"],
            p["dob"],
            p["guarantor_id"],
            head["id"],
            head["name"],
            head["dob"],
            contact["id"],
            contact["revision"]
        ])
        .to_string(),
    );
    Ok((dest, digest))
}
pub(super) fn permission(
    c: &Connection,
    pid: i64,
    selection: &Value,
    blocked: &[String],
) -> ApiResult<Value> {
    if selection.is_null() {
        return Ok(Value::Null);
    }
    object(
        selection,
        &[
            "guarantor_id",
            "contact_id",
            "through",
            "channels",
            "patient_name",
            "recipient_name",
            "destinations",
            "confirm",
        ],
    )?;
    let channels = options(selection, "channels", &["text", "email"])?;
    if channels.is_empty() || selection["confirm"] != true {
        return Err(bad(
            "Confirm permission to combine reminders on each selected channel.",
        ));
    }
    let through = canonical_day(text(selection, "through")?)?;
    if through < Local::now().date_naive() {
        return Err(bad(
            "Choose the last valid day for current household permission.",
        ));
    }
    let p = record(c, "patients", pid)?;
    let head = record(c, "patients", integer(selection, "guarantor_id")?)?;
    if p["name"] != selection["patient_name"] || head["name"] != selection["recipient_name"] {
        return Err(conflict(
            "The patient or recipient name changed. Review household permission again.",
        ));
    }
    let contact = allowed_contact(c, &p, &head, &selection["contact_id"])?;
    let mut proof = json!({});
    for channel in &channels {
        if blocked.contains(channel) {
            return Err(bad("Remove the blocked channel from household reminders."));
        }
        let (dest, digest) = address(&p, &head, &contact, channel)?;
        if selection["destinations"][channel] != dest {
            return Err(conflict(
                "The selected household destination changed. Refresh first.",
            ));
        }
        proof[channel] = json!(digest);
    }
    Ok(
        json!({"guarantor_id":head["id"],"contact_id":contact["id"],"through":through,
      "channels":channels,"proof":proof}),
    )
}

fn verify_choice(
    ctx: &Review<'_>,
    p: &Value,
    head: &Value,
    rule: &Value,
    to: &str,
) -> ApiResult<Value> {
    let pid = integer(p, "id")?;
    let settings = ctx.preferences.get(&pid).unwrap_or(&Value::Null);
    let auth = &settings["household"];
    if auth.is_null()
        || auth["guarantor_id"] != head["id"]
        || date(auth, "through")? < ctx.now.date()
        || !auth["channels"]
            .as_array()
            .is_some_and(|s| s.contains(&rule["channel"]))
    {
        return Err(conflict(
            "Check current household reminder permission for every selected patient and the guarantor.",
        ));
    }
    let contact = allowed_contact(ctx.db, p, head, &auth["contact_id"])?;
    let channel = text(rule, "channel")?;
    let (dest, digest) = address(p, head, &contact, channel)?;
    if auth["proof"][channel] != digest
        || dest != to
        || recipient(p, settings, rule, ctx.now.date())? != dest
    {
        return Err(conflict(
            "Contact details or household permission changed. Review the choices again.",
        ));
    }
    Ok(settings["id"].clone())
}
fn language(r: &Value, p: &Value) -> ApiResult<String> {
    if let Some(info) = wording::select(r, p)?.language {
        if info["mode"] == "fallback" {
            return Err(conflict(
                "Use separate reminders when a language has no matching wording.",
            ));
        }
        return Ok(text(&info, "code")?.to_lowercase());
    }
    Ok(p["language"].as_str().unwrap_or("").trim().to_lowercase())
}
struct Bundle {
    doc: Value,
    items: Vec<Value>,
}
fn assemble(c: &Connection, v: &Value) -> ApiResult<Bundle> {
    object(v, &["items"])?;
    let selected = v["items"]
        .as_array()
        .filter(|s| (2..=20).contains(&s.len()))
        .ok_or_else(|| bad("Choose 2–20 prepared appointment reminders."))?;
    let ctx = Review::new(c)?;
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for chosen in selected {
        object(chosen, &["id", "patient_id", "revision"])?;
        let id = integer(chosen, "id")?;
        if !seen.insert(id) {
            return Err(bad("Choose each reminder once."));
        }
        let item = on_patient(c, integer(chosen, "patient_id")?, ITEMS, id)?;
        check_revision(&item, chosen)?;
        if item["status"] != "pending" {
            return Err(conflict("One of these reminders is no longer pending."));
        }
        let d = &item["draft"];
        if !matches!(d["channel"].as_str(), Some("email" | "text"))
            || !matches!(d["event"].as_str(), Some("confirmation" | "appointment"))
        {
            return Err(bad(
                "Combine only confirmation requests or appointment reminders by email or text.",
            ));
        }
        ctx.rebuild(d, false)?;
        items.push(item);
    }
    items.sort_by(|a, b| {
        (a["draft"]["source_date"].as_str(), a["id"].as_i64())
            .cmp(&(b["draft"]["source_date"].as_str(), b["id"].as_i64()))
    });
    if items
        .iter()
        .all(|i| i["patient_id"] == items[0]["patient_id"])
    {
        return Err(bad("Choose at least two members of a household."));
    }
    let first = &items[0]["draft"];
    let rule = record(c, RULE, integer(first, "rule_id")?)?;
    let initial = record(c, "patients", integer(first, "patient_id")?)?;
    let head = record(c, "patients", head_id(&initial)?)?;
    let dest = text(first, "destination")?;
    let approval = verify_choice(&ctx, &head, &head, &rule, dest)?;
    let lang = language(&rule, &head)?;
    let day = timestamp(first, "source_date")?.date();
    let email = first["channel"] == "email";
    let mut parts = Vec::new();
    let mut patients = Vec::new();
    for item in &items {
        let d = &item["draft"];
        let person = record(c, "patients", integer(item, "patient_id")?)?;
        if head_id(&person)? != integer(&head, "id")?
            || d["rule_id"] != first["rule_id"]
            || d["destination"] != dest
            || timestamp(d, "source_date")?.date() != day
        {
            return Err(conflict(
                "Choose one household, appointment date, reminder rule and shared destination.",
            ));
        }
        verify_choice(&ctx, &person, &head, &rule, dest)?;
        if language(&rule, &person)? != lang {
            return Err(conflict(
                "All messages and the guarantor must use the same language. Keep these reminders separate.",
            ));
        }
        if email && d["subject"] != first["subject"] {
            return Err(conflict(
                "Combine emails only when the reviewed subjects are identical.",
            ));
        }
        parts.push(text(d, "body")?);
        patients.push(json!({"name":d["name"],"at":d["source_date"]}));
    }
    let body = parts.join("\n\n");
    if body.chars().count() > if email { 20000 } else { 480 } {
        return Err(conflict(
            "The combined message is too long. Choose fewer appointments.",
        ));
    }
    let mut doc = json!({"recipient":head["name"],"channel":first["channel"],"destination":dest,"date":day,
      "subject":if email{&first["subject"]}else{&Value::Null},"language":first["language"]["code"],
      "body":body,"appointments":patients});
    doc["digest"] = json!(sha256_hex(&json!([&doc, &items, approval]).to_string()));
    Ok(Bundle { doc, items })
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    auth::permissions::guard(&c, RECEIPT, None, &v)?;
    let bundle = assemble(&c, &v)?;
    audit(
        &c,
        "review_household_reminders",
        ITEMS,
        integer(&bundle.items[0], "id")?,
    )?;
    Ok(Json(bundle.doc))
}
async fn commit(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["selection", "digest", "note", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, RECEIPT, None, &v)?;
    let (fp, existing) = workflow::signed_attempt(&tx, RECEIPT, &v)?;
    if let Some(done) = existing {
        return Ok(Json(done));
    }
    let mut bundle = assemble(&tx, &v["selection"])?;
    if bundle.doc["digest"] != v["digest"] {
        return Err(conflict(
            "The combined reminder changed. Review it before recording contact.",
        ));
    }
    let ids = bundle.items.iter().map(|x| &x["id"]).collect::<Vec<_>>();
    let log = create(
        &tx,
        RECEIPT,
        json!({"item_ids":ids,"count":ids.len(),"digest":v["digest"],"note":clean(&v,"note",500)?,
       "channel":bundle.doc["channel"],"date":bundle.doc["date"],"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    // Every chart gets just its own part and an opaque reference to the
    // outcome. The combined text is never stored as a patient message.
    for item in &mut bundle.items {
        let d = &item["draft"];
        let m = create(
            &tx,
            "communications",
            json!({"patient_id":item["patient_id"],"direction":"outbound","channel":d["channel"],
           "subject":d["subject"],"body":d["body"],"outcome":"recorded","delivery":"staff_recorded","reminder_item_id":item["id"],"appointment_id":d["source_id"]}),
        )?;
        transition(
            &tx,
            ITEMS,
            item,
            json!({"status":"recorded","note":"Part of a household reminder recorded by staff.",
            "communication_id":m["id"],"household_receipt_id":log["id"]}),
        )?;
    }
    tx.commit()?;
    Ok(Json(log))
}
