use super::implants::state;
use super::ortho::{call, date_at};
use super::sequences::{CREATE, PREVIEW, request_for, save, two};
use super::*;
const REVISE: &str = "/api/sequences/revise";
fn revision(p: &Value) -> Value {
    json!({"patient_id":p["patient_id"],"previous_id":p["id"],"mode":"revise","name":p["name"],"first_target":p["first_target"],"entries":p["entries"],"reason":"Update timing","request_id":format!("revise-sequence-number-{}",p["id"]),"confirm":true})
}
fn switch(v: &mut Value) {
    let rows = v["entries"].as_array_mut().unwrap();
    rows.swap(0, 1);
    rows[0]["after_days"] = json!(0);
    rows[1]["after_days"] = json!(7);
}
#[tokio::test]
async fn sequence_revision_reorders_pending_visits_and_retires_without_closing_appointments() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let p = save(&a, &t, &two(&a, &t).await).await;
    let before = state(&a, &t).await;
    let mut v = revision(&p);
    call(&a, &doc, REVISE, v.clone(), 422).await;
    switch(&mut v);
    v["first_target"] = date_at(10);
    call(&a, &front, REVISE, v.clone(), 403).await;
    let updated = call(&a, &doc, REVISE, v.clone(), 200).await;
    assert_eq!(call(&a, &doc, REVISE, v.clone(), 200).await, updated);
    assert_eq!(updated["root_id"], p["id"]);
    assert_eq!(updated["version"], 2);
    assert_eq!(
        updated["entries"][0]["queue_id"],
        p["entries"][1]["queue_id"]
    );
    v["request_id"] = json!("old-sequence-confirm-1");
    call(&a, &t, REVISE, v.clone(), 409).await;
    let mut stop = revision(&updated);
    stop["mode"] = json!("retire");
    let changed = call(&a, &t, REVISE, stop, 200).await;
    assert_eq!(changed["root_id"], p["id"]);
    assert_eq!(changed["status"], "retired");
    assert_eq!(changed["version"], 3);
    call(&a, &t, REVISE, revision(&changed), 409).await;
    let current = state(&a, &t).await;
    for k in ["appointments", "appointment_queue", "ledger", "procedures"] {
        assert_eq!(current[k], before[k]);
    }
    assert_eq!(current["visit_sequences"][0], p);
    assert_eq!(current["visit_sequences"].as_array().unwrap().len(), 3);
    let reuse = json!({"patient_id":1,"name":"Later visits","first_target":date_at(16),"entries":[{"queue_id":p["entries"][0]["queue_id"],"revision":1,"after_days":0}]});
    let preview = call(&a, &doc, PREVIEW, reuse.clone(), 200).await;
    let mut req = request_for(&reuse, &preview);
    req["request_id"] = json!("new-sequence-after-retire");
    call(&a, &doc, CREATE, req, 200).await;
}
#[tokio::test]
async fn sequence_revision_refuses_missing_visits_stale_bookings_and_moves_of_fixed_dates() {
    let (a, t, _) = demo_with_admin().await;
    let p = save(&a, &t, &two(&a, &t).await).await;
    let mut v = revision(&p);
    v["entries"][1] = v["entries"][0].clone();
    call(&a, &t, REVISE, v, 422).await;
    let mut v = revision(&p);
    v["entries"][1]["after_days"] = json!(6);
    let q = p["entries"][0]["queue_id"].clone();
    let start = json!(format!("{}T15:00", date_at(3).as_str().unwrap()));
    let booking = call(
        &a,
        &t,
        &format!("/api/appointment-queue/{q}/book"),
        json!({"revision":1,"start":start,"provider":"Dr. Morgan","operatory":"Room 2"}),
        200,
    )
    .await;
    call(&a, &t, REVISE, v.clone(), 409).await;
    v["entries"][0]["queue_revision"] = booking["entry"]["revision"].clone();
    call(&a, &t, REVISE, v.clone(), 409).await;
    v["entries"][0]["appointment_start"] = start.clone();
    let mut reorder = v.clone();
    switch(&mut reorder);
    call(&a, &t, REVISE, reorder, 409).await;
    let mut change = v.clone();
    change["first_target"] = date_at(20);
    call(&a, &t, REVISE, change, 409).await;
    let b = call(&a, &t, REVISE, v, 200).await;
    assert_eq!(b["entries"][1]["after_days"], 6);
    assert_eq!(state(&a, &t).await["appointments"][4]["start"], start);
}
#[tokio::test]
async fn sequence_revision_enforces_case_phases_and_locks_pending_service_links_until_retirement() {
    let (a, t, _) = demo_with_admin().await;
    let mut form = two(&a, &t).await;
    let pid = form["entries"][1]["procedure_ids"][0].clone();
    let c=call(&a,&t,"/api/care/cases",json!({"name":"Staged care","patient_id":1,"follow_up":date_at(7),"options":[{"name":"Option A","lines":[{"procedure_id":3,"fee_cents":8500,"phase":1},{"procedure_id":pid,"fee_cents":1250,"phase":2}]}]}),201).await;
    let accepted=call(&a,&t,&format!("/api/care/cases/{}/decision",c["id"]),json!({"patient_id":1,"signer":"Alex Rivera","attest":true,"status":"accepted","revision":1,"option_index":0}),200).await;
    form["case_id"] = c["id"].clone();
    form["case_revision"] = accepted["revision"].clone();
    let p = save(&a, &t, &form).await;
    let mut v = revision(&p);
    switch(&mut v);
    call(&a, &t, REVISE, v, 422).await;
    let url = format!("/api/appointment-queue/{}", p["entries"][0]["queue_id"]);
    let remove = json!({"revision":1,"details":{"patient_id":1,"priority":"normal","reason":"Other care","operatory":"Room 2","provider":"Dr. Morgan","duration_minutes":35,"procedure_ids":[]}});
    let (status, result) = authenticated_request(&a, &t, "PUT", &url, remove.clone()).await;
    assert_eq!(status, 409, "{result}");
    let mut v = revision(&p);
    v["mode"] = json!("retire");
    call(&a, &t, REVISE, v, 200).await;
    let (status, result) = authenticated_request(&a, &t, "PUT", &url, remove).await;
    assert_eq!(status, 200, "{result}");
}
