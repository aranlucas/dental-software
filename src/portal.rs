//! Patient kiosk. A staff-issued, single-use pass opens a separate patient
//! session. Only the two exact patient endpoints use this credential.
//! Passes and sessions live in SQLite TEMP storage, outside practice backups.
use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Duration;
use rand::{TryRng, rngs::SysRng};
use workflow::object;
pub(super) mod billing;
mod form_receipts;
mod prefill;
pub(crate) mod representatives;
mod wording;

pub(super) const PATIENT_ROUTES: &[&str] = &["/api/portal/enter", "/api/portal/action"];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(representatives::routes())
        .route(
            "/portal.html",
            get(|| async { Html(include_str!("../static/portal.html")) }),
        )
        .route(
            "/portal.js",
            asset("text/javascript", include_str!("../static/portal.js")),
        )
        .route(
            "/portal.css",
            asset("text/css", include_str!("../static/portal.css")),
        )
        .route(
            "/portal-staff.js",
            asset("text/javascript", include_str!("../static/portal-staff.js")),
        )
        .route(
            "/portal-staff.css",
            asset("text/css", include_str!("../static/portal-staff.css")),
        )
        .route("/api/portal/reply", post(reply))
        .route("/api/portal/issue", post(issue))
        .route("/api/portal/revoke", post(revoke))
        .route(PATIENT_ROUTES[0], post(enter))
        .route(PATIENT_ROUTES[1], post(action))
}

