use super::*;

pub(super) fn visit(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let mut v = on_patient(c, pid, "appointments", id)?;
    defaults("appointments", &mut v);
    if v["status"] != "scheduled"
        || !v["arrived_at"].is_null()
        || timestamp(&v, "start")?.date() < Local::now().date_naive()
    {
        return Err(conflict("Only upcoming scheduled visits can be shared."));
    }
    Ok(
        json!({"id":id,"start":v["start"],"end":v["end"],"provider":v["provider"],"location":office::public_site(c,&v)?,
        "confirmed":v["confirmation"]=="confirmed","revision":v["confirmation_revision"].as_i64().unwrap_or(0)}),
    )
}
fn selected<'a>(v: &'a Value, k: &str, enabled: bool, max: usize) -> ApiResult<&'a [Value]> {
    if !enabled && v[k].is_null() {
        return Ok(&[]);
    }
    let a = v[k]
        .as_array()
        .ok_or_else(|| bad("Choose the individual records to share."))?;
    if enabled == a.is_empty() || a.len() > max {
        return Err(bad(&format!(
            "Select 1–{max} records per authorized area or leave that area off."
        )));
    }
    Ok(a)
}
/// Build from the reviewed grants in the same transaction as issue.
/// The preview transaction rolls back the handout release audits as well.
fn build(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["representative_id", "people"])?;
    let rep = integer(v, "representative_id")?;
    let recipient = record(c, "patients", rep)?;
    let mut seen = BTreeSet::new();
    let mut people = vec![];
    let mut labels = BTreeSet::new();
    for part in v["people"]
        .as_array()
        .filter(|a| (1..=8).contains(&a.len()))
        .ok_or_else(|| bad("Choose 1–8 people for this pass."))?
    {
        object(
            part,
            &["grant_id", "scopes", "visit_ids", "instruction_ids"],
        )?;
        let g = record(c, GRANT, integer(part, "grant_id")?)?;
        if g["representative_id"] != rep {
            return Err(stale());
        }
        let verified = valid(c, &g)?;
        let pid = integer(&g, "patient_id")?;
        if !seen.insert(pid) {
            return Err(bad("Select each person only once."));
        }
        if !labels.insert(
            text(&verified, "patient")?
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase(),
        ) {
            return Err(bad(
                "These patients have the same display name. Issue separate passes so each person can be identified.",
            ));
        }
        let scopes = choices(&part["scopes"], &g["scopes"])?;
        let mut visits = vec![];
        let mut ids = BTreeSet::new();
        for item in selected(part, "visit_ids", includes(&scopes, "visits"), 20)? {
            let id = item
                .as_i64()
                .filter(|n| ids.insert(*n))
                .ok_or_else(|| bad("Choose each appointment once."))?;
            visits.push(visit(c, pid, id)?);
        }
        let releases = aftercare::release(
            c,
            pid,
            selected(
                part,
                "instruction_ids",
                includes(&scopes, "instructions"),
                10,
            )?,
        )?;
        let handouts = aftercare::view(c, pid, &releases)?;
        let balance = if includes(&scopes, "balance") {
            let patient = record(c, "patients", pid)?;
            let identity = billing::identity(c, &patient)?;
            let summary = accounts::summary(c, pid, Local::now().date_naive())?;
            json!({"identity":identity,"amount_cents":summary["balance_cents"]})
        } else {
            Value::Null
        };
        people.push(json!({"patient_id":pid,"grant_id":g["id"],"name":verified["patient"],"scopes":scopes,"identity":verified["identity"],
         "through":g["through"],"visits":visits,"balance":balance,"instructions":releases,"copies":handouts}));
    }
    let mut out = json!({"representative_id":rep,"name":recipient["name"],"people":people,"day":Local::now().date_naive()});
    out["digest"] = json!(sha256_hex(&out.to_string()));
    Ok(out)
}
pub(super) async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let result = build(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(result))
}
pub(super) async fn issue(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["request", "digest", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Review and confirm the representative’s selection."));
    }
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let mut approved = build(&tx, &v["request"])?;
    if approved["digest"] != v["digest"] {
        return Err(stale());
    }
    let rep = integer(&approved, "representative_id")?;
    for target in approved["people"].as_array_mut().unwrap() {
        target.as_object_mut().unwrap().remove("copies");
        target["key"] = json!(secret()?);
        for row in target["visits"].as_array_mut().unwrap() {
            row["key"] = json!(secret()?);
        }
        audit(
            &tx,
            "representative_pass",
            GRANT,
            integer(target, "grant_id")?,
        )?;
    }
    let scope =
        json!({"representatives":approved["people"],"selected":null,"as_of":approved["day"]});
    let (code, expires) = store_pass(&tx, rep, &scope)?;
    audit(&tx, "representative_pass_issued", "patients", rep)?;
    tx.commit()?;
    Ok(Json(
        json!({"pass":code,"patient_id":rep,"expires_at":expires,"representatives":approved["people"].as_array().unwrap().len()}),
    ))
}
