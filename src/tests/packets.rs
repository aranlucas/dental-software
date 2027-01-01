use super::*;
use chrono::Months;
const CREATE: &str = "/api/packets/create";
const PREPARE: &str = "/api/packets/prepare";
async fn send(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
pub(super) async fn read(app: &Router, t: &str, date: NaiveDate, status: u16) -> Value {
    let (s, out) = authenticated_request(
        app,
        t,
        "GET",
        &format!("/api/packets/due?day={date}&patient_id=1"),
        Value::Null,
    )
    .await;
    assert_eq!(s, status, "{out}");
    out["rows"].clone()
}
pub(super) async fn template(app: &Router, t: &str, label: &str) -> Value {
    send(
        app,
        t,
        "/api/form-templates/create",
        json!({"title":label,"kind":"consent","body":"Please read","fields":[]}),
        201,
    )
    .await
}
pub(super) async fn sign(app: &Router, t: &str, id: &Value) -> Value {
    send(app,t,&format!("/api/patient-forms/{id}/finalize"),json!({"revision":1,"signer_name":"Alex Rivera","signer_role":"patient","guardian_relationship":"",
    "acknowledged":true,"signature_method":"typed","strokes":[]}),200).await
}
pub(super) fn packet(template: &Value) -> Value {
    json!({"name":"First visit","audience":"new","frequency":"visit","interval":0,"on_update":true,"template_ids":[template["id"]]})
}
pub(super) fn request_forms(q: &Value) -> Value {
    json!({"request_id":"test-enamel-prepare-1","preview":q})
}
fn today() -> NaiveDate {
    Local::now().date_naive()
}

#[tokio::test]
async fn packets_are_scoped_to_visits_and_refuse_replays_against_newer_forms() {
    let (app, t, _) = demo_with_admin().await;
    let doctor = demo_staff(&app, &t, "clinician").await;
    let front = demo_staff(&app, &t, "receptionist").await;
    let reader = demo_staff(&app, &t, "read_only").await;
    let a = template(&app, &t, "First visit").await;
    let b = template(&app, &t, "Second consent").await;
    let mut input = packet(&a);
    input["template_ids"] = json!([a["id"], b["id"]]);
    send(&app, &doctor, CREATE, input.clone(), 403).await;
    send(&app, &t, CREATE, input, 201).await;
    read(&app, &front, today(), 403).await;
    let rows = read(&app, &doctor, today(), 200).await;
    assert_eq!(rows.as_array().unwrap().len(), 1);
    let q = &rows[0];
    assert_eq!(q["appointment_id"], 2);
    assert_eq!(q["lines"][1]["status"], "due");
    let mut stale = request_forms(q);
    stale["preview"]["patient_id"] = json!(4);
    send(&app, &t, PREPARE, stale, 409).await;
    let v = request_forms(q);
    send(&app, &reader, PREPARE, v.clone(), 403).await;
    let prepared = send(&app, &doctor, PREPARE, v.clone(), 200).await;
    assert_eq!(prepared["form_ids"].as_array().unwrap().len(), 2);
    assert_eq!(send(&app, &doctor, PREPARE, v.clone(), 200).await, prepared);
    let mut again = v.clone();
    again["request_id"] = json!("another-unique-key");
    send(&app, &doctor, PREPARE, again, 409).await;
    sign(&app, &doctor, &prepared["form_ids"][1]).await;
    let due = read(&app, &reader, today(), 200).await;
    assert_eq!(due[0]["lines"][1]["status"], "current");
    assert_eq!(due[0]["lines"][0]["status"], "ready");
    let (s, hidden) = authenticated_request(&app, &front, "GET", "/api/state", Value::Null).await;
    assert_eq!(s, 200);
    assert_eq!(hidden["form_packets"], json!([]));
    assert_eq!(hidden["form_dispatches"], json!([]));
    send(&app, &t, "/api/form_packets", json!({}), 404).await;
}

#[tokio::test]
async fn calendar_renewals_exclude_corrections_and_template_changes_are_explicit() {
    let (app, t, db) = demo_with_admin().await;
    let a = template(&app, &t, "Check-in consent").await;
    let mut input = packet(&a);
    input["frequency"] = json!("months");
    input["interval"] = json!(3);
    let created = send(&app, &t, CREATE, input.clone(), 201).await;
    let q = read(&app, &t, today(), 200).await;
    let prepared = send(&app, &t, PREPARE, request_forms(&q[0]), 200).await;
    let id = &prepared["form_ids"][0];
    let signed = sign(&app, &t, id).await;
    let next = today().checked_add_months(Months::new(3)).unwrap();
    let before = read(&app, &t, next.pred_opt().unwrap(), 200).await;
    assert_eq!(before[0]["lines"][0]["status"], "current");
    assert_eq!(before[0]["lines"][0]["next"], next.to_string());
    let correction = send(
        &app,
        &t,
        &format!("/api/patient-forms/{id}/correct"),
        json!({"revision":signed["revision"],"reason":"Confirm detail"}),
        201,
    )
    .await;
    assert_ne!(correction["id"], *id);
    let due = read(&app, &t, next, 200).await;
    assert_eq!(due[0]["lines"][0]["status"], "due");
    send(&app,&t,&format!("/api/form-templates/{}/versions",a["id"]),json!({"title":"Revised consent","body":"Please review","kind":"consent","fields":[],"revision":1}),200).await;
    let after = read(&app, &t, today(), 200).await;
    assert_eq!(after[0]["lines"][0]["status"], "due");
    let mut req = request_forms(&due[0]);
    req["request_id"] = json!("request-newer-vers-2");
    send(&app, &t, PREPARE, req, 409).await;
    input["previous_id"] = created["id"].clone();
    input["revision"] = json!(1);
    input["on_update"] = json!(false);
    let version2 = send(&app, &t, CREATE, input.clone(), 201).await;
    assert_eq!(version2["version"], 2);
    send(&app, &t, CREATE, input, 409).await;
    let rows = read(&app, &t, today(), 200).await;
    assert_eq!(rows[0]["lines"][0]["status"], "current");
    let c = db.lock().unwrap();
    assert_eq!(
        record(&c, "patient_forms", id.as_i64().unwrap()).unwrap_or_default(),
        signed
    );
}

#[tokio::test]
async fn disabled_templates_stop_a_partial_packet_and_its_audit_trail() {
    let (app, t, db) = demo_with_admin().await;
    let a = template(&app, &t, "First consent").await;
    let b = template(&app, &t, "Disable me").await;
    let mut input = packet(&a);
    input["template_ids"] = json!([a["id"], a["id"]]);
    send(&app, &t, CREATE, input.clone(), 422).await;
    input["template_ids"] = json!([a["id"], b["id"]]);
    let enabled = send(&app, &t, CREATE, input, 201).await;
    let (s, _) = authenticated_request(
        &app,
        &t,
        "PUT",
        &format!("/api/form-templates/{}", b["id"]),
        json!({"active":false,"revision":1}),
    )
    .await;
    assert_eq!(s, 200);
    let q = read(&app, &t, today(), 200).await;
    assert_eq!(q[0]["lines"][1]["status"], "unavailable");
    let count = || {
        db.lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let prior = count();
    send(&app, &t, PREPARE, request_forms(&q[0]), 409).await;
    assert_eq!(count(), prior);
    assert!(list(&db.lock().unwrap(), "patient_forms").is_ok_and(|f| f.is_empty()));
    send(
        &app,
        &t,
        &format!("/api/packets/{}/archive", enabled["id"]),
        json!({"revision":1,"reason":"Use a different form"}),
        200,
    )
    .await;
    assert_eq!(read(&app, &t, today(), 200).await, json!([]));
}
