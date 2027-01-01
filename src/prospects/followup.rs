use super::*;

pub(super) async fn update(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "id",
            "revision",
            "action",
            "assignee_id",
            "next_on",
            "note",
            "method",
            "outcome",
            "details",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm the inquiry update."));
    }
    let action = text(&v, "action")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut item = current(&tx, &v)?;
    if (item["status"] == "closed") != (action == "reopen") {
        return Err(conflict(
            "Only closed inquiries can reopen. Reopen a closed inquiry before making changes.",
        ));
    }
    let note = compact(&v, "note", true, 500)?;
    let mut event = json!({"note":note,"action":action,"previous_status":item["status"],"previous_assignee":item["assignee"],"previous_date":item["next_on"]});
    let callback = &item["details"]["contact"]["callback"];
    if action != "edit" && !v["details"].is_null()
        || action != "close" && !v["outcome"].is_null()
        || !matches!(action, "attempted" | "contacted") && !v["method"].is_null()
    {
        return Err(bad("Check the fields for this inquiry action."));
    }
    let status = match action {
        "edit" => {
            let d = details(&tx, &v["details"])?;
            if d["contact"]["dob"]
                .as_str()
                .is_some_and(|s| s > item["received_on"].as_str().unwrap_or_default())
            {
                return Err(bad("A birth date must be on or before the inquiry date."));
            }
            if d["site"]["id"] != item["details"]["site"]["id"]
                && holds::preview(&tx, &item)?["held"] == true
            {
                return Err(conflict(
                    "Release the held time before changing the preferred office.",
                ));
            }
            if d == item["details"] {
                return Err(bad("Update the contact, preferences or source first."));
            }
            event["previous"] = item["details"].clone();
            item["details"] = d;
            item["status"].clone()
        }
        "opt_out" => {
            if callback == "none" {
                return Err(conflict("Outbound follow-up is already off."));
            }
            event["previous_callback"] = callback.clone();
            item["details"]["contact"]["callback"] = json!("none");
            item["details"]["contact"]["permission"] = json!(false);
            item["status"].clone()
        }
        "attempted" | "contacted" => {
            let method = text(&v, "method")?;
            let incoming = matches!(method, "incoming_call" | "incoming_email" | "in_person");
            if incoming && action == "attempted"
                || !incoming
                    && (!matches!(method, "phone" | "email")
                        || callback != method
                        || item["details"]["contact"]["permission"] != true)
            {
                return Err(conflict(
                    "Check this person’s request and preferred channel before recording contact.",
                ));
            }
            event["method"] = json!(method);
            event["delivery"] = json!("outside");
            json!(action)
        }
        "release" => {
            holds::release(&tx, &item, "release", note)?;
            item["status"].clone()
        }
        "close" => {
            holds::release(&tx, &item, "close", note)?;
            let outcome = text(&v, "outcome")?;
            if !matches!(
                outcome,
                "declined" | "unreachable" | "duplicate" | "elsewhere" | "resolved" | "other"
            ) {
                return Err(bad("Choose an outcome."));
            }
            event["outcome"] = json!(outcome);
            json!("closed")
        }
        "reopen" => json!("new"),
        "assign" => item["status"].clone(),
        _ => return Err(bad("Choose an inquiry action.")),
    };
    let account = owner(&tx, &v)?;
    let next = if status == "closed" {
        if !v["next_on"].is_null() {
            return Err(bad("A closed inquiry cannot have a pending follow-up."));
        }
        Value::Null
    } else {
        json!(due(&v)?)
    };
    if action == "assign" && account == item["assignee"] && next == item["next_on"] {
        return Err(bad("Change the owner or follow-up date."));
    }
    event["assignee"] = account.clone();
    event["next_on"] = next.clone();
    event["status"] = status;
    item["assignee"] = account;
    item["next_on"] = next;
    transition(&tx, INQUIRY, &mut item, event)?;
    tx.commit()?;
    Ok(Json(item))
}
