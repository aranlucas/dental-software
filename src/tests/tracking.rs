use super::implants::state;
use super::ortho::{call, date_at};
use super::prospects::{NEW, REGISTER, go, inquiry, review};
use super::*;
const REVIEW: &str = "/api/prospects/monitor";
const TRACK: &str = "/api/prospects/track";
fn slot() -> Value {
    json!({"start":format!("{}T11:30",date_at(10).as_str().unwrap()),"minutes":30,"provider":"Dr. Morgan","operatory":"Room 1","reason":"Fictional appointment"})
}
fn visit(pid: i64) -> Value {
    let mut a = slot();
    a.as_object_mut().unwrap().remove("minutes");
    a["patient_id"] = json!(pid);
    a["end"] = json!(format!("{}T12:00", date_at(10).as_str().unwrap()));
    a
}
async fn registration(a: &Router, t: &str, n: i64, patient: Option<i64>, book: bool) -> Value {
    let mut input = inquiry();
    input["request_id"] = json!(format!("registration-reception-{n}"));
    let item = call(a, t, NEW, input, 200).await;
    let mut post = go(&review(a, t, &item).await);
    if let Some(pid) = patient {
        post["new_status"] = Value::Null;
        post["patient_id"] = json!(pid);
    }
    if book {
        post["appointment"] = slot();
    }
    call(a, t, REGISTER, post, 200).await
}
async fn snapshot(a: &Router, t: &str, r: &Value) -> Value {
    call(a, t, REVIEW, json!({"registration_id":r["id"]}), 200).await
}
fn update(s: &Value, k: &str) -> Value {
    json!({"registration_id":s["registration_id"],"action":k,"digest":s["digest"],"note":"Front desk verification","confirm":true,
    "request_id":format!("first-visit-followup-{}-{}-{k}",s["registration_id"],s["previous_id"])})
}
#[tokio::test]
async fn tracking_later_visit_is_manually_linked_once_and_can_be_corrected_without_touching_the_chart()
 {
    let (a, t, _) = demo_with_admin().await;
    let one = registration(&a, &t, 1, None, false).await;
    let pid = integer(&one, "patient_id").unwrap_or_default();
    let two = registration(&a, &t, 2, Some(pid), false).await;
    let initial = snapshot(&a, &t, &one).await;
    let v = call(&a, &t, "/api/appointments", visit(pid), 201).await;
    call(&a, &t, TRACK, update(&initial, "close"), 409).await;
    let current = snapshot(&a, &t, &one).await;
    let mut linked = update(&current, "link");
    linked["appointment_id"] = json!(2);
    call(&a, &t, TRACK, linked.clone(), 422).await;
    let view = snapshot(&a, &t, &two).await;
    assert_eq!(view["eligible"].as_array().unwrap().len(), 1);
    linked["appointment_id"] = v["id"].clone();
    let record = call(&a, &t, TRACK, linked.clone(), 200).await;
    assert_eq!(call(&a, &t, TRACK, linked, 200).await, record);
    let mut stale = update(&view, "link");
    stale["appointment_id"] = v["id"].clone();
    call(&a, &t, TRACK, stale, 409).await;
    assert_eq!(snapshot(&a, &t, &two).await["eligible"], json!([]));
    let latest = snapshot(&a, &t, &one).await;
    assert_eq!(latest["selected"]["id"], v["id"]);
    let clear = call(&a, &t, TRACK, update(&latest, "unlink"), 200).await;
    assert_eq!(clear["previous_appointment"]["id"], v["id"]);
    assert_eq!(snapshot(&a, &t, &two).await["eligible"][0]["id"], v["id"]);
    let s = state(&a, &t).await;
    assert_eq!(s["appointments"][4], v);
    assert_eq!(s["prospect_registrations"], json!([one, two]));
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn tracking_rebooks_after_cancellation_and_rechecks_schedule_conflicts_atomically() {
    let (a, t, _) = demo_with_admin().await;
    let one = registration(&a, &t, 1, None, true).await;
    let snapshot_before = snapshot(&a, &t, &one).await;
    let mut q = update(&snapshot_before, "book");
    q["appointment"] = slot();
    call(&a, &t, TRACK, q.clone(), 409).await;
    let id = one["appointment_id"].as_i64().unwrap();
    let a1 = state(&a, &t).await["appointments"][4].clone();
    let past = call(
        &a,
        &t,
        &format!("/api/appointments/{id}/edit"),
        json!({"expected_appointment":a1,"status":"cancelled"}),
        200,
    )
    .await;
    call(&a, &t, TRACK, q, 409).await;
    let after = snapshot(&a, &t, &one).await;
    assert_eq!(after["selected"]["status"], "cancelled");
    let mut q = update(&after, "book");
    call(&a, &t, "/api/appointments", visit(4), 201).await;
    q["appointment"] = slot();
    call(&a, &t, TRACK, q.clone(), 409).await;
    assert_eq!(state(&a, &t).await["first_visit_reviews"], json!([]));
    q["appointment"]["start"] = json!(format!("{}T13:00", date_at(10).as_str().unwrap()));
    let done = call(&a, &t, TRACK, q.clone(), 200).await;
    assert_eq!(call(&a, &t, TRACK, q, 200).await, done);
    let s = state(&a, &t).await;
    assert_eq!(s["appointments"][4], past);
    assert_eq!(s["appointments"][6]["id"], done["appointment_id"]);
    assert_eq!(s["appointments"][6]["patient_id"], one["patient_id"]);
    assert_eq!(s["prospect_registrations"][0], one);
    assert_eq!(done["previous_appointment"]["status"], "cancelled");
}
#[tokio::test]
async fn tracking_keeps_registration_notes_off_task_and_allows_one_open_task_then_closure_and_reopening()
 {
    let (a, t, _) = demo_with_admin().await;
    let reg = registration(&a, &t, 1, None, false).await;
    let mut q = update(&snapshot(&a, &t, &reg).await, "assign");
    q["make_task"] = json!(true);
    q["assignee_id"] = json!(1);
    q["next_on"] = date_at(2);
    let x = call(&a, &t, TRACK, q.clone(), 200).await;
    let now = snapshot(&a, &t, &reg).await;
    assert_eq!(now["open_tasks"][0]["id"], x["task_id"]);
    q["request_id"] = json!("repeat-same-first-visit-task");
    q["digest"] = now["digest"].clone();
    call(&a, &t, TRACK, q, 409).await;
    let mut close = update(&now, "close");
    close["outcome"] = json!("no_visit");
    call(&a, &t, TRACK, close, 200).await;
    let closed = snapshot(&a, &t, &reg).await;
    assert_eq!(closed["closed"], true);
    let mut reopen = update(&closed, "reopen");
    reopen["next_on"] = date_at(1);
    call(&a, &t, TRACK, reopen, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["first_visit_reviews"].as_array().unwrap().len(), 3);
    assert_eq!(
        s["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["patient_id"] == reg["patient_id"])
            .count(),
        1
    );
    let uri = format!("/api/tasks/{}", x["task_id"]);
    assert_eq!(
        authenticated_request(&a, &t, "PUT", &uri, json!({"revision":1,"status":"done"}))
            .await
            .0,
        200
    );
    let mut fresh = update(&snapshot(&a, &t, &reg).await, "assign");
    fresh["next_on"] = date_at(2);
    fresh["make_task"] = json!(true);
    let later = call(&a, &t, TRACK, fresh, 200).await;
    assert_eq!(
        authenticated_request(&a, &t, "PUT", &uri, json!({"revision":2,"status":"open"}))
            .await
            .0,
        409
    );
    let pending = snapshot(&a, &t, &reg).await;
    assert_eq!(pending["open_tasks"].as_array().unwrap().len(), 1);
    assert_eq!(pending["open_tasks"][0]["id"], later["task_id"]);
    assert!(!s["tasks"].to_string().contains("Front desk verification"));
    let doc = demo_staff(&a, &t, "clinician").await;
    call(&a, &doc, REVIEW, json!({"registration_id":reg["id"]}), 403).await;
    let restricted = state(&a, &doc).await;
    assert_eq!(restricted["first_visit_reviews"], json!([]));
    assert!(!restricted.to_string().contains("Front desk verification"));
}
