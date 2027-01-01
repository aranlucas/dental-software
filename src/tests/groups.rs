use super::*;
use chrono::Datelike;
const PREVIEW: &str = "/api/groups/preview";
const BOOK: &str = "/api/groups/book";
async fn post(app: &Router, t: &str, path: &str, body: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, body).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
fn counts(db: &Db) -> (usize, usize, usize, i64) {
    let c = db.lock().unwrap();
    let n = |k| list(&c, k).unwrap_or_default().len();
    (
        n("appointments"),
        n("booking_groups"),
        n("ledger"),
        c.query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
            .unwrap(),
    )
}
fn first() -> String {
    format!("{}-01-31T09:00", Local::now().year() + 1)
}
fn series() -> Value {
    json!({"mode":"series","patient_id":1,"start":first(),"frequency":"months","every":1,"count":4,"skipped":[],"members":[
      {"patient_id":1,"provider":"Dr. Morgan","operatory":"Room 1","duration":30,"reason":"Periodic visit"}
    ]})
}
fn book(plan: &Value, report: &Value) -> Value {
    json!({"plan":plan,"expected":report,"request_id":"series-test-unique-1","confirm":true})
}
fn member(db: &Db) {
    let c = db.lock().unwrap();
    let mut p = record(&c, "patients", 4).unwrap_or_default();
    p["guarantor_id"] = json!(1);
    save(&c, "patients", 4, &p).unwrap_or_else(|e| panic!("{}", e.1));
}
fn family() -> Value {
    json!({"mode":"family","patient_id":1,"start":first(),"skipped":[],"members":[
        {"patient_id":1,"offset":0,"provider":"Dr. Morgan","operatory":"Room 1","duration":30,"reason":"First visit"},
        {"patient_id":4,"offset":30,"provider":"Dr. Morgan","operatory":"Room 1","duration":30,"reason":"Next visit"}]})
}
#[tokio::test]
async fn monthly_anchor_and_conflict_omission_do_not_leave_preview_writes() {
    let (app, t, db) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let billing = demo_staff(&app, &t, "billing").await;
    let mut s = series();
    post(&app, &billing, PREVIEW, s.clone(), 403).await;
    let prior = counts(&db);
    let preview = post(&app, &desk, PREVIEW, s.clone(), 200).await;
    assert_eq!(prior, counts(&db));
    assert_eq!(preview["available"], 4);
    assert!(
        preview["rows"][1]["start"]
            .as_str()
            .unwrap()
            .contains("-02-2")
    );
    assert!(
        preview["rows"][2]["start"]
            .as_str()
            .unwrap()
            .ends_with("-03-31T09:00")
    );
    let blocked = &preview["rows"][2];
    post(&app,&t,"/api/appointments",json!({"patient_id":7,"start":blocked["start"],"end":blocked["end"],"provider":"Dr. Morgan","operatory":"Room 1","reason":"Other patient"}),201).await;
    let prior = counts(&db);
    post(&app, &desk, BOOK, book(&s, &preview), 409).await;
    assert_eq!(prior, counts(&db));
    let report = post(&app, &desk, PREVIEW, s.clone(), 200).await;
    assert_eq!(report["issues"], 1);
    assert!(
        report["rows"][2]["issue"]
            .as_str()
            .unwrap()
            .contains("booked")
    );
    s["skipped"] = json!([2]);
    let clean = post(&app, &desk, PREVIEW, s.clone(), 200).await;
    assert_eq!(clean["available"], 3);
    let group = post(&app, &desk, BOOK, book(&s, &clean), 200).await;
    assert_eq!(group["appointment_ids"].as_array().unwrap().len(), 3);
    let now = counts(&db);
    assert_eq!(now.0, prior.0 + 3);
    assert_eq!(now.2, prior.2);
    assert_eq!(post(&app, &desk, BOOK, book(&s, &clean), 200).await, group);
    assert_eq!(now, counts(&db));
}
#[tokio::test]
async fn family_moves_preserve_history_and_detect_any_intervening_visit_change() {
    let (app, t, db) = demo_with_admin().await;
    let mut f = family();
    post(&app, &t, PREVIEW, f.clone(), 409).await;
    member(&db);
    f["members"][1]["offset"] = json!(15);
    let overlapping = post(&app, &t, PREVIEW, f.clone(), 200).await;
    assert_eq!(overlapping["issues"], 1);
    post(&app, &t, BOOK, book(&f, &overlapping), 409).await;
    assert_eq!(counts(&db).0, 4);
    let f = family();
    let report = post(&app, &t, PREVIEW, f.clone(), 200).await;
    let g = post(&app, &t, BOOK, book(&f, &report), 200).await;
    let ids = &g["appointment_ids"];
    let base = format!("/api/groups/{}", g["id"]);
    let peek = format!("{base}/preview");
    let save = format!("{base}/change");
    let mut move_by = json!({"patient_id":1,"revision":1,"appointment_ids":ids,"action":"move","minutes":30,"reason":"Family request"});
    let prior = counts(&db);
    let preview = post(&app, &t, &peek, move_by.clone(), 200).await;
    assert_eq!(counts(&db), prior);
    assert_eq!(preview["rows"][0]["start"], report["rows"][1]["start"]);
    let current = &preview["rows"][0]["before"];
    post(
        &app,
        &t,
        &format!("/api/appointments/{}/edit", ids[0]),
        json!({"expected_appointment":current,"confirmation":"confirmed"}),
        200,
    )
    .await;
    let previous = counts(&db);
    post(
        &app,
        &t,
        &save,
        json!({"plan":move_by,"expected":preview,"confirm":true}),
        409,
    )
    .await;
    assert_eq!(counts(&db), previous);
    let preview = post(&app, &t, &peek, move_by.clone(), 200).await;
    let moved = post(
        &app,
        &t,
        &save,
        json!({"plan":move_by,"expected":preview,"confirm":true}),
        200,
    )
    .await;
    assert_eq!(moved["revision"], 2);
    post(&app, &t, &peek, move_by.clone(), 409).await;
    let current = record(
        &db.lock().unwrap(),
        "appointments",
        ids[0].as_i64().unwrap(),
    )
    .unwrap_or_default();
    assert_eq!(current["confirmation"], "unconfirmed");
    assert_eq!(current["start"], report["rows"][1]["start"]);
    move_by["revision"] = json!(2);
    move_by["action"] = json!("cancel");
    move_by["minutes"] = json!(0);
    move_by["appointment_ids"] = json!([2]);
    post(&app, &t, &peek, move_by.clone(), 422).await;
    move_by["appointment_ids"] = ids.clone();
    let snap = post(&app, &t, &peek, move_by.clone(), 200).await;
    let change = json!({"plan":move_by,"expected":snap,"confirm":true});
    let output = post(&app, &t, &save, change, 200).await;
    assert_eq!(output["events"].as_array().unwrap().len(), 2);
    let state = authenticated_request(&app, &t, "GET", "/api/state", Value::Null)
        .await
        .1;
    assert!(
        state["appointments"].as_array().unwrap()[4..]
            .iter()
            .all(|a| a["status"] == "cancelled")
    );
    assert_eq!(state["ledger"], json!([]));
    assert_eq!(state["confirmation_events"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn group_operations_reject_malformed_or_ineligible_requests_and_preserve_completed_visits() {
    let (app, t, db) = demo_with_admin().await;
    let mut s = series();
    for (key, val) in [
        ("count", json!(53)),
        ("frequency", json!("invalid")),
        ("every", json!(-1)),
        ("skipped", json!([0, 0])),
        ("skipped", json!([55])),
        ("start", json!("1800-11-11T09:30")),
    ] {
        let mut v = s.clone();
        v[key] = val;
        post(&app, &t, PREVIEW, v, 422).await;
    }
    s["members"][0]["procedure_ids"] = json!([3]);
    post(&app, &t, PREVIEW, s, 422).await;
    let s = series();
    let preview = post(&app, &t, PREVIEW, s.clone(), 200).await;
    let group = post(&app, &t, BOOK, book(&s, &preview), 200).await;
    let visit = &group["appointment_ids"][1];
    let a =
        record(&db.lock().unwrap(), "appointments", visit.as_i64().unwrap()).unwrap_or_default();
    let current = post(
        &app,
        &t,
        &format!("/api/appointments/{visit}/edit"),
        json!({"expected_appointment":a,"status":"completed"}),
        200,
    )
    .await;
    let plan = json!({"patient_id":1,"revision":1,"appointment_ids":group["appointment_ids"],"action":"cancel","minutes":0,"reason":"Cancel selected"});
    let prior = counts(&db);
    post(
        &app,
        &t,
        &format!("/api/groups/{}/preview", group["id"]),
        plan,
        409,
    )
    .await;
    assert_eq!(prior, counts(&db));
    assert_eq!(
        record(&db.lock().unwrap(), "appointments", visit.as_i64().unwrap()).unwrap_or_default(),
        current
    );
}
