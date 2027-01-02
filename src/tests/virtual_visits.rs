use super::implants::state;
use super::ortho::call;
use super::*;
use crate::virtual_visits::{EVENT, PASSIVE};
pub(super) const INVITE: &str = "/api/virtual/invite";
pub(super) const HOST: &str = "/api/virtual/host";
pub(super) const GUEST: &str = "/api/virtual/guest";
pub(super) const ENTER: &str = "/api/virtual/enter";
pub(super) async fn start(a: &Router, t: &str) -> Value {
    let visit = state(a, t).await["appointments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == 2)
        .unwrap()
        .clone();
    json!({"patient_id":1,"appointment_id":2,"start":visit["start"],"provider":visit["provider"],"confirm":true})
}
pub(super) fn host(id: &Value, action: &str) -> Value {
    json!({"patient_id":1,"visit_id":id,"action":action})
}
pub(super) async fn connect(a: &Router, t: &str) -> (Value, String) {
    let data = call(a, t, INVITE, start(a, t).await, 200).await;
    let pass = data["pass"].as_str().unwrap();
    let visit = data["room"]["visit_id"].clone();
    let guest = call(
        a,
        "",
        ENTER,
        json!({"pass":pass,"consent":true,"visitor":"Fictional Alex"}),
        200,
    )
    .await;
    let token = guest["token"].as_str().unwrap().to_owned();
    (visit, token)
}
pub(super) async fn admit(a: &Router, t: &str, visit: &Value) {
    let mut v = host(visit, "admit");
    v["confirm"] = json!(true);
    let admitted = call(a, t, HOST, v, 200).await;
    assert_eq!(admitted["phase"], "admitted");
}
#[tokio::test]
async fn virtual_visits_single_use_consent_admission_message_scope_and_explicit_signout() {
    let (a, t, db) = demo_with_admin().await;
    let before = state(&a, &t).await;
    let req = start(&a, &t).await;
    let data = call(&a, &t, INVITE, req.clone(), 200).await;
    let pass = data["pass"].as_str().unwrap();
    let id = &data["room"]["visit_id"];
    assert_eq!(data["room"]["phase"], "invited");
    call(&a, &t, INVITE, req.clone(), 409).await;
    call(&a, &t, HOST, host(id, "admit"), 409).await;
    let mut entry = json!({"pass":pass,"visitor":"Alex <fictional>","consent":false});
    call(&a, "", ENTER, entry.clone(), 422).await;
    entry["consent"] = json!(true);
    let waiting = call(&a, "", ENTER, entry.clone(), 200).await;
    let token = waiting["token"].as_str().unwrap();
    assert_eq!(waiting["room"]["phase"], "waiting");
    for key in [
        "patient_id",
        "visit_id",
        "provider_id",
        "appointment_id",
        "dob",
        "recorded_by",
        "appointment",
        "pass",
        "host_id",
    ] {
        assert!(waiting["room"].get(key).is_none(), "{key}");
    }
    call(&a, "", ENTER, entry, 401).await;
    call(&a, pass, GUEST, json!({"action":"poll"}), 401).await;
    call(&a, token, "/api/state", Value::Null, 401).await;
    call(
        &a,
        token,
        "/api/portal/action",
        json!({"action":"refresh"}),
        401,
    )
    .await;
    call(&a, &t, GUEST, json!({"action":"poll"}), 401).await;
    call(
        &a,
        token,
        GUEST,
        json!({"action":"admit","confirm":true}),
        422,
    )
    .await;
    let send = json!({"action":"message","text":"transient visitor example"});
    call(&a, token, GUEST, send.clone(), 422).await;
    call(&a, &t, HOST, host(id, "admit"), 409).await;
    admit(&a, &t, id).await;
    call(&a, token, GUEST, send, 200).await;
    let poll = call(&a, &t, PASSIVE, host(id, "poll"), 200).await;
    assert_eq!(poll["visitor"], "Alex <fictional>");
    assert_eq!(poll["messages"][0]["text"], "transient visitor example");
    assert_eq!(poll["messages"][0]["staff"], false);
    let mut reply = host(id, "message");
    reply["text"] = json!("transient clinician example");
    reply["after"] = json!(1);
    let response = call(&a, &t, HOST, reply, 200).await;
    assert_eq!(response["messages"].as_array().unwrap().len(), 1);
    let read = call(&a, token, GUEST, json!({"action":"poll","after":1}), 200).await;
    assert_eq!(read["messages"], response["messages"]);
    assert_eq!(read["messages"][0]["staff"], true);
    let state_during = state(&a, &t).await.to_string();
    for secret in [
        token,
        pass,
        "transient clinician example",
        "transient visitor example",
        "staff_session",
        "access_digest",
    ] {
        assert!(!state_during.contains(secret));
    }
    let left = call(&a, token, GUEST, json!({"action":"leave"}), 200).await;
    assert_eq!(left, json!({"ended":true}));
    call(&a, token, GUEST, json!({"action":"poll"}), 401).await;
    call(&a, &t, PASSIVE, host(id, "poll"), 409).await;
    let after = state(&a, &t).await;
    let rows = after[EVENT].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["event"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["invited", "waiting", "admitted", "ended"]
    );
    assert_eq!(rows[1]["recorded_by"]["role"], "patient_portal");
    assert_eq!(rows[1]["details"]["consent"], true);
    assert_eq!(rows[2]["recorded_by"]["role"], "admin");
    for k in ["appointments", "procedures", "ledger", "notes"] {
        assert_eq!(after[k], before[k]);
    }
    let c = db.lock().unwrap();
    assert_eq!(
        c.query_row("SELECT count(*) FROM temp.virtual_rooms", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM main.sqlite_master WHERE name='virtual_rooms'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
#[tokio::test]
async fn virtual_visits_enforce_host_role_restrictions_and_the_specific_login_that_started_the_room()
 {
    let (a, t, _) = demo_with_admin().await;
    let req = start(&a, &t).await;
    let (id, token) = connect(&a, &t).await;
    for role in ["read_only", "billing", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, INVITE, req.clone(), 403).await;
        call(&a, &u, PASSIVE, host(&id, "poll"), 403).await;
        call(&a, &u, HOST, host(&id, "leave"), 403).await;
        let s = state(&a, &u).await;
        assert_eq!(
            s[EVENT].as_array().unwrap().len(),
            if role == "read_only" { 2 } else { 0 }
        );
    }
    let (_, second) = request(
        &a,
        "POST",
        "/api/auth/login",
        json!({"username":"admin","password":"Fictional-only-passphrase-901!"}),
    )
    .await;
    let second = second["token"].as_str().unwrap();
    call(&a, second, PASSIVE, host(&id, "poll"), 409).await;
    call(&a, second, HOST, host(&id, "leave"), 409).await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &limited, INVITE, req.clone(), 403).await;
    let mut wrong = host(&id, "poll");
    wrong["patient_id"] = json!(4);
    call(&a, &t, PASSIVE, wrong, 409).await;
    call(&a, &t, PASSIVE, host(&id, "leave"), 422).await;
    call(&a, &t, HOST, host(&id, "leave"), 200).await;
    call(&a, token.as_str(), GUEST, json!({"action":"poll"}), 401).await;
    let mut stale = req.clone();
    stale["provider"] = json!("Unassigned");
    call(&a, &t, INVITE, stale, 409).await;
    let mut mismatch = req;
    mismatch["patient_id"] = json!(4);
    call(&a, &t, INVITE, mismatch, 422).await;
}
#[tokio::test]
async fn virtual_visits_do_not_keep_staff_signed_in_and_fail_closed_after_expiry_revocation_or_lost_heartbeat()
 {
    for reason in ["idle", "revoked", "guest_seen", "host_seen", "expires"] {
        let (a, t, db) = demo_with_admin().await;
        let (id, token) = connect(&a, &t).await;
        let age = Utc::now().timestamp() - 20;
        db.lock()
            .unwrap()
            .execute("UPDATE sessions SET last_active=?", [age])
            .unwrap();
        call(&a, &t, PASSIVE, host(&id, "poll"), 200).await;
        {
            let c = db.lock().unwrap();
            assert_eq!(
                c.query_row("SELECT last_active FROM sessions", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                age
            );
            match reason {
                "idle" => c.execute("UPDATE sessions SET last_active=1", []),
                "revoked" => c.execute("DELETE FROM sessions", []),
                column => c.execute(&format!("UPDATE temp.virtual_rooms SET {column}=1"), []),
            }
            .unwrap();
        }
        call(&a, &token, GUEST, json!({"action":"poll"}), 401).await;
        let c = db.lock().unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM temp.virtual_rooms", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

#[tokio::test]
async fn virtual_visits_rescheduling_closes_both_sides_and_a_later_invite_cannot_restore_the_old_guest()
 {
    let (a, t, db) = demo_with_admin().await;
    let (id, token) = connect(&a, &t).await;
    let req = start(&a, &t).await;
    {
        let c = db.lock().unwrap();
        let mut appt = record(&c, "appointments", 2).unwrap_or_default();
        appt["provider"] = json!("Dr. Different");
        save(&c, "appointments", 2, &appt).unwrap_or_else(|e| panic!("{}", e.1));
    }
    call(&a, &token, GUEST, json!({"action":"poll"}), 401).await;
    call(&a, &t, PASSIVE, host(&id, "poll"), 409).await;
    call(&a, &t, INVITE, req, 409).await;
    let (id2, _) = connect(&a, &t).await;
    assert_ne!(id, id2);
    call(&a, &token, GUEST, json!({"action":"poll"}), 401).await;
}
fn media(operation: &str, generation: i64) -> Value {
    json!({"action":"media","generation":generation,"operation":operation})
}
fn header(v: &Value, id: &Value) -> Value {
    let mut data = v.clone();
    data["patient_id"] = json!(1);
    data["visit_id"] = id.clone();
    data
}
#[tokio::test]
async fn virtual_visits_temporary_call_needs_admission_both_connections_and_fresh_offer_answer() {
    let (a, t, db) = demo_with_admin().await;
    let (id, k) = connect(&a, &t).await;
    let join = media("connect", 0);
    call(&a, &k, GUEST, join.clone(), 422).await;
    admit(&a, &t, &id).await;
    let offer = json!({"action":"media","generation":0,"operation":"publish",
        "sdp":"v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\nm=video 9 UDP/TLS/RTP/SAVPF 99\r\na=fingerprint:sha-256 SAMPLE\r\na=candidate:1 1 UDP 1 local.test 9902 typ host\r\n"});
    let mut answer = offer.clone();
    answer["sdp"] = json!(offer["sdp"].as_str().unwrap().replace("SAMPLE", "OTHER"));
    let waiting = call(&a, &t, HOST, header(&join, &id), 200).await;
    assert_eq!(waiting["media"]["local"], true);
    assert_eq!(waiting["media"]["peer"], false);
    call(&a, &t, HOST, header(&offer, &id), 422).await;
    call(&a, &k, GUEST, join, 200).await;
    call(&a, &k, GUEST, answer.clone(), 422).await;
    for (from, to) in [
        ("typ host", "typ relay"),
        ("m=video", "m=application"),
        ("a=fingerprint:", "a=not-a-fingerprint:"),
    ] {
        let mut invalid = offer.clone();
        invalid["sdp"] = json!(offer["sdp"].as_str().unwrap().replace(from, to));
        call(&a, &t, HOST, header(&invalid, &id), 422).await;
    }
    let sent = call(&a, &t, HOST, header(&offer, &id), 200).await;
    assert_eq!(sent["media"]["published"], true);
    assert!(sent["media"]["remote"].is_null());
    call(&a, &t, HOST, header(&answer, &id), 422).await;
    let received = call(&a, &k, GUEST, json!({"action":"poll"}), 200).await;
    assert_eq!(received["media"]["remote"], offer["sdp"]);
    call(&a, &k, GUEST, answer.clone(), 200).await;
    let response = call(&a, &t, PASSIVE, host(&id, "poll"), 200).await;
    assert_eq!(response["media"]["remote"], answer["sdp"]);
    assert!(!state(&a, &t).await.to_string().contains("a=candidate:"));
    let mut devices = media("devices", 0);
    devices["camera"] = json!(true);
    devices["microphone"] = json!(false);
    call(&a, &k, GUEST, devices, 200).await;
    let f = call(&a, &t, PASSIVE, host(&id, "poll"), 200).await;
    assert_eq!(
        f["media"]["devices"],
        json!({"camera":true,"microphone":false})
    );
    let end = call(&a, &k, GUEST, media("disconnect", 0), 200).await;
    assert_eq!(
        end["media"],
        json!({"local":false,"peer":false,"generation":1,"remote":null,"published":false,"devices":null})
    );
    assert_eq!(end["phase"], "admitted");
    call(&a, &k, GUEST, answer, 422).await;
    call(&a, &t, HOST, header(&media("connect", 0), &id), 422).await;
    call(&a, &t, HOST, header(&media("connect", 1), &id), 200).await;
    let raw: String = db
        .lock()
        .unwrap()
        .query_row("SELECT body FROM temp.virtual_rooms", [], |r| r.get(0))
        .unwrap();
    assert!(!raw.contains("a=candidate:"));
}
