use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const UPDATE: &str = "/api/departures/update";
pub(super) async fn board(a: &Router, t: &str) -> Value {
    call(
        a,
        t,
        &format!("/api/departures/day?day={}", date_at(0).as_str().unwrap()),
        Value::Null,
        200,
    )
    .await
}
pub(super) async fn card(a: &Router, t: &str) -> Value {
    board(a, t).await["visits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == 2)
        .unwrap()
        .clone()
}
pub(super) fn action(v: &Value, action: &str) -> Value {
    let mut input = json!({"day":date_at(0),"patient_id":v["patient_id"],"appointment_id":v["id"],"action":action,"digest":v["digest"],"request_id":format!("checkout-{action}-{}",v["digest"].as_str().unwrap()),"confirm":true});
    if action == "review" {
        input["payment_outcome"] = json!("later");
    }
    input
}
pub(super) fn finish(x: &Value) -> Value {
    let mut input = action(x, "finish");
    input["decisions"] = json!({});
    for k in x["missing"].as_array().unwrap() {
        input["decisions"][k.as_str().unwrap()] = json!("unneeded");
    }
    input["dismiss"] = json!(true);
    input
}
pub(super) async fn seat(a: &Router, t: &str) {
    let v = state(a, t).await["appointments"][0].clone();
    call(
        a,
        t,
        "/api/appointments/2/edit",
        json!({"expected_appointment":v,"procedure_ids":[3],"time_locked":true}),
        200,
    )
    .await;
    for (revision, act) in ["arrive", "seat"].iter().enumerate() {
        call(
            a,
            t,
            "/api/appointments/2/attendance",
            json!({"action":act,"revision":revision}),
            200,
        )
        .await;
    }
}
pub(super) async fn step(a: &Router, t: &str, name: &str) -> Value {
    let x = card(a, t).await;
    call(a, t, UPDATE, action(&x, name), 200).await
}
#[tokio::test]
async fn departures_complete_posts_only_reviewed_treatment_once_and_front_desk_records_dismissal() {
    let (a, t, _) = demo_with_admin().await;
    let doctor = demo_staff(&a, &t, "clinician").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let scheduled = card(&a, &doctor).await;
    assert_eq!(scheduled["stage"], "scheduled");
    call(&a, &doctor, UPDATE, action(&scheduled, "complete"), 409).await;
    seat(&a, &t).await;
    let x = card(&a, &doctor).await;
    assert_eq!(x["stage"], "in_chair");
    assert_eq!(x["clinical"]["fees"], 8500);
    assert_eq!(x["clinical"]["services"][0]["code"], "DEMO-EXAM");
    let request = action(&x, "complete");
    call(&a, &desk, UPDATE, request.clone(), 403).await;
    let first = call(&a, &doctor, UPDATE, request.clone(), 200).await;
    assert_eq!(call(&a, &doctor, UPDATE, request, 200).await, first);
    let before = state(&a, &t).await;
    assert_eq!(before["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(before["procedures"][0]["status"], "completed");
    assert_eq!(before["appointments"][0]["status"], "completed");
    let ready = card(&a, &desk).await;
    assert_eq!(ready["stage"], "ready");
    assert!(ready.get("clinical").is_none() && ready.get("billing").is_none());
    step(&a, &desk, "take").await;
    let mine = card(&a, &desk).await;
    assert_eq!(mine["owner"]["role"], "receptionist");
    let q = finish(&mine);
    let closing = call(&a, &desk, UPDATE, q.clone(), 200).await;
    assert_eq!(closing["status"], "closed");
    assert_eq!(call(&a, &desk, UPDATE, q, 200).await, closing);
    let final_state = state(&a, &t).await;
    for k in ["ledger", "procedures"] {
        assert_eq!(final_state[k], before[k]);
    }
    assert!(final_state["appointments"][0]["dismissed_at"].is_string());
    assert_eq!(final_state["attendance_events"][2]["action"], "dismiss");
    assert_eq!(card(&a, &desk).await["stage"], "closed");
}
#[tokio::test]
async fn departures_recheck_procedure_changes_and_prevent_competing_desk_actions() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    seat(&a, &t).await;
    let original = card(&a, &t).await;
    let (s, out) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/procedures/3",
        json!({"fee_cents":9901}),
    )
    .await;
    assert_eq!(s, 200, "{out}");
    call(&a, &t, UPDATE, action(&original, "complete"), 409).await;
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
    step(&a, &t, "complete").await;
    assert_eq!(state(&a, &t).await["ledger"][0]["amount_cents"], 9901);
    let waiting = card(&a, &desk).await;
    step(&a, &t, "take").await;
    call(&a, &desk, UPDATE, action(&waiting, "take"), 409).await;
    let other = card(&a, &desk).await;
    call(&a, &desk, UPDATE, finish(&other), 409).await;
    call(&a, &desk, UPDATE, action(&other, "release"), 409).await;
    step(&a, &t, "release").await;
    step(&a, &desk, "take").await;
    let mine = card(&a, &desk).await;
    let tomorrow = date_at(1);
    call(&a,&t,"/api/appointments",json!({"patient_id":1,"start":format!("{}T14:15",tomorrow.as_str().unwrap()),"end":format!("{}T14:45",tomorrow.as_str().unwrap())}),201).await;
    call(&a, &desk, UPDATE, finish(&mine), 409).await;
    assert!(card(&a, &desk).await["next"]["start"].is_string());
}
#[tokio::test]
async fn departures_missing_details_require_decisions_and_task_retries_do_not_duplicate_work() {
    let (a, t, _) = demo_with_admin().await;
    seat(&a, &t).await;
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"phone":"","email":""}),
    )
    .await;
    assert_eq!(s, 200);
    call(
        &a,
        &t,
        "/api/recalls",
        json!({"patient_id":1,"kind":"Cleaning","due_date":date_at(15)}),
        201,
    )
    .await;
    step(&a, &t, "complete").await;
    step(&a, &t, "take").await;
    let x = card(&a, &t).await;
    assert_eq!(x["missing"], json!(["phone", "email", "visit", "recare"]));
    let mut req = finish(&x);
    req["decisions"] = json!({"phone":"declined"});
    call(&a, &t, UPDATE, req.clone(), 422).await;
    let decisions =
        json!({"phone":"follow_up","email":"declined","visit":"elsewhere","recare":"follow_up"});
    req["decisions"] = decisions.clone();
    req["due_date"] = date_at(-1);
    call(&a, &t, UPDATE, req.clone(), 422).await;
    req["due_date"] = date_at(2);
    req["assignee_id"] = json!(1);
    let count = state(&a, &t).await["tasks"].as_array().unwrap().len();
    let done = call(&a, &t, UPDATE, req, 200).await;
    assert_eq!(done["task_ids"].as_array().unwrap().len(), 2);
    let s = state(&a, &t).await;
    assert_eq!(s["tasks"].as_array().unwrap().len(), count + 2);
    assert_eq!(s["tasks"][count]["assignee"]["id"], 1);
    let mut reopen = action(&card(&a, &t).await, "reopen");
    reopen["reason"] = json!("missed_task");
    call(&a, &t, UPDATE, reopen, 200).await;
    step(&a, &t, "take").await;
    let mut retried = finish(&card(&a, &t).await);
    retried["dismiss"] = json!(false);
    retried["decisions"] = decisions;
    retried["due_date"] = date_at(3);
    let revised = call(&a, &t, UPDATE, retried, 200).await;
    assert_eq!(revised["task_ids"], done["task_ids"]);
    assert_eq!(state(&a, &t).await["tasks"], s["tasks"]);
}
#[tokio::test]
async fn departures_billing_review_tracks_account_changes_claim_gaps_and_privacy() {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let plan = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional","plan_name":"Demo"}),
        201,
    )
    .await;
    let enroll=call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"private-member","priority":1,"effective_date":"2020-01-01"}),201).await;
    seat(&a, &t).await;
    step(&a, &t, "complete").await;
    let x = card(&a, &bill).await;
    assert_eq!(x["billing"]["snapshot"]["unclaimed"], json!([3]));
    assert_eq!(x["billing"]["snapshot"]["balance"], 8500);
    assert!(x.get("clinical").is_none() && !x.to_string().contains("private-member"));
    let mut unsupported = action(&x, "review");
    unsupported["payment_outcome"] = json!("received");
    call(&a, &bill, UPDATE, unsupported, 422).await;
    step(&a, &bill, "review").await;
    assert_eq!(card(&a, &bill).await["billing"]["reviewed"], true);
    for role in ["clinician", "receptionist"] {
        let staff = demo_staff(&a, &t, role).await;
        let visit = card(&a, &staff).await;
        assert!(visit.get("billing").is_none());
        assert_eq!(state(&a, &staff).await["checkout_reviews"], json!([]));
        call(&a, &staff, UPDATE, action(&visit, "review"), 403).await;
    }
    call(
        &a,
        &t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":enroll["id"],"procedure_ids":[3]}),
        201,
    )
    .await;
    let revised = card(&a, &bill).await;
    assert_eq!(revised["billing"]["reviewed"], false);
    assert_eq!(revised["billing"]["snapshot"]["unclaimed"], json!([]));
    call(&a,&t,"/api/ledger",json!({"kind":"payment","amount_cents":-2300,"patient_id":1,"description":"Secret receipt"}),201).await;
    call(&a, &bill, UPDATE, action(&revised, "review"), 409).await;
    let new = card(&a, &bill).await;
    assert_eq!(new["billing"]["snapshot"]["balance"], 6200);
    assert_eq!(new["billing"]["snapshot"]["payments"], 2300);
    assert!(!new.to_string().contains("Secret receipt"));
    step(&a, &bill, "review").await;
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn departures_permissions_rollback_dismissal_and_tasks_when_closing_is_blocked() {
    let (a, t, _) = demo_with_admin().await;
    let desk = super::permissions::setup(&a, &t, "receptionist", json!(["tasks"])).await;
    let reader = demo_staff(&a, &t, "read_only").await;
    seat(&a, &t).await;
    step(&a, &t, "complete").await;
    call(
        &a,
        &reader,
        UPDATE,
        action(&card(&a, &reader).await, "take"),
        403,
    )
    .await;
    step(&a, &desk, "take").await;
    let x = card(&a, &desk).await;
    let mut req = finish(&x);
    req["decisions"]["visit"] = json!("follow_up");
    req["due_date"] = date_at(1);
    let before = state(&a, &t).await;
    call(&a, &desk, UPDATE, req, 403).await;
    assert_eq!(card(&a, &desk).await["stage"], "checkout");
    let s = state(&a, &t).await;
    assert!(s["appointments"][0]["dismissed_at"].is_null());
    assert_eq!(s["tasks"], before["tasks"]);
}
#[tokio::test]
async fn departures_contact_update_preserves_private_chart_and_rejects_stale_or_mismatched_visits()
{
    let (a, t, _) = demo_with_admin().await;
    let u = demo_staff(&a, &t, "receptionist").await;
    let p = state(&a, &t).await["patients"][0].clone();
    let path = "/api/departures/contact";
    let mut change = json!({"patient_id":1,"appointment_id":5,"expected":{"name":p["name"],"phone":p["phone"],"email":p["email"]},"phone":"555-0101","email":"new@example.test","confirm":true});
    call(&a, &u, path, change.clone(), 422).await;
    change["appointment_id"] = json!(2);
    assert_eq!(
        call(&a, &u, path, change.clone(), 200).await,
        json!({"patient_id":1})
    );
    call(&a, &u, path, change, 409).await;
    let after = state(&a, &t).await;
    let checked = &after["patients"][0];
    assert_eq!(checked["email"], "new@example.test");
    for field in [
        "notes",
        "medical_alerts",
        "preferred_contact",
        "name",
        "dob",
    ] {
        assert_eq!(p[field], checked[field])
    }
}
