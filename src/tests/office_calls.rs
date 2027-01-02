use super::implants::state;
use super::ortho::call;
use super::*;
const BOARD: &str = "/api/office-calls/board";
const SIGNAL: &str = "/api/office-calls/signal";
const SEND: &str = "/api/office-calls/request";
const RESPOND: &str = "/api/office-calls/respond";
const PRESET: &str = "/api/office-calls/preset";
async fn board(a: &Router, t: &str) -> Value {
    call(a, t, BOARD, Value::Null, 200).await
}
fn request(b: &Value) -> Value {
    let room = b["stations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "room" && s["label"] == "Room 1")
        .unwrap();
    json!({"station":room,"preset_key":"ready","preset_id":0,"audience":"clinician","confirm":true,"request_id":"an-office-call-0001"})
}
fn respond(c: &Value, action: &str) -> Value {
    json!({"id":c["id"],"revision":c["revision"],"action":action})
}
fn preset() -> Value {
    json!({"key":"ready","previous_id":0,"label":"Provider requested","audience":"clinician","color":"gold","active":true,"confirm":true,"request_id":"office-preset-update-01"})
}
#[tokio::test]
async fn room_requests_protect_patient_data_and_prevent_duplicate_competing_claims() {
    let (a, t, _) = demo_with_admin().await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let other = demo_staff(&a, &t, "billing").await;
    let before = state(&a, &doc).await;
    let req = request(&board(&a, &front).await);
    let mut forged = req.clone();
    forged["patient_id"] = json!(1);
    call(&a, &front, SEND, forged, 422).await;
    let item = call(&a, &front, SEND, req.clone(), 201).await;
    assert_eq!(item["status"], "waiting");
    assert_eq!(item["can_claim"], false);
    assert_eq!(call(&a, &front, SEND, req.clone(), 200).await, item);
    let mut duplicate = req;
    duplicate["request_id"] = json!("a-second-office-call");
    call(&a, &other, SEND, duplicate, 409).await;
    let seen = board(&a, &doc).await;
    assert_eq!(seen["active"][0]["can_claim"], true);
    for value in [
        "Alex Rivera",
        "1990-04-12",
        "patient_id",
        "appointment_id",
        "fingerprint",
        "request_id",
    ] {
        assert!(!seen.to_string().contains(value), "{value}");
    }
    assert_eq!(
        call(&a, &other, SIGNAL, Value::Null, 200).await["requests"],
        json!([])
    );
    let count = call(&a, &doc, SIGNAL, Value::Null, 200).await;
    assert_eq!(count["requests"][0]["id"], item["id"]);
    let poll = format!("{SIGNAL}?since={}", count["revision"]);
    assert!(call(&a, &doc, &poll, Value::Null, 200).await["requests"].is_null());
    call(&a, &other, RESPOND, respond(&item, "claim"), 403).await;
    let help = call(&a, &doc, RESPOND, respond(&item, "claim"), 200).await;
    assert_eq!(help["helper"]["name"], "clinician");
    assert_eq!(
        call(&a, &doc, &poll, Value::Null, 200).await["requests"],
        json!([])
    );
    call(&a, &t, RESPOND, respond(&item, "claim"), 409).await;
    call(&a, &other, RESPOND, respond(&help, "complete"), 403).await;
    let released = call(&a, &doc, RESPOND, respond(&help, "release"), 200).await;
    assert_eq!(released["status"], "waiting");
    assert!(released["helper"].is_null());
    let accepted = call(&a, &t, RESPOND, respond(&released, "claim"), 200).await;
    let done = call(&a, &front, RESPOND, respond(&accepted, "complete"), 200).await;
    assert_eq!(done["status"], "done");
    assert_eq!(done["events"].as_array().unwrap().len(), 4);
    let review = board(&a, &t).await;
    assert_eq!(review["active"], json!([]));
    assert_eq!(review["history"][0]["status"], "done");
    let current = state(&a, &doc).await;
    for k in [
        "workspace_token",
        "appointments",
        "ledger",
        "patients",
        "tasks",
    ] {
        assert_eq!(current[k], before[k]);
    }
}
#[tokio::test]
async fn directed_requests_and_presets_check_staff_station_and_published_versions() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let helper = demo_staff(&a, &t, "billing").await;
    let b = board(&a, &t).await;
    let mut r = request(&b);
    call(&a, &doc, PRESET, preset(), 403).await;
    let saved = call(&a, &t, PRESET, preset(), 201).await;
    call(&a, &t, SEND, r.clone(), 409).await;
    let mut stale = preset();
    stale["request_id"] = json!("office-preset-update-02");
    call(&a, &t, PRESET, stale.clone(), 409).await;
    r["preset_id"] = saved["id"].clone();
    r["audience"] = Value::Null;
    r["recipient"] = json!({"id":3,"role":"billing","name":"Wrong staff"});
    call(&a, &t, SEND, r.clone(), 409).await;
    r["recipient"]["name"] = json!("billing");
    let mut wrong = r.clone();
    wrong["station"]["label"] = json!("Invented");
    call(&a, &t, SEND, wrong, 409).await;
    let sent = call(&a, &t, SEND, r, 201).await;
    stale["previous_id"] = saved["id"].clone();
    stale["active"] = json!(false);
    call(&a, &t, PRESET, stale, 201).await;
    call(&a, &doc, RESPOND, respond(&sent, "claim"), 403).await;
    let received = call(&a, &helper, RESPOND, respond(&sent, "claim"), 200).await;
    assert_eq!(received["label"], "Provider requested");
    call(&a, &t, RESPOND, respond(&received, "cancel"), 200).await;
}
#[tokio::test]
async fn room_requests_expire_without_touching_the_idle_timer_or_auto_acknowledging() {
    let (a, t, db) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let req = request(&board(&a, &t).await);
    let item = call(&a, &t, SEND, req.clone(), 201).await;
    let at = Utc::now().timestamp() - 420;
    {
        let c = db.lock().unwrap();
        c.execute("UPDATE sessions SET last_active=? WHERE staff_id=2", [at])
            .unwrap();
        c.execute(
            "UPDATE records SET data=json_set(data,'$.expires',1) WHERE kind='office_calls'",
            [],
        )
        .unwrap();
    }
    let b = board(&a, &doc).await;
    assert_eq!(b["history"][0]["status"], "expired");
    assert_eq!(b["history"][0]["events"], json!([]));
    assert_eq!(
        call(&a, &doc, SIGNAL, Value::Null, 200).await["requests"],
        json!([])
    );
    assert_eq!(
        db.lock()
            .unwrap()
            .query_row(
                "SELECT last_active FROM sessions WHERE staff_id=2",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        at
    );
    call(&a, &doc, RESPOND, respond(&item, "claim"), 409).await;
    let mut next = req;
    next["request_id"] = json!("replacement-call-after-expiry");
    call(&a, &t, SEND, next, 201).await;
}
#[tokio::test]
async fn office_call_permission_groups_limit_sending_and_read_only_cannot_participate() {
    let (a, t, _) = demo_with_admin().await;
    let office = super::permissions::setup(&a, &t, "receptionist", json!(["messaging"])).await;
    let view = demo_staff(&a, &t, "read_only").await;
    let b = board(&a, &office).await;
    assert_eq!(b["can_send"], false);
    call(&a, &office, SEND, request(&b), 403).await;
    call(&a, &view, BOARD, Value::Null, 403).await;
    call(&a, &view, SIGNAL, Value::Null, 403).await;
    call(&a, &view, SEND, request(&b), 403).await;
}
