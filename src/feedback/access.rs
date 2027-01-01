use super::*;
pub(crate) const PUBLIC: &[&str] = &["/api/survey/enter", "/api/survey/action"];
fn storage(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS survey_access(
 id INTEGER PRIMARY KEY,reference TEXT NOT NULL UNIQUE,digest TEXT NOT NULL UNIQUE,issued_by INTEGER NOT NULL,role TEXT NOT NULL,
 edition INTEGER NOT NULL,visit INTEGER,expires INTEGER NOT NULL,active INTEGER NOT NULL,scope TEXT NOT NULL,
 UNIQUE(edition,visit));")?;
    c.execute(
        "DELETE FROM temp.survey_access WHERE expires<=?",
        [Utc::now().timestamp()],
    )?;
    Ok(())
}
pub(super) fn retire(c: &Connection, last: &Value) -> ApiResult<()> {
    storage(c)?;
    if let Some(id) = last.as_i64() {
        c.execute("DELETE FROM temp.survey_access WHERE edition=?", [id])?;
    }
    Ok(())
}
pub(super) fn stop_patient(c: &Connection, pid: i64) -> ApiResult<()> {
    storage(c)?;
    c.execute(
        "DELETE FROM temp.survey_access WHERE json_extract(scope,'$.patient_id')=?",
        [pid],
    )?;
    Ok(())
}
pub(super) fn end_visit(c: &Connection, edition: i64, visit: i64) -> ApiResult<()> {
    storage(c)?;
    c.execute(
        "DELETE FROM temp.survey_access WHERE edition=? AND visit=?",
        params![edition, visit],
    )?;
    Ok(())
}
fn unavailable() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        "This survey has ended or is unavailable. Ask staff for a new pass.".into(),
    )
}
fn answered(c: &Connection, root: i64, visit: i64) -> ApiResult<bool> {
    Ok(list(c, RESPONSE)?
        .into_iter()
        .chain(list(c, invitations::DECISION)?)
        .any(|r| r["survey_id"] == root && r["appointment_id"] == visit))
}
fn published(c: &Connection, id: i64) -> ApiResult<Value> {
    latest(c)?
        .into_values()
        .find(|r| r["id"] == id && r["status"] == "published")
        .ok_or_else(|| conflict("Select a current published survey."))
}
pub(super) fn visit(c: &Connection, id: i64) -> ApiResult<Value> {
    let a = record(c, "appointments", id)?;
    let p = record(c, "patients", integer(&a, "patient_id")?)?;
    let day = timestamp(&a, "start")?.date();
    if a["status"] != "completed"
        || day > Local::now().date_naive()
        || !matches!(p["status"].as_str(), Some("active" | "prospective"))
    {
        return Err(conflict("Choose a completed visit for a current patient."));
    }
    Ok(
        json!({"appointment_id":id,"patient_id":p["id"],"start":a["start"],"provider":a["provider"],"operatory":a["operatory"],"date":day,
 "identity":sha256_hex(&json!([p["name"],p["dob"],p["status"]]).to_string())}),
    )
}
pub(super) async fn work(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    storage(&c)?;
    let forms=latest(&c)?.into_values().filter(|r|r["status"]=="published").map(|f|json!({"edition_id":f["id"],"survey_id":root(&f),
 "name":f["name"],"number":f["number"],"mode":f["mode"],"intro":f["intro"],"questions":f["questions"]})).collect::<Vec<_>>();
    let mut st=c.prepare("SELECT reference,issued_by,edition,visit,expires,active FROM temp.survey_access ORDER BY expires")?;
    let passes=st.query_map([],|r| Ok(json!({"reference":r.get::<_,String>(0)?,"issued_by":r.get::<_,i64>(1)?,"edition_id":r.get::<_,i64>(2)?,
  "appointment_id":r.get::<_,Option<i64>>(3)?,"expires":r.get::<_,i64>(4)?,"active":r.get::<_,bool>(5)?})))?.collect::<Result<Vec<_>,_>>()?;
    let stopped = list(&c, invitations::CHOICE)?
        .into_iter()
        .map(|r| Ok((integer(&r, "patient_id")?, r["status"] == "stopped")))
        .collect::<ApiResult<BTreeMap<_, _>>>()?
        .into_iter()
        .filter_map(|(pid, stop)| stop.then_some(pid))
        .collect::<Vec<_>>();
    let seen = list(&c, RESPONSE)?
        .into_iter()
        .chain(
            list(&c, invitations::DECISION)?
                .into_iter()
                .filter(|r| r["choice"] == "decline"),
        )
        .map(|r| json!({"survey_id":r["survey_id"],"appointment_id":r["appointment_id"]}))
        .collect::<Vec<_>>();
    Ok(Json(
        json!({"surveys":forms,"passes":passes,"answered":seen,"stopped":stopped}),
    ))
}
pub(super) async fn issue(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "edition_id",
            "appointment_id",
            "patient_id",
            "name",
            "start",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let a = auth::current_actor().ok_or_else(unavailable)?;
    auth::permissions::welcome(&tx, a.id, &a.role, false)?;
    let edition = integer(&v, "edition_id")?;
    let f = published(&tx, edition)?;
    if v["confirm"] != true {
        return Err(bad("Check how this survey stores responses."));
    }
    let link = if f["mode"] == "visit" {
        let id = integer(&v, "appointment_id")?;
        let key = visit(&tx, id)?;
        let person = record(&tx, "patients", integer(&v, "patient_id")?)?;
        if person["id"] != key["patient_id"]
            || person["name"] != text(&v, "name")?
            || key["start"] != v["start"]
        {
            return Err(conflict("Review the current patient and appointment."));
        }
        if !invitations::available(&tx, integer(&person, "id")?)? {
            return Err(conflict("This patient stopped survey requests."));
        }
        if answered(&tx, root(&f), id)?
            || tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM temp.survey_access WHERE edition=? AND visit=?)",
                params![edition, id],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(conflict(
                "This visit has an open pass or a recorded response for this survey.",
            ));
        }
        key
    } else {
        if ["appointment_id", "patient_id", "name", "start"]
            .iter()
            .any(|k| v.get(k).is_some())
        {
            return Err(bad(
                "Unlinked surveys cannot include patient or visit details.",
            ));
        }
        Value::Null
    };
    if tx.query_row(
        "SELECT count(*) FROM temp.survey_access WHERE issued_by=?",
        [a.id],
        |r| r.get::<_, i64>(0),
    )? >= 30
    {
        return Err(conflict("End earlier passes before issuing more."));
    }
    let pass = portal::secret()?;
    let reference = portal::secret()?;
    let expires = Utc::now().timestamp() + 600;
    tx.execute("INSERT INTO temp.survey_access(reference,digest,issued_by,role,edition,visit,expires,active,scope) VALUES(?,?,?,?,?,?,?,0,?)",
 params![reference,sha256_hex(&pass),a.id,a.role,edition,link["appointment_id"].as_i64(),expires,link.to_string()])?;
    audit(&tx, "survey_issue", EDITION, edition)?;
    tx.commit()?;
    Ok(Json(
        json!({"pass":pass,"reference":reference,"expires":expires}),
    ))
}
pub(super) async fn end(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["reference", "confirm"])?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let a = auth::current_actor().ok_or_else(unavailable)?;
    if v["confirm"] != true {
        return Err(bad("Confirm ending this pass."));
    }
    let s = text(&v, "reference")?;
    let (id, issuer): (i64, i64) = tx
        .query_row(
            "SELECT edition,issued_by FROM temp.survey_access WHERE reference=?",
            [s],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| conflict("This pass has ended."))?;
    if a.role != "admin" && a.id != issuer {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the issuer or administrator can end this pass.".into(),
        ));
    }
    tx.execute("DELETE FROM temp.survey_access WHERE reference=?", [s])?;
    audit(&tx, "survey_end", EDITION, id)?;
    tx.commit()?;
    Ok(Json(json!({"ended":true})))
}
struct Session {
    id: i64,
    form: Value,
    link: Value,
    expires: i64,
}
impl Session {
    fn read(c: &Connection, token: &str, active: bool) -> ApiResult<Self> {
        if token.len() != 32 {
            return Err(unavailable());
        }
        let(id,edition,scope,staff,role,expires):(i64,i64,String,i64,String,i64)=c.query_row("SELECT a.id,a.edition,a.scope,a.issued_by,a.role,a.expires FROM temp.survey_access a JOIN staff s ON a.issued_by=s.id AND s.role=a.role AND s.active=1 WHERE a.digest=? AND a.active=? AND a.expires>?",params![sha256_hex(token),active,Utc::now().timestamp()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?.ok_or_else(unavailable)?;
        auth::permissions::welcome(c, staff, &role, false).map_err(|_| unavailable())?;
        let form = published(c, edition).map_err(|_| unavailable())?;
        let link: Value = serde_json::from_str(&scope).map_err(|_| unavailable())?;
        if form["mode"] == "visit" {
            let visit_id = link["appointment_id"].as_i64().ok_or_else(unavailable)?;
            if visit(c, visit_id).map_err(|_| unavailable())? != link
                || !invitations::available(c, integer(&link, "patient_id")?)?
                || answered(c, root(&form), visit_id)?
            {
                return Err(unavailable());
            }
        } else if !link.is_null() {
            return Err(unavailable());
        }
        Ok(Self {
            id,
            form,
            link,
            expires,
        })
    }
    fn view(&self) -> Value {
        let f = &self.form;
        json!({"expires":self.expires,"name":f["name"],"intro":f["intro"],"mode":f["mode"],"questions":f["questions"],"date":self.link["date"]})
    }
}
pub(super) async fn enter(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["pass"])?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let mut s = Session::read(&tx, text(&v, "pass")?, false)?;
    let token = portal::secret()?;
    s.expires = Utc::now().timestamp() + 900;
    tx.execute(
        "UPDATE temp.survey_access SET active=1,digest=?,expires=? WHERE id=?",
        params![sha256_hex(&token), s.expires, s.id],
    )?;
    tx.commit()?;
    Ok(Json(json!({"token":token,"view":s.view()})))
}
pub(super) async fn respond(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let token = h
        .get(header::AUTHORIZATION)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or_else(unavailable)?;
    let mut c = lock(&db)?;
    storage(&c)?;
    let tx = c.transaction()?;
    let s = Session::read(&tx, token, true)?;
    let result = match text(&v, "action")? {
        "refresh" => {
            object(&v, &["action"])?;
            return Ok(Json(s.view()));
        }
        "exit" => {
            object(&v, &["action"])?;
            json!({"ended":true})
        }
        "submit" => {
            auth::survey_scope(|| answer::save_response(&tx, &s.form, &s.link, &v))?;
            json!({"received":true})
        }
        _ => return Err(bad("Choose a survey action.")),
    };
    tx.execute("DELETE FROM temp.survey_access WHERE id=?", [s.id])?;
    tx.commit()?;
    Ok(Json(result))
}
