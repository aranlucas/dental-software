use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const UPDATE: &str = "/api/preparation/update";
pub(super) async fn day_board(a: &Router, t: &str) -> Value {
    call(
        a,
        t,
        &format!("/api/preparation/day?day={}", date_at(0).as_str().unwrap()),
        Value::Null,
        200,
    )
    .await
}
pub(super) async fn step(a: &Router, t: &str, key: &str) -> Value {
    day_board(a, t).await["rows"][0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == key)
        .unwrap()
        .clone()
}
pub(super) fn command(s: &Value, action: &str) -> Value {
    let mut v = json!({"patient_id":1,"appointment_id":2,"day":date_at(0),"key":s["key"],"digest":s["digest"],"action":action,"note":"Check these details with the team in person.","confirm":true,"request_id":format!("visit-check-{action}-{}",s["digest"].as_str().unwrap())});
    if action == "assign" {
        v["priority"] = json!("urgent");
        v["due_date"] = date_at(0);
        v["assignee_id"] = json!(1);
    }
    v
}
#[tokio::test]
async fn preparation_actions_preserve_flags_and_the_task_history_is_scoped_to_the_visit() {
    let (a, t, _) = demo_with_admin().await;
    let s = step(&a, &t, "confirmation").await;
    assert_eq!(s["warning"], true);
    call(&a, &t, UPDATE, command(&s, "review"), 422).await;
    let req = command(&s, "assign");
    let result = call(&a, &t, UPDATE, req.clone(), 200).await;
    assert_eq!(result, call(&a, &t, UPDATE, req, 200).await);
    call(&a, &t, UPDATE, command(&s, "exception"), 409).await;
    let assigned = step(&a, &t, "confirmation").await;
    assert_eq!(assigned["status"], "assigned");
    let tid = result["task_id"].as_i64().unwrap();
    assert_eq!(assigned["task"]["id"], tid);
    let task = state(&a, &t).await["tasks"][1].clone();
    assert_eq!(task["preparation"]["appointment_id"], 2);
    assert!(!task.to_string().contains("in person"));
    let (status, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/tasks/{tid}"),
        json!({"revision":task["revision"],"priority":"normal"}),
    )
    .await;
    assert_eq!(status, 200);
    call(&a, &t, UPDATE, command(&assigned, "exception"), 409).await;
    let fresh = step(&a, &t, "confirmation").await;
    let mut reason = command(&fresh, "exception");
    reason["note"] = json!(" ");
    call(&a, &t, UPDATE, reason, 422).await;
    call(&a, &t, UPDATE, command(&fresh, "exception"), 200).await;
    let after = step(&a, &t, "confirmation").await;
    assert_eq!(after["status"], "exception");
    assert_eq!(after["warning"], true);
    assert_eq!(after["task"]["status"], "done");
    call(&a, &t, UPDATE, command(&after, "reopen"), 200).await;
    let reopened = step(&a, &t, "confirmation").await;
    assert_eq!(reopened["status"], "pending");
    call(&a, &t, UPDATE, command(&reopened, "assign"), 200).await;
    let final_step = step(&a, &t, "confirmation").await;
    assert_eq!(final_step["task"]["id"], tid);
    assert_eq!(final_step["history"].as_array().unwrap().len(), 4);
    let db = state(&a, &t).await;
    assert_eq!(db["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(db["appointments"][0]["status"], "scheduled");
    assert_eq!(db["ledger"].as_array().unwrap().len(), 0);
}
#[tokio::test]
async fn preparation_limits_sensitive_observations_notes_and_ownership_by_role() {
    let (a, t, _) = demo_with_admin().await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let bills = demo_staff(&a, &t, "billing").await;
    let viewer = demo_staff(&a, &t, "read_only").await;
    let history = step(&a, &doc, "history").await;
    let mut clinical = command(&history, "assign");
    clinical["assignee_id"] = json!(2);
    call(&a, &doc, UPDATE, clinical.clone(), 422).await;
    clinical["assignee_id"] = json!(3);
    clinical["note"] = json!("Only clinical staff should see this.");
    call(&a, &front, UPDATE, clinical.clone(), 403).await;
    call(&a, &bills, UPDATE, clinical.clone(), 403).await;
    call(&a, &viewer, UPDATE, clinical.clone(), 403).await;
    let task = call(&a, &doc, UPDATE, clinical, 200).await;
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/tasks/{}", task["task_id"]),
        json!({"revision":1,"assignee_id":2}),
    )
    .await;
    assert_eq!(s, 422);
    let mut account = command(&step(&a, &bills, "balance").await, "review");
    account["note"] = json!("Private account comment");
    call(&a, &bills, UPDATE, account, 200).await;
    let mut desk = command(&step(&a, &front, "confirmation").await, "exception");
    desk["note"] = json!("Private desk comment");
    call(&a, &front, UPDATE, desk, 200).await;
    let admin = day_board(&a, &t).await.to_string();
    assert!(admin.contains("Only clinical staff") && admin.contains("Private account comment"));
    for token in [&front, &doc, &bills] {
        let board = day_board(&a, token).await.to_string();
        assert_eq!(board.contains("Private desk comment"), token == &front);
        assert_eq!(board.contains("Only clinical staff"), token == &doc);
        assert_eq!(board.contains("Private account comment"), token == &bills);
        assert_eq!(state(&a, token).await["preparation_steps"], json!([]));
    }
    let review = day_board(&a, &viewer).await;
    assert_eq!(review["rows"][0]["steps"].as_array().unwrap().len(), 8);
    assert!(
        review["rows"][0]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["can_review"] == false)
    );
    call(
        &a,
        &front,
        UPDATE,
        command(&step(&a, &front, "coverage").await, "exception"),
        200,
    )
    .await;
}
#[tokio::test]
async fn preparation_rechecks_live_packet_assignments_and_signatures_on_the_visit() {
    use super::packets::{packet, read, request_forms, sign, template};
    let (a, t, _) = demo_with_admin().await;
    let s = step(&a, &t, "forms").await;
    call(&a, &t, UPDATE, command(&s, "review"), 200).await;
    let form = template(&a, &t, "Demo consent").await;
    call(&a, &t, "/api/packets/create", packet(&form), 201).await;
    let due = step(&a, &t, "forms").await;
    assert_eq!(due["status"], "changed");
    assert_eq!(due["warning"], true);
    let q = read(&a, &t, Local::now().date_naive(), 200).await;
    let prepared = call(&a, &t, "/api/packets/prepare", request_forms(&q[0]), 200).await;
    call(&a, &t, UPDATE, command(&due, "exception"), 409).await;
    sign(&a, &t, &prepared["form_ids"][0]).await;
    let signed = step(&a, &t, "forms").await;
    assert_eq!(signed["warning"], false);
    call(&a, &t, UPDATE, command(&signed, "review"), 200).await;
    assert_eq!(step(&a, &t, "forms").await["status"], "review");
}
#[tokio::test]
async fn preparation_recalculates_service_and_insurance_checks_and_drops_completed_visits() {
    let (a, t, _) = demo_with_admin().await;
    let coverage = step(&a, &t, "coverage").await;
    let (plan, enrollment) = super::benefits::plan(&a, &t).await;
    assert!(!plan.is_null() && !enrollment.is_null());
    call(&a, &t, UPDATE, command(&coverage, "exception"), 409).await;
    let update = step(&a, &t, "coverage").await;
    assert!(
        update["observation"]
            .as_str()
            .unwrap()
            .contains("Enrollments 1")
    );
    let before = step(&a, &t, "services").await;
    assert_eq!(before["warning"], true);
    super::departures::seat(&a, &t).await;
    call(&a, &t, UPDATE, command(&before, "exception"), 409).await;
    let linked = step(&a, &t, "services").await;
    assert_eq!(linked["warning"], false);
    assert_eq!(step(&a, &t, "confirmation").await["warning"], false);
    super::departures::step(&a, &t, "complete").await;
    call(&a, &t, UPDATE, command(&linked, "review"), 409).await;
    assert!(
        day_board(&a, &t).await["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["id"] != 2)
    );
}
#[tokio::test]
async fn preparation_keeps_every_review_atomic_across_patient_and_permission_failures() {
    let (a, t, _) = demo_with_admin().await;
    let denied = super::permissions::setup(&a, &t, "receptionist", json!(["tasks"])).await;
    let contact = step(&a, &denied, "contact").await;
    call(&a, &denied, UPDATE, command(&contact, "assign"), 403).await;
    call(
        &a,
        &denied,
        UPDATE,
        command(&contact, "exception"),
        if contact["warning"] == true { 403 } else { 422 },
    )
    .await;
    let mut bad = command(&step(&a, &t, "contact").await, "assign");
    bad["due_date"] = date_at(1);
    call(&a, &t, UPDATE, bad.clone(), 422).await;
    bad["patient_id"] = json!(4);
    call(&a, &t, UPDATE, bad, 409).await;
    let remaining = state(&a, &t).await;
    assert_eq!(remaining["preparation_steps"], json!([]));
    assert_eq!(remaining["tasks"].as_array().unwrap().len(), 1);
}
