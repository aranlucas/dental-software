use super::migration::state;
use super::*;
use chrono::Duration;
const RECORD: &str = "/api/retention/record";
const POLICY: &str = "/api/retention/policy";
async fn post(a: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, r) = authenticated_request(a, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {r}");
    r
}
async fn queue(a: &Router, t: &str, code: u16) -> Value {
    let (s, r) = authenticated_request(a, t, "GET", "/api/retention/queue", Value::Null).await;
    assert_eq!(s, code, "{r}");
    r
}
async fn new_patient(a: &Router, t: &str, name: &str) -> Value {
    post(a,t,"/api/patients",json!({"name":name,"address":"41 Example Street","phone":"202-555-0123","email":"demo@example.test","primary_provider":"Morgan"}),201).await
}
async fn recall(a: &Router, t: &str, p: &Value, kind: &str) -> Value {
    post(
        a,
        t,
        "/api/recalls",
        json!({"patient_id":p["id"],"kind":kind,"due_date":Local::now().date_naive()}),
        201,
    )
    .await
}
fn batch(q: &Value, action: &str, channel: &str) -> Value {
    let items = q["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| json!({"patient_id":r["patient_id"],"digest":r["digest"]}))
        .collect::<Vec<_>>();
    let mut v = json!({"rows":items,"outcome":action,"note":"Internal reason","request_id":format!("return-outcome-demo-{action}"),"confirm":true});
    if !channel.is_empty() {
        v["channel"] = json!(channel);
        v["body"] = json!("Example contact");
    }
    v
}
fn later() -> NaiveDate {
    Local::now().date_naive() + Duration::days(3)
}
#[tokio::test]
async fn retention_groups_cycles_checks_preferences_records_callbacks_and_replays_only_exact_requests()
 {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let billing = demo_staff(&a, &t, "billing").await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let p = new_patient(&a, &t, "Two recalls").await;
    recall(&a, &t, &p, "Hygiene").await;
    recall(&a, &t, &p, "Exam").await;
    queue(&a, &billing, 403).await;
    let q = queue(&a, &desk, 200).await;
    assert_eq!(q["rows"].as_array().unwrap().len(), 1);
    let row = &q["rows"][0];
    assert_eq!(row["recall_ids"].as_array().unwrap().len(), 2);
    assert_eq!(row["status"], "ready");
    assert_eq!(row["routes"]["phone"], p["phone"]);
    assert!(row["routes"]["text"].is_null());
    assert_eq!(queue(&a, &reader, 200).await, q);
    post(&a, &desk, RECORD, batch(&q, "contacted", "text"), 409).await;
    let mut call = batch(&q, "callback", "phone");
    call["next_day"] = json!(later());
    post(&a, &desk, RECORD, call.clone(), 422).await;
    call["assignee_id"] = json!(1);
    post(&a, &reader, RECORD, call.clone(), 403).await;
    post(&a, &desk, RECORD, call.clone(), 201).await;
    post(&a, &desk, RECORD, call.clone(), 200).await;
    call["note"] = json!("Changed");
    post(&a, &desk, RECORD, call, 409).await;
    let next = queue(&a, &desk, 200).await;
    assert_eq!(next["rows"][0]["attempts"], 1);
    assert_eq!(next["rows"][0]["next_day"], json!(later()));
    assert_eq!(next["rows"][0]["status"], "waiting");
    post(&a, &desk, RECORD, batch(&next, "portal", "portal"), 409).await;
    post(&a, &desk, RECORD, batch(&next, "reset", ""), 201).await;
    let s = state(&a, &desk).await;
    let tasks = s["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["patient_id"] == p["id"])
        .collect::<Vec<_>>();
    assert_eq!(tasks.len(), 1);
    assert_eq!(s["communications"][0]["task_id"], tasks[0]["id"]);
    assert_eq!(tasks[0]["due_date"], json!(later()));
    assert_eq!(
        s["return_events"][0]["communication_id"],
        s["communications"][0]["id"]
    );
    let q = queue(&a, &desk, 200).await;
    assert_eq!(q["rows"][0]["attempts"], 0);
    assert_eq!(q["rows"][0]["history"].as_array().unwrap().len(), 2);
    post(&a, &desk, RECORD, batch(&q, "declined", "phone"), 201).await;
    assert_eq!(queue(&a, &desk, 200).await["rows"][0]["status"], "stopped");
}
#[tokio::test]
async fn retention_postal_batch_rechecks_every_chart_and_rolls_back_after_booking_or_preference_change()
 {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let p = new_patient(&a, &t, "First").await;
    let other = new_patient(&a, &t, "Second").await;
    recall(&a, &t, &p, "Hygiene").await;
    recall(&a, &t, &other, "Exam").await;
    let q = queue(&a, &t, 200).await;
    let policy = json!({"ahead":0,"lapsed":12,"retry":21,"limit":1});
    post(&a, &desk, POLICY, policy.clone(), 403).await;
    post(&a, &t, POLICY, policy.clone(), 200).await;
    post(&a, &t, POLICY, policy, 409).await;
    post(&a, &desk, RECORD, batch(&q, "letter", "letter"), 409).await;
    let q = queue(&a, &desk, 200).await;
    post(&a,&t,"/api/reminders/settings",json!({"patient_id":other["id"],"confirm":true,"blocked_channels":["letter"],"blocked_events":[],"note":"Does not want mail"}),200).await;
    post(&a, &desk, RECORD, batch(&q, "letter", "letter"), 409).await;
    let mut q = queue(&a, &t, 200).await;
    post(&a, &desk, RECORD, batch(&q, "letter", "letter"), 409).await;
    assert_eq!(state(&a, &t).await["communications"], json!([]));
    q["rows"].as_array_mut().unwrap().truncate(1);
    post(&a, &desk, RECORD, batch(&q, "letter", "letter"), 201).await;
    let q = queue(&a, &desk, 200).await;
    assert_eq!(q["rows"][0]["status"], "limit");
    assert_eq!(q["rows"][1]["attempts"], 0);
    post(&a,&desk,"/api/appointments",json!({"patient_id":other["id"],"start":format!("{}T10:30",later()),"end":format!("{}T11:00",later()),"reason":"Review"}),201).await;
    let mut old = q.clone();
    old["rows"].as_array_mut().unwrap().remove(0);
    post(&a, &desk, RECORD, batch(&old, "portal", "portal"), 409).await;
    let q = queue(&a, &desk, 200).await;
    assert_eq!(q["rows"][1]["status"], "booked");
    assert_eq!(
        state(&a, &t).await["communications"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[tokio::test]
async fn retention_lapse_requires_a_completed_visit_and_no_active_or_disabled_recall_and_no_inactive_outreach()
 {
    let (a, t, _) = demo_with_admin().await;
    let first = new_patient(&a, &t, "Lapsed").await;
    let inactive = new_patient(&a, &t, "Review only").await;
    let young = new_patient(&a, &t, "Recent").await;
    for (p, days) in [(&first, 652), (&inactive, 653), (&young, 3)] {
        let day = Local::now().date_naive() - Duration::days(days);
        let v=post(&a,&t,"/api/appointments",json!({"patient_id":p["id"],"start":format!("{day}T09:00"),"end":format!("{day}T10:00"),"reason":"Review"}),201).await;
        post(
            &a,
            &t,
            &format!("/api/appointments/{}/edit", v["id"]),
            json!({"expected_appointment":v,"status":"completed"}),
            200,
        )
        .await;
    }
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/patients/{}", inactive["id"]),
        json!({"status":"inactive"}),
    )
    .await;
    assert_eq!(s, 200);
    let mut q = queue(&a, &t, 200).await;
    assert_eq!(q["rows"].as_array().unwrap().len(), 2);
    assert_eq!(q["rows"][0]["status"], "inactive");
    assert_eq!(q["rows"][1]["reason"], "lapsed");
    let mut copy = q.clone();
    copy["rows"].as_array_mut().unwrap().truncate(1);
    post(&a, &t, RECORD, batch(&copy, "portal", "portal"), 409).await;
    q["rows"].as_array_mut().unwrap().remove(0);
    post(&a, &t, RECORD, batch(&q, "portal", "portal"), 201).await;
    let q = queue(&a, &t, 200).await;
    assert_eq!(q["rows"][1]["status"], "waiting");
    assert_eq!(q["rows"][1]["attempts"], 1);
    let m = &state(&a, &t).await["communications"][0];
    assert_eq!(m["body"], "Example contact");
    assert_eq!(m["delivery"], "in_portal");
    assert!(m["note"].is_null());
    let recall = recall(&a, &t, &first, "Hygiene").await;
    assert_eq!(queue(&a, &t, 200).await["rows"][1]["reason"], "recall");
    let (s, e) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/recalls/{}", recall["id"]),
        json!({"status":"disabled","revision":1}),
    )
    .await;
    assert_eq!(s, 200, "{e}");
    assert_eq!(
        queue(&a, &t, 200).await["rows"].as_array().unwrap().len(),
        1
    );
}
#[tokio::test]
async fn retention_holds_also_stop_prepared_reminders_and_count_prior_deliveries_once() {
    let (a, t, _) = demo_with_admin().await;
    let patient = new_patient(&a, &t, "Recall contact").await;
    recall(&a, &t, &patient, "Return visit").await;
    let rule = json!({"request_id":"recall-reminder-rule-001","name":"Return contact","channel":"portal","event":"recall","subject":"Example","body":"Hi {name}, contact us.","offset_hours":-24,"window_hours":72,"skip_confirmed":false});
    post(&a, &t, "/api/reminders/rules", rule, 200).await;
    let preview = post(&a, &t, "/api/reminders/preview", json!({}), 200).await;
    post(&a,&t,"/api/reminders/prepare",json!({"request_id":"reminder-prepare-return-001","confirm":true,"drafts":preview["matched"]}),200).await;
    let pending = post(&a, &t, "/api/reminders/review", json!({}), 200).await;
    let i = &pending["items"][0];
    let outcome = json!({"items":[{"id":i["id"],"patient_id":i["patient_id"],"revision":i["revision"]}],"outcome":"portal","note":"Recorded","confirm":true});
    let q = queue(&a, &t, 200).await;
    let mut pause = batch(&q, "pause", "");
    pause["next_day"] = json!(later());
    post(&a, &t, RECORD, pause, 201).await;
    let error = post(&a, &t, "/api/reminders/process", outcome.clone(), 409).await;
    assert!(error["error"].as_str().unwrap().contains("hold"), "{error}");
    let updated = queue(&a, &t, 200).await;
    post(&a, &t, RECORD, batch(&updated, "reset", ""), 201).await;
    post(&a, &t, "/api/reminders/process", outcome, 200).await;
    let q = queue(&a, &t, 200).await;
    assert_eq!(q["rows"][0]["attempts"], 1);
    assert_eq!(q["rows"][0]["status"], "waiting");
    assert_eq!(q["rows"][0]["history"][0]["note"], "Reminder workflow");
}
