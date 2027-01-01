use super::campaign_delivery::*;
use super::campaigns::grant;
use super::cycles::edit;
use super::implants::state;
use super::income::{allocate, post, reverse};
use super::mailbox::{answer, inbound, pass};
use super::marketing::report;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open;
use super::*;
const TRACK: &str = "/api/marketing/engagement";
async fn post_to_portal(a: &Router, t: &str) {
    grant(a, t, 1, json!(["portal"])).await;
    let run = prepare(a, t, json!([1])).await;
    let view = review(a, t, &run).await;
    call(a, t, DISPATCH, dispatch(&view, "post", json!([1])), 200).await;
}
async fn result(a: &Router, t: &str) -> Value {
    call(a, t, TRACK, report(), 200).await["rows"][0].clone()
}
async fn book(a: &Router, t: &str, start: &str, end: &str, ids: Value) -> Value {
    let today = date_at(0);
    let d = today.as_str().unwrap();
    call(a,t,"/api/appointments",json!({"patient_id":1,"start":format!("{d}T{start}"),"end":format!("{d}T{end}"),"procedure_ids":ids,"time_locked":true}),201).await
}
async fn mark(a: &Router, t: &str, visit: &Value, status: &str) {
    call(
        a,
        t,
        &format!("/api/appointments/{}/edit", visit["id"]),
        json!({"expected_appointment":visit,"status":status}),
        200,
    )
    .await;
}
#[tokio::test]
async fn campaign_tracking_recognizes_only_patient_reads_and_replies_to_this_portal_thread() {
    let (a, t, _) = demo_with_admin().await;
    post_to_portal(&a, &t).await;
    let first = result(&a, &t).await;
    assert_eq!(first["stage"], "posted");
    assert!(first["seen"].is_null());
    assert_eq!(first["visits"], json!([]));
    assert_eq!(first["open"], true);
    let (user, v) = open(&a, &t, pass(1)).await;
    let m = &v["messages"][0];
    act(&a, &user, inbound(), 200).await;
    assert_eq!(result(&a, &t).await["replies"], 0);
    act(
        &a,
        &user,
        json!({"action":"read_messages","latest":m["key"]}),
        200,
    )
    .await;
    let seen = result(&a, &t).await;
    assert!(seen["seen"].is_string());
    assert!(seen["reply"].is_null());
    act(&a, &user, answer(m), 200).await;
    let last = result(&a, &t).await;
    assert_eq!(last["replies"], 1);
    assert!(last["reply"].is_string());
    for secret in [
        "Rivera",
        "555-0110",
        "Where is reception",
        "New hours",
        "Is there a lift",
        "Staff review",
        "Internal review",
        "greeting",
        "digest",
        "fingerprint",
    ] {
        assert!(!last.to_string().contains(secret), "{secret}");
    }
    let mut previous = report();
    previous["through"] = date_at(-1);
    assert_eq!(call(&a, &t, TRACK, previous, 200).await["rows"], json!([]));
    for role in ["clinician", "receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, TRACK, report(), 403).await;
    }
    for (key, v) in [
        ("from", date_at(-366)),
        ("through", date_at(1)),
        ("days", json!(91)),
        ("unexpected", json!(true)),
    ] {
        let mut args = report();
        args[key] = v;
        call(&a, &t, TRACK, args, 422).await;
    }
}
#[tokio::test]
async fn campaign_tracking_credits_only_new_live_bookings_and_follows_applied_money() {
    let (a, t, _) = demo_with_admin().await;
    post_to_portal(&a, &t).await;
    let broken = book(&a, &t, "13:00", "13:30", json!([])).await;
    assert_eq!(
        result(&a, &t).await["visits"][0]["appointment_id"],
        broken["id"]
    );
    mark(&a, &t, &broken, "cancelled").await;
    assert_eq!(result(&a, &t).await["visits"], json!([]));
    let kept = book(&a, &t, "14:00", "14:30", json!([3])).await;
    assert_eq!(result(&a, &t).await["visits"][0]["fees_cents"], 0);
    mark(&a, &t, &kept, "completed").await;
    let s = state(&a, &t).await;
    assert_eq!(s["procedures"][0]["completed_visit_id"], kept["id"]);
    let charge = &s["ledger"][0];
    let pay = post(&a, &t, 1, -8000, "Office", 0).await;
    let other = post(&a, &t, 1, 1200, "Office", 0).await;
    allocate(&a, &t, &pay, &other, 1200).await;
    let matched = allocate(&a, &t, &pay, charge, 3500).await;
    let v = result(&a, &t).await;
    let row = &v["visits"][0];
    assert_eq!(row["completed"], true);
    assert_eq!(row["fees_cents"], 8500);
    assert_eq!(row["applied_cents"], 3500);
    assert_eq!(row["delay"], 0);
    assert_eq!(row["services"], 1);
    reverse(&a, &t, &matched).await;
    assert_eq!(result(&a, &t).await["visits"][0]["applied_cents"], 0);
    let later = book(&a, &t, "15:00", "15:30", json!([3])).await;
    mark(&a, &t, &later, "completed").await;
    let after = result(&a, &t).await;
    assert_eq!(after["visits"][1]["fees_cents"], 0);
    assert_eq!(after["visits"][0]["fees_cents"], 8500);
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 3);
}
#[tokio::test]
async fn campaign_tracking_outside_results_only_credit_bookings_after_reported_success() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 1, json!({"email":"recipient@example.test"})).await;
    grant(&a, &t, 1, json!(["email"])).await;
    let run = prepare(&a, &t, json!([1])).await;
    let view = review(&a, &t, &run).await;
    let send = call(
        &a,
        &t,
        DISPATCH,
        dispatch(&view, "handoff", json!([1])),
        200,
    )
    .await;
    let sheet = call(
        &a,
        &t,
        SHEET,
        json!({"batch_id":send["id"],"run_id":run["id"],"confirm":true}),
        200,
    )
    .await;
    book(&a, &t, "13:00", "13:30", json!([])).await;
    assert_eq!(result(&a, &t).await["stage"], "exported");
    call(&a,&t,REPORT,json!({"run_id":run["id"],"results":[{"reference":sheet["rows"][0]["reference"],"stage":"delivered"}],"note":"Outside","request_id":"outside-confirmation-action","confirm":true}),200).await;
    let next = book(&a, &t, "14:00", "14:30", json!([3])).await;
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    mark(&a, &t, &next, "completed").await;
    let row = result(&a, &t).await;
    assert_eq!(row["stage"], "delivered");
    assert_eq!(row["visits"].as_array().unwrap().len(), 1);
    assert_eq!(row["visits"][0]["appointment_id"], next["id"]);
    assert_eq!(row["visits"][0]["fees_cents"], 8500);
    assert!(row["seen"].is_null());
    assert!(!row.to_string().contains("recipient@example"));
}