fn invalid() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        "This patient pass or session has ended. Ask the front desk for a new pass.".into(),
    )
}
fn prepare(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS patient_access(
      digest TEXT PRIMARY KEY, patient_id INTEGER NOT NULL UNIQUE, issued_by INTEGER NOT NULL,
      issuer_role TEXT NOT NULL, expires INTEGER NOT NULL, active INTEGER NOT NULL, scope TEXT NOT NULL);")?;
    c.execute(
        "DELETE FROM temp.patient_access WHERE expires<=?",
        [Utc::now().timestamp()],
    )?;
    Ok(())
}
pub(crate) fn secret() -> ApiResult<String> {
    let mut bytes = [0_u8; 24];
    SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| bad("Unable to generate patient access"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn released_form(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let form = workflow::on_patient(c, pid, "patient_forms", id)?;
    if form["status"] != "draft"
        || form["answers"] != json!({})
        || form.get("correction").is_some()
        || form.get("prefill").is_some()
        || !matches!(
            form["template_snapshot"]["kind"].as_str(),
            Some("intake" | "consent")
        )
    {
        return Err(conflict(
            "Select only blank, unsigned intake or consent forms",
        ));
    }
    consents::check(c, &form)?;
    translations::check(c, &form)?;
    if !form_receipts::matches_patient(&record(c, "patients", pid)?, &form) {
        return Err(conflict(
            "The form’s patient details changed. Review the chart and prepare a new draft.",
        ));
    }
    Ok(form)
}

fn offers(c: &Connection, pid: i64, v: &Value) -> ApiResult<Vec<Value>> {
    if v.is_null() {
        return Ok(vec![]);
    }
    object(
        v,
        &[
            "start",
            "provider",
            "operatory",
            "duration",
            "count",
            "reason",
        ],
    )?;
    let start = timestamp(v, "start")?;
    let count = integer(v, "count")?;
    let minutes = integer(v, "duration")?;
    let now = Local::now().naive_local();
    if start <= now
        || start > now + Duration::days(365)
        || !(1..=12).contains(&count)
        || !(15..=180).contains(&minutes)
        || minutes % 5 != 0
    {
        return Err(bad(
            "Choose 1–12 future openings within a year, 15–180 minutes long in five-minute steps",
        ));
    }
    let mut slots = Vec::new();
    for n in 0..count {
        let from = start + Duration::minutes(minutes * n);
        let to = from + Duration::minutes(minutes);
        if from.date() != start.date() || to.date() != start.date() {
            return Err(bad("Keep offered times on one day"));
        }
        let mut visit = json!({"patient_id":pid,"provider":text(v,"provider")?,"operatory":text(v,"operatory")?,
          "start":from.format("%Y-%m-%dT%H:%M").to_string(),"end":to.format("%Y-%m-%dT%H:%M").to_string(),
          "reason":text(v,"reason")?,"confirmation":"confirmed","time_locked":true});
        defaults("appointments", &mut visit);
        validate(c, "appointments", &visit, 0)?;
        slots.push(visit);
    }
    Ok(slots)
}

fn store_pass(
    tx: &Connection,
    pid: i64,
    scope: &Value,
) -> ApiResult<(String, chrono::DateTime<Utc>)> {
    let staff = auth::current_actor().ok_or_else(invalid)?;
    let code = secret()?;
    let expiry = Utc::now() + Duration::minutes(10);
    tx.execute("DELETE FROM temp.patient_access WHERE patient_id=?", [pid])?;
    tx.execute("INSERT INTO temp.patient_access(digest,patient_id,issued_by,issuer_role,expires,active,scope) VALUES(?,?,?,?,?,0,?)",
        params![sha256_hex(&code),pid,staff.id,staff.role,expiry.timestamp(),scope.to_string()])?;
    Ok((code, expiry))
}
async fn issue(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "form_ids",
            "form_languages",
            "intake_prefills",
            "show_balance",
            "show_payments",
            "membership_id",
            "payment_request_id",
            "payment_plan_id",
            "walkout_id",
            "financing_id",
            "instruction_ids",
            "summary",
            "offer",
            "booking",
            "case_id",
            "case_revision",
            "decision_id",
            "share_id",
            "allow_uploads",
            "collect_insurance",
            "allow_form_print",
            "contact_review",
            "collect_health",
        ],
    )?;
    let staff = auth::current_actor().ok_or_else(invalid)?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let patient = record(&tx, "patients", pid)?;
    if matches!(
        patient["status"].as_str(),
        Some("archived" | "deceased" | "inactive")
    ) {
        return Err(conflict("Choose an active patient"));
    }
    let ids = v["form_ids"]
        .as_array()
        .filter(|ids| ids.len() <= 20)
        .ok_or_else(|| bad("Choose up to 20 forms"))?;
    let instructions: &[Value] = match v.get("instruction_ids") {
        None => &[],
        Some(value) => value
            .as_array()
            .filter(|a| a.len() <= 10)
            .ok_or_else(|| bad("Choose up to ten instruction sheets."))?,
    };
    let allow_form_print = match v.get("allow_form_print") {
        None | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) if !ids.is_empty() => true,
        _ => {
            return Err(bad(
                "Select at least one form before offering printing of newly signed copies.",
            ));
        }
    };
    let allow_uploads = match v.get("allow_uploads") {
        None => false,
        Some(Value::Bool(x)) => *x,
        _ => return Err(bad("Choose whether to allow file uploads.")),
    };
    let balance = v["show_balance"]
        .as_bool()
        .ok_or_else(|| bad("Select whether to show the balance"))?;
    if ((balance
        || v["show_payments"] == true
        || !v["membership_id"].is_null()
        || !v["payment_request_id"].is_null()
        || !v["payment_plan_id"].is_null()
        || !v["walkout_id"].is_null()
        || !v["financing_id"].is_null())
        && staff.role != "admin")
        || ((!ids.is_empty()
            || !instructions.is_empty()
            || !v["summary"].is_null()
            || !v["case_id"].is_null()
            || !v["decision_id"].is_null()
            || !v["share_id"].is_null()
            || allow_uploads)
            && !matches!(staff.role.as_str(), "admin" | "clinician"))
    {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Your role cannot share these records".into(),
        ));
    }
    let mut forms = serde_json::Map::new();
    let mut languages = json!({});
    let reviewed = if ids.is_empty() {
        Vec::new()
    } else {
        list(&tx, translations::KIND)?
    };
    for id in ids {
        let id = id.as_i64().ok_or_else(|| bad("Invalid form ID"))?;
        let item = released_form(&tx, pid, id)?;
        languages[id.to_string()] = wording::release(&reviewed, &item);
        if forms
            .insert(id.to_string(), item["revision"].clone())
            .is_some()
        {
            return Err(bad("A form can only be assigned once"));
        }
    }
    if v.get("form_languages")
        .is_some_and(|reviewed| reviewed != &languages)
    {
        return Err(conflict(
            "The form language choices changed. Reopen the patient pass and review the available editions.",
        ));
    }
    if !v["case_id"].is_null() {
        let case = workflow::on_patient(&tx, pid, "treatment_cases", integer(&v, "case_id")?)?;
        case_estimates::ensure_current(&tx, &case)?;
        if !matches!(case["status"].as_str(), Some("presented" | "deferred"))
            || case["revision"] != integer(&v, "case_revision")?
        {
            return Err(conflict("Review the current case before releasing options"));
        }
    }
    if !v["booking"].is_null() && !v["offer"].is_null() {
        return Err(bad("Choose one type of booking offer"));
    }
    let booking = booking::release(&tx, pid, &v["booking"])?;
    auth::permissions::portal(
        &tx,
        !v["offer"].is_null(),
        &booking,
        !ids.is_empty(),
        !instructions.is_empty(),
        !v["case_id"].is_null() || !v["decision_id"].is_null(),
        !v["share_id"].is_null() || allow_uploads,
    )?;
    let prefills = prefill::release(&tx, pid, &forms, &v)?;
    let count = booking["slots"].as_array().map_or(0, Vec::len);
    let slots = offers(&tx, pid, &v["offer"])?;
    let locations = slots
        .iter()
        .map(|s| office::public_site(&tx, s))
        .collect::<ApiResult<Vec<_>>>()?;
    let intake = intake::release(&tx, &patient, &v, &staff.role)?;
    let membership = memberships::agreements::release(&tx, pid, &v)?;
    let request = payment_requests::release(&tx, pid, &v)?;
    let finances = billing::release(&tx, &patient, &v)?;
    let walkout = cashier::walkouts::release(&tx, pid, &v)?;
    let financing = financing::agreements::release(&tx, pid, &v)?;
    let summary = summaries::passes::release(&tx, pid, &v["summary"])?;
    let handouts = aftercare::release(&tx, pid, instructions)?;
    let decision = cases::decisions::release(&tx, &patient, &v)?;
    let share = sharing::release(&tx, &patient, &v)?;
    let insurance = coverage_intake::grant(&tx, &patient, &v)?;
    let scope = json!({"insurance":insurance,"form_languages":languages,"intake_prefills":prefills,"signed_forms":{},"allow_form_print":allow_form_print,"summary":summary,"surveys":feedback::invitations::release(&tx,pid)?,"upload":uploads::grant(&patient,allow_uploads),"share_id":share,"opened":[],"case_identity":cases::decisions::identity(&patient),"decision_id":decision,"membership":membership,"payment_request":request,"financing":financing,"instructions":handouts,"walkout":walkout,"booking":booking,"intake":intake,"forms":forms,"finances":finances,"locations":locations,"offers":slots,"case_id":v["case_id"],"case_revision":v["case_revision"]});
    let (code, expiry) = store_pass(&tx, pid, &scope)?;
    audit(&tx, "portal_pass_issued", "patients", pid)?;
    tx.commit()?;
    Ok(Json(
        json!({"pass":code,"summary_id":v["summary"]["id"],"allow_uploads":allow_uploads,"collect_insurance":!insurance.is_null(),"share_id":share,"decision_id":decision,"membership_id":membership["id"],"payment_request_id":request["id"],"payment_plan_id":finances["plan"]["id"],"show_payments":finances["history"]==true,"financing_id":financing["id"],"instruction_count":instructions.len(),"walkout_id":walkout["id"],"expires_at":expiry.to_rfc3339(),"patient_id":pid,"form_count":ids.len(),"prefill_count":prefills.as_object().map_or(0,|m|m.len()),"case_id":v["case_id"],"offer_count":slots.len()+count,"show_balance":balance,"contact_review":intake["contact"].is_object(),"collect_health":intake["health"]}),
    ))
}

