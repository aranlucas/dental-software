use super::*;

pub(in crate::portal) fn expire(c: &Connection, id: i64) -> ApiResult<()> {
    c.execute("DELETE FROM temp.patient_access WHERE patient_id=?1 OR EXISTS(SELECT 1 FROM json_each(scope,'$.representatives') AS r WHERE json_extract(r.value,'$.patient_id')=?1)",[id])?;
    Ok(())
}
fn sanitize<T>(v: ApiResult<T>) -> ApiResult<T> {
    v.map_err(|e| if e.0.is_client_error() { invalid() } else { e })
}
fn people(s: &Session) -> ApiResult<&[Value]> {
    Ok(s.scope["representatives"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(invalid)?)
}
fn target<'a>(s: &'a Session, key: &Value) -> ApiResult<&'a Value> {
    people(s)?
        .iter()
        .find(|p| p["key"] == *key)
        .ok_or_else(invalid)
}
pub(in crate::portal) fn validate_access(c: &Connection, s: &Session) -> ApiResult<()> {
    if s.scope["as_of"] != Local::now().date_naive().to_string() {
        return Err(invalid());
    }
    for row in people(s)? {
        let g = sanitize(record(c, GRANT, integer(row, "grant_id")?))?;
        let pid = integer(row, "patient_id")?;
        if g["representative_id"] != s.id()
            || g["patient_id"] != pid
            || g["identity"] != row["identity"]
        {
            return Err(invalid());
        }
        sanitize(valid(c, &g))?;
        sanitize(choices(&row["scopes"], &g["scopes"]))?;
        if includes(&row["scopes"], "balance") {
            let identity = sanitize(billing::identity(c, &record(c, "patients", pid)?))?;
            if row["balance"]["identity"] != identity
                || accounts::summary(c, pid, Local::now().date_naive())?["balance_cents"]
                    != row["balance"]["amount_cents"]
            {
                return Err(invalid());
            }
        }
        if includes(&row["scopes"], "instructions") {
            let active = sanitize(aftercare::view(c, pid, &row["instructions"]))?;
            if active.as_array().map(Vec::len) != row["instructions"].as_array().map(Vec::len) {
                return Err(invalid());
            }
        }
        for v in row["visits"].as_array().into_iter().flatten() {
            let current = sanitize(release::visit(c, pid, integer(v, "id")?))?;
            if ["start", "end", "location", "provider"]
                .iter()
                .any(|k| v[*k] != current[*k])
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}
fn details(c: &Connection, row: &Value) -> ApiResult<Value> {
    let pid = integer(row, "patient_id")?;
    let mut output = json!({"name":row["name"],"key":row["key"]});
    if includes(&row["scopes"], "balance") {
        output["balance_cents"] = row["balance"]["amount_cents"].clone();
    }
    if includes(&row["scopes"], "visits") {
        let mut visits = vec![];
        for released in row["visits"].as_array().into_iter().flatten() {
            let current = sanitize(release::visit(c, pid, integer(released, "id")?))?;
            visits.push(json!({"key":released["key"],"start":released["start"],"end":released["end"],"provider":released["provider"],
            "location":released["location"],"confirmed":current["confirmed"],"can_confirm":includes(&row["scopes"],"confirm")&&current["revision"]==released["revision"]&&current["confirmed"]==false}));
        }
        output["visits"] = json!(visits);
    }
    if includes(&row["scopes"], "instructions") {
        let mut sheets = sanitize(aftercare::view(c, pid, &row["instructions"]))?;
        for sheet in sheets.as_array_mut().ok_or_else(invalid)? {
            let fields = sheet.as_object_mut().ok_or_else(invalid)?;
            fields.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "service_date" | "language" | "title" | "body" | "provider"
                )
            });
        }
        output["instructions"] = sheets;
    }
    Ok(output)
}
pub(in crate::portal) fn view(c: &Connection, s: &Session) -> ApiResult<Value> {
    let choices = people(s)?
        .iter()
        .map(|r| json!({"key":r["key"],"name":r["name"],"scopes":r["scopes"]}))
        .collect::<Vec<_>>();
    let current = if s.scope["selected"].is_null() {
        Value::Null
    } else {
        details(c, target(s, &s.scope["selected"])?)?
    };
    Ok(
        json!({"representatives":choices,"selected":current,"name":s.patient["name"],"practice":office::portal_contact(c)?,"today":s.scope["as_of"],"expires":s.expires}),
    )
}
pub(in crate::portal) fn act(tx: &Connection, s: &mut Session, v: &Value) -> ApiResult<Response> {
    match text(v, "action")? {
        "refresh" => object(v, &["action"])?,
        "representative_select" => {
            object(v, &["action", "key"])?;
            let selection = &v["key"];
            if !selection.is_null() {
                let row = target(s, selection)?;
                audit(tx, "representative_open", GRANT, integer(row, "grant_id")?)?;
            }
            s.scope["selected"] = selection.clone();
            tx.execute(
                "UPDATE temp.patient_access SET scope=? WHERE patient_id=? AND active=1",
                params![s.scope.to_string(), s.id()],
            )?;
        }
        "representative_confirm" => {
            object(v, &["action", "key", "visit_key", "confirm"])?;
            if v["confirm"] != true || v["key"] != s.scope["selected"] {
                return Err(bad("Confirm the selected person and appointment."));
            }
            let row = target(s, &v["key"])?;
            if !includes(&row["scopes"], "confirm") {
                return Err(bad("This pass does not allow confirmation."));
            }
            let released = row["visits"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|x| x["key"] == v["visit_key"])
                .ok_or_else(|| bad("Choose a visit on this pass."))?;
            let visit = json!({"action":"confirm","id":released["id"],"start":released["start"],"revision":released["revision"]});
            update_visit(tx, integer(row, "patient_id")?, &visit, false, s.id())?;
            audit(
                tx,
                "representative_confirm",
                GRANT,
                integer(row, "grant_id")?,
            )?;
        }
        _ => {
            return Err(bad(
                "This action is not available on a representative pass.",
            ));
        }
    }
    Ok(Json(view(tx, s)?).into_response())
}
