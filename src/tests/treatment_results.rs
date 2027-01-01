use super::implants::state;
use super::ortho::{call, date_at};
use super::treatment_outreach::{LOG, action, first};
use super::*;
fn path(from: &Value, to: &Value, window: i64) -> String {
    format!(
        "/api/reports/treatment-results?from={}&through={}&window={window}",
        from.as_str().unwrap(),
        to.as_str().unwrap()
    )
}
async fn results(a: &Router, t: &str) -> Value {
    call(
        a,
        t,
        &path(&date_at(-10), &date_at(0), 14),
        Value::Null,
        200,
    )
    .await
}
async fn update(a: &Router, t: &str, mut v: Value) {
    let before = state(a, t).await["appointments"][0].clone();
    v["expected_appointment"] = before;
    call(a, t, "/api/appointments/2/edit", v, 200).await;
}
async fn log(a: &Router, t: &str, kind: &str) {
    call(a, t, LOG, action(&first(a, t).await, kind), 200).await;
}
#[tokio::test]
async fn treatment_results_track_live_attachments_even_for_preexisting_appointments() {
    let (a, t, _) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    let viewer = demo_staff(&a, &t, "read_only").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    log(&a, &desk, "no_answer").await;
    log(&a, &t, "reset").await;
    log(&a, &t, "connected").await;
    let before = results(&a, &billing).await;
    assert_eq!(before["attempts"].as_array().unwrap().len(), 2);
    assert_eq!(before["attempts"][1]["bookings"], json!([]));
    update(&a, &t, json!({"procedure_ids":[3],"time_locked":true})).await;
    let r = results(&a, &viewer).await;
    let attempts = &r["attempts"];
    assert_eq!(attempts[0]["reached"], false);
    assert_eq!(attempts[0]["bookings"], json!([]));
    let latest = &attempts[1];
    assert_eq!(latest["reached"], true);
    assert_eq!(latest["staff_id"], 1);
    assert_eq!(latest["bookings"].as_array().unwrap().len(), 1);
    let link = &latest["bookings"][0];
    assert_eq!(link["appointment_id"], 2);
    assert_eq!(link["procedure_id"], 3);
    assert_eq!(link["days"], 0);
    assert_eq!(link["fee_cents"], 8500);
    assert_eq!(link["completed"], false);
    for private in [
        "Fictional contact",
        "202-555",
        "DEMO-EXAM",
        "demo0@",
        "penicillin",
    ] {
        assert!(!r.to_string().contains(private));
    }
    let history = call(
        &a,
        &desk,
        "/api/patients/1/appointment-history/2/changes",
        Value::Null,
        200,
    )
    .await;
    assert!(!history.to_string().contains("services_added"));
    assert!(!history.to_string().contains("procedure_ids"));
    update(&a, &t, json!({"status":"completed"})).await;
    let after = results(&a, &t).await;
    assert_eq!(after["attempts"][1]["bookings"][0]["completed"], true);
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn treatment_results_remove_cancelled_work_and_keep_snoozes_separate() {
    let (a, t, _) = demo_with_admin().await;
    log(&a, &t, "snooze").await;
    log(&a, &t, "reset").await;
    log(&a, &t, "considering").await;
    update(&a, &t, json!({"procedure_ids":[3],"time_locked":true})).await;
    let active = results(&a, &t).await;
    assert_eq!(active["deferrals"].as_array().unwrap().len(), 1);
    assert_eq!(active["attempts"].as_array().unwrap().len(), 1);
    assert_eq!(
        active["attempts"][0]["bookings"].as_array().unwrap().len(),
        1
    );
    update(&a, &t, json!({"status":"cancelled"})).await;
    let after = results(&a, &t).await;
    assert_eq!(after["attempts"][0]["bookings"], json!([]));
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn treatment_results_use_a_bounded_period_and_respect_financial_access() {
    let (a, t, _) = demo_with_admin().await;
    for (from, to, window) in [
        (-2, -3, 14),
        (-366, 0, 14),
        (0, 1, 14),
        (-2, 0, 0),
        (-1, 0, 91),
    ] {
        call(
            &a,
            &t,
            &path(&date_at(from), &date_at(to), window),
            Value::Null,
            422,
        )
        .await;
    }
    for role in ["receptionist", "clinician"] {
        let u = demo_staff(&a, &t, role).await;
        call(
            &a,
            &u,
            &path(&date_at(-1), &date_at(0), 1),
            Value::Null,
            403,
        )
        .await;
    }
    assert_eq!(results(&a, &t).await["attempts"], json!([]));
}
#[tokio::test]
async fn treatment_results_apply_inclusive_window_and_last_attempt_before_report_filtering() {
    let (a, t, db) = demo_with_admin().await;
    let today = Local::now().date_naive();
    let past = today - chrono::Duration::days(7);
    {
        let c = db.lock().unwrap();
        let stamp = past
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .single()
            .unwrap()
            .to_rfc3339();
        let data = json!({"id":142,"patient_id":1,"day":past,"lines":[3],"action":"left_message","communication_id":500,"channel":"phone","created_at":stamp,"recorded_by":{"id":1,"name":"Test user"}});
        c.execute(
            "INSERT INTO records(id,kind,data) VALUES(142,?,?)",
            params![crate::unbooked::outreach::ACTION, data.to_string()],
        )
        .unwrap();
    }
    update(&a, &t, json!({"procedure_ids":[3],"time_locked":true})).await;
    let seven = call(
        &a,
        &t,
        &path(&json!(past), &json!(past), 7),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(seven["attempts"][0]["bookings"][0]["days"], 7);
    let six = call(
        &a,
        &t,
        &path(&json!(past), &json!(past), 6),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(six["attempts"][0]["bookings"], json!([]));
    update(&a, &t, json!({"procedure_ids":[],"time_locked":true})).await;
    log(&a, &t, "connected").await;
    update(&a, &t, json!({"procedure_ids":[3],"time_locked":true})).await;
    let older = call(
        &a,
        &t,
        &path(&json!(past), &json!(past), 7),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(older["attempts"][0]["bookings"], json!([]));
    let latest = results(&a, &t).await;
    assert_eq!(latest["attempts"][1]["bookings"][0]["days"], 0);
}