pub(crate) fn expire_patient(c: &Connection, pid: i64) -> ApiResult<()> {
    prepare(c)?;
    representatives::expire(c, pid)
}
async fn revoke(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id"])?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    record(&tx, "patients", pid)?;
    representatives::expire(&tx, pid)?;
    audit(&tx, "portal_access_revoked", "patients", pid)?;
    tx.commit()?;
    Ok(Json(json!({"revoked":true})))
}

struct Session {
    patient: Value,
    scope: Value,
    expires: i64,
}
impl Session {
    fn read(c: &Connection, token: &str, active: bool) -> ApiResult<Self> {
        if token.len() != 32 {
            return Err(invalid());
        }
        let (pid,scope,expires):(i64,String,i64)=c.query_row(
            "SELECT a.patient_id,a.scope,a.expires FROM temp.patient_access a JOIN staff s ON a.issued_by=s.id
             WHERE a.digest=? AND a.active=? AND a.expires>? AND s.active=1 AND s.role=a.issuer_role",
            params![sha256_hex(token),active,Utc::now().timestamp()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(invalid)?;
        let patient = record(c, "patients", pid)?;
        if matches!(
            patient["status"].as_str(),
            Some("inactive" | "archived" | "deceased")
        ) {
            return Err(invalid());
        }
        let s = Self {
            patient,
            scope: serde_json::from_str(&scope).map_err(|_| invalid())?,
            expires,
        };
        if s.scope.get("representatives").is_some() {
            representatives::validate_access(c, &s)?;
        }
        Ok(s)
    }
    fn id(&self) -> i64 {
        self.patient["id"].as_i64().unwrap()
    }
    fn released_case(&self, c: &Connection) -> ApiResult<Value> {
        let Some(id) = self.scope["case_id"].as_i64() else {
            return Ok(Value::Null);
        };
        let case = workflow::on_patient(c, self.id(), "treatment_cases", id)?;
        if self.scope["case_identity"] != cases::decisions::identity(&self.patient)
            || case["revision"] != self.scope["case_revision"]
            || !case_estimates::current(c, &case)?
            || !matches!(case["status"].as_str(), Some("presented" | "deferred"))
        {
            return Ok(Value::Null);
        }
        let options = cases::handout::options(&case)?;
        Ok(json!({"id":id,"revision":case["revision"],"name":case["name"],"options":options}))
    }
    fn record_decision(&self, c: &Connection, v: &Value) -> ApiResult<()> {
        object(
            v,
            &[
                "action",
                "id",
                "revision",
                "status",
                "option_index",
                "signer",
                "signature",
                "attest",
            ],
        )?;
        let case = self.released_case(c)?;
        let id = integer(v, "id")?;
        if case["id"] != id || case["revision"] != integer(v, "revision")? {
            return Err(conflict(
                "These options are no longer available. Ask the office to review the case.",
            ));
        }
        choice(v, "status", &["accepted", "declined"])?;
        let mut decision = json!({"patient_id":self.id(),"revision":case["revision"],"status":v["status"],"signer":v["signer"],"signature":v["signature"],"attest":v["attest"],"option_index":v["option_index"]});
        cases::apply_decision(c, id, &mut decision)?;
        team::create_task(
            c,
            json!({"patient_id":self.id(),"title":format!("Review patient decision on case #{id}"),"due_date":Local::now().date_naive()}),
        )?;
        Ok(())
    }
    fn overview(&self, c: &Connection) -> ApiResult<Value> {
        if self.scope.get("representatives").is_some() {
            return representatives::view(c, self);
        }
        let pid = self.id();
        let now = Local::now().naive_local();
        let mut visits = Vec::new();
        for v in patient_records(c, "appointments", pid)? {
            if v["patient_id"] == pid
                && active(&v)
                && v["status"] != "completed"
                && timestamp(&v, "start")?.date() >= now.date()
            {
                visits.push(
                    json!({"id":v["id"],"start":v["start"],"end":v["end"],"provider":v["provider"],
                    "location":office::public_site(c,&v)?,"confirmed":v["confirmation"]=="confirmed","arrived":!v["arrived_at"].is_null(),
                    "confirmation_revision":v["confirmation_revision"].as_i64().unwrap_or(0),
                    "attendance_revision":v["attendance_revision"].as_i64().unwrap_or(0)}),
                );
            }
        }
        visits.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
        let mut forms = Vec::new();
        for (id, revision) in self.scope["forms"].as_object().ok_or_else(invalid)? {
            let id = id.parse().map_err(|_| invalid())?;
            if let Ok(form) = released_form(c, pid, id)
                && &form["revision"] == revision
            {
                forms.push(wording::summary(c, self, &form)?);
            }
        }
        let mut available = Vec::new();
        for (index, offer) in self.scope["offers"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .enumerate()
        {
            let site = office::public_site(c, offer)?;
            if timestamp(offer, "start")? > now
                && self.scope["locations"][index] == site
                && validate(c, "appointments", offer, 0).is_ok()
            {
                available.push(json!({"index":index,"start":offer["start"],"end":offer["end"],"provider":offer["provider"],"reason":offer["reason"],"location":site}));
            }
        }
        let messages = mailbox::view(c, pid)?;
        let finances = billing::view(c, &self.patient, &self.scope["finances"], now.date())?;
        Ok(
            json!({"summary":summaries::passes::info(c,pid,&self.scope["summary"])?,"campaigns":campaigns::portal_view(c,pid)?,"surveys":feedback::invitations::view(c,pid,&self.scope)?,"uploads":uploads::view(c,&self.patient,&self.scope["upload"])?,"shared":sharing::view(c,&self.patient,&self.scope)?,"financing":financing::agreements::view(c,pid,&self.scope["financing"])?,"instructions":aftercare::view(c,pid,&self.scope["instructions"])?,"walkout":cashier::walkouts::view(c,pid,&self.scope["walkout"])?,"practice":office::portal_contact(c)?,"name":self.patient["name"],"today":now.date(),"expires":self.expires,
          "insurance_request":coverage_intake::view(&self.patient,&self.scope["insurance"]),"intake":intake::view(&self.scope["intake"],&self.patient),"visits":visits,"offers":available,"reservations":openings::patient_view(c,pid)?,"booking":booking::patient_view(c,pid,&self.scope["booking"])?,"reminders":reminders::portal_view(c,pid)?,"forms":forms,"signed_forms":form_receipts::available(c,self)?,"messages":messages,"billing":finances["billing"],"payment_request":payment_requests::view(c,pid,&self.scope["payment_request"])?,"membership":memberships::agreements::view(c,pid,&self.scope["membership"])?,"payment_history":finances["payments"],"payment_plan":finances["plan"],"decision_receipts":cases::decisions::portal(c,&self.patient,&self.scope)?,"treatment":self.released_case(c)?}),
        )
    }
}

async fn enter(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["pass"])?;
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let mut session = Session::read(&tx, text(&v, "pass")?, false)?;
    let access = secret()?;
    session.expires = (Utc::now() + Duration::minutes(20)).timestamp();
    tx.execute(
        "UPDATE temp.patient_access SET digest=?,expires=?,active=1 WHERE patient_id=?",
        params![sha256_hex(&access), session.expires, session.id()],
    )?;
    let view = session.overview(&tx)?;
    auth::patient_scope(session.id(), || {
        audit(&tx, "portal_enter", "patients", session.id())
    })?;
    tx.commit()?;
    Ok(Json(json!({"token":access,"view":view})))
}
fn update_visit(
    c: &Connection,
    pid: i64,
    v: &Value,
    arriving: bool,
    portal_id: i64,
) -> ApiResult<()> {
    object(v, &["action", "id", "start", "revision"])?;
    let id = integer(v, "id")?;
    let mut visit = workflow::on_patient(c, pid, "appointments", id)
        .map_err(|_| conflict("This visit is no longer available"))?;
    defaults("appointments", &mut visit);
    let day = timestamp(&visit, "start")?.date();
    let today = Local::now().date_naive();
    let revision = if arriving {
        "attendance_revision"
    } else {
        "confirmation_revision"
    };
    if visit["status"] != "scheduled"
        || !visit["arrived_at"].is_null()
        || visit["start"] != v["start"]
        || day < today
        || visit[revision].as_i64().unwrap_or(0) != integer(v, "revision")?
    {
        return Err(conflict(
            "Visit details have changed. Refresh and review the appointment.",
        ));
    }
    if arriving {
        if day != today {
            return Err(conflict("You can check in on the day of your appointment"));
        }
        attendance::portal_arrival(c, &mut visit)?;
        audit(c, "attendance", "appointments", id)?;
    } else {
        let previous = visit["confirmation"].clone();
        if previous == "confirmed" {
            return Err(conflict("The appointment is already confirmed"));
        }
        visit["confirmation"] = json!("confirmed");
        confirmations::record_change(
            c,
            &mut visit,
            &previous,
            "portal",
            if pid == portal_id {
                "Confirmed in the patient portal"
            } else {
                "Confirmed by an authorized representative in the patient portal"
            },
        )?;
    }
    save(c, "appointments", id, &visit)
}
pub(super) fn receive_message(c: &Connection, pid: i64, v: &Value) -> ApiResult<()> {
    mailbox::send(c, pid, v, true)?;
    Ok(())
}
async fn action(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Response> {
    origin(&headers)?;
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or_else(invalid)?;
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let mut session = Session::read(&tx, bearer, true)?;
    let pid = session.id();
    let result = auth::patient_scope(pid, || -> ApiResult<Response> {
        let kind = text(&v, "action")?;
        if session.scope.get("representatives").is_some() && kind != "exit" {
            return representatives::act(&tx, &mut session, &v);
        }
        match kind {
            "exit" => {
                object(&v, &["action"])?;
                tx.execute("DELETE FROM temp.patient_access WHERE patient_id=?", [pid])?;
                audit(&tx, "portal_exit", "patients", pid)?;
                return Ok(Json(json!({"ended":true})).into_response());
            }
            "refresh" => object(&v, &["action"])?,
            "coverage_submission" => {
                coverage_intake::receive(&tx, &session.patient, &mut session.scope, &v)?;
                tx.execute(
                    "UPDATE temp.patient_access SET scope=? WHERE patient_id=?",
                    params![session.scope.to_string(), pid],
                )?;
            }
            "upload_file" => {
                uploads::submit(&tx, &session.patient, &mut session.scope["upload"], &v)?;
                tx.execute(
                    "UPDATE temp.patient_access SET scope=? WHERE patient_id=?",
                    params![session.scope.to_string(), pid],
                )?;
            }
            "open_file" => {
                let response = sharing::open(&tx, &session.patient, &mut session.scope, &v)?;
                tx.execute(
                    "UPDATE temp.patient_access SET scope=? WHERE patient_id=?",
                    params![session.scope.to_string(), pid],
                )?;
                return Ok(response);
            }
            "received_files" => sharing::acknowledge(&tx, &session.patient, &session.scope, &v)?,
            "membership" => {
                memberships::agreements::respond(&tx, pid, &session.scope["membership"], &v)?
            }
            "payment_response" => {
                payment_requests::respond(&tx, pid, &session.scope["payment_request"], &v)?
            }
            "financing" => {
                financing::agreements::respond(&tx, pid, &session.scope["financing"], &v)?
            }
            "open_summary" | "print_summary" => {
                return Ok(Json(summaries::passes::open(
                    &tx,
                    pid,
                    &session.scope["summary"],
                    &v,
                )?)
                .into_response());
            }
            "acknowledge_summary" => {
                summaries::passes::receipt(&tx, pid, &session.scope["summary"], &v)?
            }
            "acknowledge-instructions" => {
                aftercare::acknowledge(&tx, pid, &session.scope["instructions"], &v)?
            }
            "arrive" | "confirm" => update_visit(&tx, pid, &v, kind == "arrive", pid)?,
            "opening" => openings::patient_reply(&tx, pid, &v)?,
            "answer_survey" | "decline_survey" | "stop_surveys" => {
                feedback::invitations::respond(&tx, pid, &session.scope, &v)?
            }
            "stop_campaigns" => campaigns::portal_stop(&tx, pid, &v)?,
            "stop_reminders" => reminders::portal_stop(&tx, pid, &v)?,
            "booking" => {
                booking::respond(&tx, pid, &session.scope["booking"], &v)?;
                session.scope["booking"] = Value::Null;
                tx.execute(
                    "UPDATE temp.patient_access SET scope=? WHERE patient_id=?",
                    params![session.scope.to_string(), pid],
                )?;
            }
            "book" => {
                object(&v, &["action", "index", "start"])?;
                let slot =
                    usize::try_from(integer(&v, "index")?).map_err(|_| bad("Choose an opening"))?;
                let appointment = session.scope["offers"]
                    .get(slot)
                    .filter(|a| a["start"] == v["start"])
                    .ok_or_else(|| conflict("This opening is no longer available"))?
                    .clone();
                if session.scope["locations"][slot] != office::public_site(&tx, &appointment)? {
                    return Err(conflict(
                        "The location details for this offer changed. Request a fresh invitation.",
                    ));
                }
                if timestamp(&appointment, "start")? <= Local::now().naive_local() {
                    return Err(conflict("Choose a future time"));
                }
                // Revalidate against current provider shifts, room and patient
                // availability while holding the same transaction as the insert.
                let visit = insert(&tx, "appointments", appointment)?;
                audit(
                    &tx,
                    "portal_booking",
                    "appointments",
                    integer(&visit, "id")?,
                )?;
                session.scope["offers"] = json!([]);
                tx.execute(
                    "UPDATE temp.patient_access SET scope=? WHERE patient_id=?",
                    params![session.scope.to_string(), pid],
                )?;
            }
            "decision" => session.record_decision(&tx, &v)?,
            "message" => receive_message(&tx, pid, &v)?,
            "read_messages" => mailbox::patient_seen(&tx, pid, &v)?,
            "contact_review" | "health_intake" => {
                intake::receive(&tx, &session.patient, &mut session.scope["intake"], &v)?;
                tx.execute(
                    "UPDATE temp.patient_access SET scope=? WHERE patient_id=?",
                    params![session.scope.to_string(), pid],
                )?;
            }
            "form_wording" => return Ok(Json(wording::open(&tx, &session, &v)?).into_response()),
            "review_prior" => {
                return Ok(Json(prefill::review(&tx, &mut session, &v)?).into_response());
            }
            "open_form" | "print_form" => {
                return Ok(Json(form_receipts::open(&tx, &session, &v)?).into_response());
            }
            "sign" => {
                object(
                    &v,
                    &[
                        "action",
                        "id",
                        "answers",
                        "translation_id",
                        "prior_fields",
                        "signer_name",
                        "acknowledged",
                        "signer_role",
                        "guardian_relationship",
                        "signature_method",
                        "strokes",
                    ],
                )?;
                let id = integer(&v, "id")?;
                let expected = session.scope["forms"]
                    .get(id.to_string())
                    .ok_or_else(|| bad("This form was not released to you"))?;
                let mut form = released_form(&tx, pid, id)?;
                if &form["revision"] != expected {
                    return Err(conflict(
                        "The office changed this form. Ask for a new pass.",
                    ));
                }
                normalize(&mut v);
                prefill::apply(&tx, &session, &mut form, &v)?;
                wording::apply(&tx, &session, &mut form, &v)?;
                forms::portal_sign(&tx, id, form, &v)?;
                form_receipts::remember(&tx, &mut session, id)?;
            }
            _ => return Err(bad("Unknown portal action")),
        }
        Ok(Json(session.overview(&tx)?).into_response())
    })?;
    tx.commit()?;
    Ok(result)
}

/// The staff reply endpoint intentionally accepts no internal notes, visit
/// confirmation, delivery status or arbitrary sender information.
async fn reply(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let sent = mailbox::send(&tx, pid, &v, false)?;
    tx.commit()?;
    Ok(Json(sent))
}
