//! Local, two-person appointment rooms for the fictional practice.
//! Capabilities, message text and live negotiation data never enter records.
use super::*;
mod illustrations;
mod media;
mod reviews;
pub(crate) use reviews::REVIEW;
use workflow::{create, object, on_patient};
pub(crate) const EVENT: &str = "virtual_visit_events";
pub(crate) const PUBLIC: &[&str] = &["/api/virtual/enter", "/api/virtual/guest"];
pub(crate) const PASSIVE: &str = "/api/virtual/poll";
const INVITE: i64 = 600;
const MEETING: i64 = 3600;
const HEARTBEAT: i64 = 60;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(reviews::routes())
        .route(
            "/virtual.html",
            get(|| async { Html(include_str!("../static/virtual.html")) }),
        )
        .route(
            "/virtual-media.js",
            asset(
                "text/javascript",
                include_str!("../static/virtual-media.js"),
            ),
        )
        .route(
            "/virtual-room.js",
            asset("text/javascript", include_str!("../static/virtual-room.js")),
        )
        .route(
            "/virtual-room.css",
            asset("text/css", include_str!("../static/virtual-room.css")),
        )
        .route(
            "/virtual-guest.js",
            asset(
                "text/javascript",
                include_str!("../static/virtual-guest.js"),
            ),
        )
        .route(
            "/virtual-visits.js",
            asset(
                "text/javascript",
                include_str!("../static/virtual-visits.js"),
            ),
        )
        .route("/api/virtual/invite", post(invite))
        .route("/api/virtual/host", post(host))
        .route(PASSIVE, post(poll))
        .route(PUBLIC[0], post(enter))
        .route(PUBLIC[1], post(guest))
}
fn now() -> i64 {
    Utc::now().timestamp()
}
fn ended() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED,"This visit pass or patient session is no longer active. Ask the practice for another pass.".into())
}
fn inactive() -> ApiError {
    conflict("The virtual visit has ended or its appointment changed. Start a new room.")
}
fn denied() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Only the clinician who opened this room can manage it in the same staff session.".into(),
    )
}
fn prepare(c: &Connection) -> ApiResult<()> {
    c.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS virtual_rooms(
        id INTEGER PRIMARY KEY, patient_id INTEGER UNIQUE NOT NULL,
        host_id INTEGER UNIQUE NOT NULL, staff_session TEXT NOT NULL,
        access_digest TEXT UNIQUE NOT NULL, activated INTEGER NOT NULL,
        expires INTEGER NOT NULL, host_seen INTEGER NOT NULL, guest_seen INTEGER NOT NULL,
        body TEXT NOT NULL);",
    )?;
    let at = now();
    c.execute(
        "DELETE FROM temp.virtual_rooms WHERE expires<=?1
        OR host_seen<=?2 OR (activated=1 AND guest_seen<=?2)
        OR NOT EXISTS(SELECT 1 FROM sessions t INNER JOIN staff s ON s.id=t.staff_id
           WHERE t.session_id=virtual_rooms.staff_session AND t.staff_id=virtual_rooms.host_id
           AND s.active=1 AND s.role IN ('admin','clinician') AND t.expires_at>?1
           AND t.last_active>?1-(SELECT minutes*60 FROM access_policy WHERE id=1))",
        params![at, at - HEARTBEAT],
    )?;
    Ok(())
}
fn available_staff(c: &Connection, h: &HeaderMap) -> ApiResult<(auth::Actor, String)> {
    let actor = auth::current_actor().ok_or_else(denied)?;
    if !auth::permissions::clinical_owner(c, actor.id, &actor.role)? {
        return Err(denied());
    }
    let (serial, _, _) = auth::access::current(c, h)?;
    Ok((actor, serial))
}
fn appointment(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let p = record(c, "patients", pid)?;
    duplicates::consolidation::working(c, pid)?;
    let mut appt = on_patient(c, pid, "appointments", id)?;
    defaults("appointments", &mut appt);
    if matches!(
        p["status"].as_str(),
        Some("inactive" | "archived" | "deceased")
    ) || appt["status"] != "scheduled"
        || !appt["dismissed_at"].is_null()
    {
        return Err(conflict(
            "Choose an active patient and a scheduled appointment that has not been dismissed.",
        ));
    }
    // Confirmations, attendance and changes to clinical notes are independent.
    Ok(
        json!({"patient_id":pid,"appointment_id":id,"start":appt["start"],"provider":appt["provider"],
       "duration_minutes":appt["duration_minutes"],"operatory":appt["operatory"],
       "office_id":appt["office_id"],"location":appt["service_location"],"duration":appt["duration"]}),
    )
}
fn event(c: &Connection, room: &Value, name: &str, details: Value) -> ApiResult<Value> {
    let a = &room["appointment"];
    create(
        c,
        EVENT,
        json!({"patient_id":a["patient_id"],"appointment_id":a["appointment_id"],
        "scheduled_for":a["start"],"provider":a["provider"],"host_id":room["host_id"],"host_name":room["host_name"],
        "visit_id":room["id"],"event":name,"details":details}),
    )
}
fn active(c: &Connection, room: &Value) -> ApiResult<bool> {
    let a = &room["appointment"];
    Ok(
        appointment(c, integer(a, "patient_id")?, integer(a, "appointment_id")?)
            .is_ok_and(|today| today == *a),
    )
}
fn public_view(room: &Value, staff: bool, after: i64) -> Value {
    let admitted = room["phase"] == "admitted";
    let messages: Vec<_> = room["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| admitted && m["seq"].as_i64().is_some_and(|i| i > after))
        .collect();
    let mut result = json!({"phase":room["phase"],"provider":room["appointment"]["provider"],
        "start":room["appointment"]["start"],"host_name":room["host_name"],"expires":room["expires"],
        "messages":messages,"visitor":room["visitor"]});
    result["revision"] = json!(room["revision"].as_i64().unwrap_or_default());
    if admitted {
        result["media"] = media::project(room, staff);
        result["display"] = illustrations::project(room, staff);
    }
    if staff {
        result["visit_id"] = room["id"].clone();
        result["patient_id"] = room["appointment"]["patient_id"].clone();
    }
    result
}
fn save_room(c: &Connection, r: &Value, staff: bool) -> ApiResult<()> {
    let id = integer(r, "id")?;
    let key = if staff { "host_seen" } else { "guest_seen" };
    if c.execute(
        &format!("UPDATE temp.virtual_rooms SET body=?1,{key}=?2 WHERE id=?3"),
        params![r.to_string(), now(), id],
    )? != 1
    {
        return Err(inactive());
    }
    Ok(())
}
fn from_db(raw: &str) -> ApiResult<Value> {
    serde_json::from_str(raw).map_err(|_| inactive())
}
async fn invite(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "appointment_id",
            "start",
            "provider",
            "confirm",
        ],
    )?;
    if v["confirm"] != true {
        return Err(bad("Check the appointment before opening the room."));
    }
    let pid = integer(&v, "patient_id")?;
    let aid = integer(&v, "appointment_id")?;
    let mut c = lock(&db)?;
    let (actor, serial) = available_staff(&c, &h)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let appt = appointment(&tx, pid, aid)?;
    if appt["start"] != v["start"] || appt["provider"] != v["provider"] {
        return Err(conflict(
            "The schedule changed. Refresh before starting the visit.",
        ));
    }
    let prior = {
        let mut q =
            tx.prepare("SELECT body FROM temp.virtual_rooms WHERE patient_id=? OR host_id=?")?;
        q.query_map(params![pid, actor.id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for raw in prior {
        let room = from_db(&raw)?;
        if active(&tx, &room)? {
            return Err(conflict(
                "The patient or clinician already has a visit room. Close it before opening another.",
            ));
        }
        tx.execute(
            "DELETE FROM temp.virtual_rooms WHERE id=?",
            [integer(&room, "id")?],
        )?;
    }
    let at = now();
    let mut room = json!({"host_id":actor.id,"host_name":actor.name,"appointment":appt,"phase":"invited",
        "expires":at+INVITE,"messages":[],"cursor":0});
    let id = integer(&event(&tx, &room, "invited", json!({}))?, "id")?;
    room["id"] = json!(id);
    let pass = portal::secret()?;
    tx.execute("INSERT INTO temp.virtual_rooms(id,patient_id,host_id,staff_session,access_digest,activated,expires,host_seen,guest_seen,body)
       VALUES(?,?,?,?,?,0,?,?,0,?)",params![id,pid,actor.id,serial,sha256_hex(&pass),at+INVITE,at,room.to_string()])?;
    tx.commit()?;
    Ok(Json(json!({"pass":pass,"room":public_view(&room,true,0)})))
}

async fn enter(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["pass", "visitor", "consent"])?;
    let visitor = text(&v, "visitor")?;
    if visitor.len() > 100 || visitor.chars().any(char::is_control) || v["consent"] != true {
        return Err(bad(
            "Enter a short display name and confirm that you agree to this virtual visit.",
        ));
    }
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let raw = tx
        .query_row(
            "SELECT body FROM temp.virtual_rooms WHERE access_digest=? AND activated=0",
            [sha256_hex(text(&v, "pass")?)],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .ok_or_else(ended)?;
    let mut room = from_db(&raw)?;
    if !active(&tx, &room)? || room["phase"] != "invited" {
        tx.execute(
            "DELETE FROM temp.virtual_rooms WHERE id=?",
            [integer(&room, "id")?],
        )?;
        tx.commit()?;
        return Err(ended());
    }
    let token = portal::secret()?;
    let at = now();
    room["visitor"] = json!(visitor);
    room["phase"] = json!("waiting");
    room["revision"] = json!(1);
    room["expires"] = json!(at + MEETING);
    tx.execute("UPDATE temp.virtual_rooms SET access_digest=?,activated=1,expires=?,guest_seen=?,body=? WHERE id=?",
       params![sha256_hex(&token),at+MEETING,at,room.to_string(),integer(&room,"id")?])?;
    auth::patient_scope(integer(&room["appointment"], "patient_id")?, || {
        event(
            &tx,
            &room,
            "waiting",
            json!({"visitor":visitor,"consent":true,"terms":"local-visit-1"}),
        )
    })?;
    tx.commit()?;
    Ok(Json(
        json!({"token":token,"room":public_view(&room,false,0)}),
    ))
}
fn update(c: &Connection, mut room: Value, v: &Value, staff: bool) -> ApiResult<Value> {
    let id = integer(&room, "id")?;
    let after = v
        .get("after")
        .map(|_| integer(v, "after"))
        .transpose()?
        .unwrap_or(0);
    if after < 0 {
        return Err(bad("Check the message position."));
    }
    let verb = text(v, "action")?;
    let mut fields = vec!["action", "after"];
    let mut image = Value::Null;
    let mut chart = Value::Null;
    if staff {
        fields.extend(["visit_id", "patient_id"]);
    }
    match verb {
        "admit" if staff => fields.push("confirm"),
        "message" => fields.push("text"),
        "figure" => fields.extend([
            "operation",
            "illustration_id",
            "reference",
            "receipt",
            "digest",
            "confirm",
        ]),
        "media" => fields.extend(["operation", "generation", "sdp", "camera", "microphone"]),
        _ => {}
    }
    object(v, &fields)?;
    match verb {
        "poll" => {}
        "chart" if staff => {
            chart = illustrations::chart(c, &room)?;
        }
        "admit" if staff => {
            if room["phase"] != "waiting" || v["confirm"] != true {
                return Err(conflict("Check the waiting visitor before admitting them."));
            }
            room["phase"] = json!("admitted");
            event(c, &room, "admitted", json!({"identity_checked":true}))?;
        }
        "figure" if room["phase"] == "admitted" => {
            image = illustrations::operate(c, &mut room, v, staff)?
        }
        "media" if room["phase"] == "admitted" => media::change(&mut room, v, staff)?,
        "message" if room["phase"] == "admitted" => {
            let message = text(v, "text")?;
            if message.len() > 1200 {
                return Err(bad("Keep each temporary message within 1,200 bytes."));
            }
            let seq = integer(&room, "cursor")?
                .checked_add(1)
                .ok_or_else(inactive)?;
            room["cursor"] = json!(seq);
            let items = room["messages"].as_array_mut().ok_or_else(inactive)?;
            items.push(json!({"seq":seq,"text":message,"staff":staff,"sent_at":now()}));
            if items.len() > 80 {
                items.remove(0);
            }
        }
        "leave" => {
            event(
                c,
                &room,
                "ended",
                json!({"ended_by":if staff{"host"}else{"patient"},"previous":room["phase"]}),
            )?;
            c.execute("DELETE FROM temp.virtual_rooms WHERE id=?", [id])?;
            return Ok(json!({"ended":true}));
        }
        _ => return Err(bad("That action is unavailable in this visit.")),
    }
    if verb == "poll" && !illustrations::withdraw_stale(c, &mut room)? {
        let field = if staff { "host_seen" } else { "guest_seen" };
        c.execute(
            &format!("UPDATE temp.virtual_rooms SET {field}=?1 WHERE id=?2 AND {field}<?1"),
            params![now(), id],
        )?;
    } else {
        room["revision"] = json!(
            room["revision"]
                .as_i64()
                .unwrap_or_default()
                .checked_add(1)
                .ok_or_else(inactive)?
        );
        save_room(c, &room, staff)?;
    }
    let mut out = public_view(&room, staff, after);
    if !image.is_null() {
        out["image"] = image;
    }
    if staff && !chart.is_null() {
        out["chart"] = chart;
    }
    Ok(out)
}
fn staff_action(db: &Db, h: &HeaderMap, v: &Value, passive: bool) -> ApiResult<Json<Value>> {
    origin(h)?;
    if (v["action"] == "poll") != passive {
        return Err(bad("Select the appropriate visit action."));
    }
    let mut c = lock(db)?;
    let (actor, serial) = available_staff(&c, h)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let pid = integer(v, "patient_id")?;
    let id = integer(v, "visit_id")?;
    let raw=tx.query_row("SELECT body FROM temp.virtual_rooms WHERE id=? AND patient_id=? AND host_id=? AND staff_session=?",
        params![id,pid,actor.id,serial],|r|r.get::<_,String>(0)).optional()?.ok_or_else(inactive)?;
    let room = from_db(&raw)?;
    if !active(&tx, &room)? {
        tx.execute("DELETE FROM temp.virtual_rooms WHERE id=?", [id])?;
        tx.commit()?;
        return Err(inactive());
    }
    let out = update(&tx, room, v, true)?;
    tx.commit()?;
    Ok(Json(out))
}
async fn poll(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    staff_action(&db, &h, &v, true)
}
async fn host(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    staff_action(&db, &h, &v, false)
}
async fn guest(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let access = auth::token(&h).map_err(|_| ended())?;
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let raw = tx
        .query_row(
            "SELECT body FROM temp.virtual_rooms WHERE access_digest=? AND activated=1",
            [sha256_hex(access)],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .ok_or_else(ended)?;
    let room = from_db(&raw)?;
    if !active(&tx, &room)? {
        tx.execute(
            "DELETE FROM temp.virtual_rooms WHERE id=?",
            [integer(&room, "id")?],
        )?;
        tx.commit()?;
        return Err(ended());
    }
    let pid = integer(&room["appointment"], "patient_id")?;
    let out = auth::patient_scope(pid, || update(&tx, room, &v, false))?;
    tx.commit()?;
    Ok(Json(out))
}
