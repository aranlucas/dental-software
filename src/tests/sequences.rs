use super::implants::state;
use super::ortho::{call, date_at};
use super::*;

pub(super) const PREVIEW: &str = "/api/sequences/preview";
pub(super) const CREATE: &str = "/api/sequences/create";
pub(super) fn entry(id: &Value, gap: i64) -> Value {
    json!({"reason":"Care visit","duration_minutes":45,"provider":"Dr. Morgan","operatory":"Room 2","priority":"normal","procedure_ids":[id],"after_days":gap})
}
pub(super) fn plan() -> Value {
    json!({"name":"Next two visits","patient_id":1,"first_target":date_at(4),"entries":[entry(&json!(3),0)]})
}
pub(super) fn request_for(form: &Value, data: &Value) -> Value {
    json!({"plan":form,"digest":data["digest"],"request_id":"sequence-visit-creation-1","confirm":true})
}
pub(super) async fn add(a: &Router, t: &str) -> Value {
    call(a,t,"/api/procedures",json!({"patient_id":1,"code":"DEMO-2","description":"Follow-up","fee_cents":1250,"tooth":"6"}),201).await
}
pub(super) async fn two(a: &Router, t: &str) -> Value {
    let p = add(a, t).await;
    let mut form = plan();
    form["entries"]
        .as_array_mut()
        .unwrap()
        .push(entry(&p["id"], 14));
    form
}
pub(super) async fn save(a: &Router, t: &str, form: &Value) -> Value {
    let report = call(a, t, PREVIEW, form.clone(), 200).await;
    call(a, t, CREATE, request_for(form, &report), 200).await
}
#[tokio::test]
async fn sequences_preview_rolls_back_create_is_atomic_and_queue_booking_remains_single() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let form = two(&a, &t).await;
    let original = state(&a, &t).await;
    let review = call(&a, &doc, PREVIEW, form.clone(), 200).await;
    assert_eq!(review["preview"]["rows"][1]["target"], date_at(18));
    assert_eq!(state(&a, &t).await["appointment_queue"], json!([]));
    let input = request_for(&form, &review);
    let record = call(&a, &doc, CREATE, input.clone(), 200).await;
    assert_eq!(record, call(&a, &doc, CREATE, input.clone(), 200).await);
    assert_eq!(record["entries"].as_array().unwrap().len(), 2);
    call(&a, &t, PREVIEW, form.clone(), 409).await;
    let result = state(&a, &front).await;
    assert_eq!(result["visit_sequences"].as_array().unwrap().len(), 1);
    assert_eq!(result["appointments"], original["appointments"]);
    assert_eq!(result["appointment_queue"].as_array().unwrap().len(), 2);
    let q = &result["appointment_queue"][0];
    assert_eq!(q["status"], "planned");
    assert_eq!(q["time_locked"], true);
    let data = json!({"revision":q["revision"],"start":format!("{}T13:00",date_at(5).as_str().unwrap()),"provider":"Dr. Morgan","operatory":"Room 2"});
    let url = format!("/api/appointment-queue/{}/book", q["id"]);
    let booked = call(&a, &front, &url, data.clone(), 200).await;
    assert_eq!(booked["appointment"]["procedure_ids"], json!([3]));
    call(&a, &front, &url, data, 409).await;
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn sequences_validate_case_scope_phase_order_and_revision() {
    let (a, t, _) = demo_with_admin().await;
    let mut form = two(&a, &t).await;
    let pid = form["entries"][1]["procedure_ids"][0].clone();
    let c=call(&a,&t,"/api/care/cases",json!({"name":"Staged care","patient_id":1,"follow_up":date_at(7),"options":[{"name":"Option A","lines":[{"procedure_id":3,"fee_cents":8500,"phase":1},{"procedure_id":pid,"fee_cents":1250,"phase":2}]}]}),201).await;
    call(&a, &t, PREVIEW, form.clone(), 409).await;
    let accepted=call(&a,&t,&format!("/api/care/cases/{}/decision",c["id"]),json!({"patient_id":1,"signer":"Alex Rivera","attest":true,"status":"accepted","revision":1,"option_index":0}),200).await;
    form["case_id"] = c["id"].clone();
    form["case_revision"] = json!(1);
    call(&a, &t, PREVIEW, form.clone(), 409).await;
    form["case_revision"] = accepted["revision"].clone();
    let mut reverse = form.clone();
    reverse["entries"][1]["procedure_ids"] = json!([3]);
    reverse["entries"][0]["procedure_ids"] = json!([pid]);
    call(&a, &t, PREVIEW, reverse, 422).await;
    assert_eq!(state(&a, &t).await["appointment_queue"], json!([]));
    let record = save(&a, &t, &form).await;
    assert_eq!(record["case_id"], c["id"]);
    assert_eq!(state(&a, &t).await["procedures"][0]["status"], "accepted");
}
#[tokio::test]
async fn sequences_reject_stale_or_duplicated_care_and_roll_back_both_queue_inserts() {
    let (a, t, _) = demo_with_admin().await;
    let form = two(&a, &t).await;
    let preview = call(&a, &t, PREVIEW, form.clone(), 200).await;
    let mut req = request_for(&form, &preview);
    req["plan"]["entries"][1]["duration_minutes"] = json!(60);
    call(&a, &t, CREATE, req.clone(), 409).await;
    req["plan"]["entries"][1]["procedure_ids"] = json!([3]);
    call(&a, &t, CREATE, req.clone(), 422).await;
    req["plan"]["entries"][1]["procedure_ids"] = json!([6]);
    call(&a, &t, CREATE, req, 422).await;
    let v = state(&a, &t).await;
    assert_eq!(v["appointment_queue"], json!([]));
    call(
        &a,
        &t,
        "/api/appointments/2/edit",
        json!({"expected_appointment":v["appointments"][0],"procedure_ids":[3],"time_locked":true}),
        200,
    )
    .await;
    call(&a, &t, CREATE, request_for(&form, &preview), 409).await;
    assert_eq!(state(&a, &t).await["appointment_queue"], json!([]));
}
#[tokio::test]
async fn sequences_reuse_pending_visit_once_and_enforce_active_clinical_scheduling_permissions() {
    let (a, t, _) = demo_with_admin().await;
    let denied = super::permissions::setup(&a, &t, "clinician", json!(["book"])).await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    call(&a, &desk, PREVIEW, plan(), 403).await;
    call(&a, &denied, PREVIEW, plan(), 403).await;
    let existing=call(&a,&desk,"/api/appointment-queue",json!({"patient_id":1,"reason":"First visit","duration_minutes":30,"provider":"Dr. Morgan","operatory":"Room 2","priority":"normal","procedure_ids":[]}),201).await;
    let mut form = plan();
    form["entries"]
        .as_array_mut()
        .unwrap()
        .push(json!({"queue_id":existing["id"],"revision":2,"after_days":7}));
    call(&a, &t, PREVIEW, form.clone(), 409).await;
    form["entries"][1]["revision"] = existing["revision"].clone();
    let rec = save(&a, &t, &form).await;
    assert_eq!(rec["entries"][1]["queue_id"], existing["id"]);
    assert_eq!(
        state(&a, &desk).await["appointment_queue"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    form["entries"] = json!([{"queue_id":existing["id"],"revision":1,"after_days":0}]);
    call(&a, &t, PREVIEW, form, 409).await;
}
#[tokio::test]
async fn sequences_protect_pending_assignments_across_direct_queue_booking_and_recalls() {
    let (a, t, _) = demo_with_admin().await;
    let form = plan();
    let sq = save(&a, &t, &form).await;
    let visit = json!({"patient_id":1,"procedure_ids":[3],"provider":"Dr. Morgan","operatory":"Room 2","reason":"Another visit","start":format!("{}T13:00",date_at(4).as_str().unwrap()),"end":format!("{}T13:45",date_at(4).as_str().unwrap())});
    call(&a, &t, "/api/appointments", visit.clone(), 409).await;
    call(&a,&t,"/api/appointment-queue",json!({"patient_id":1,"reason":"Another request","duration_minutes":30,"provider":"Dr. Morgan","operatory":"Room 2","priority":"normal","procedure_ids":[3]}),409).await;
    call(
        &a,
        &t,
        "/api/recalls",
        json!({"patient_id":1,"kind":"Recall","due_date":date_at(7),"procedure_ids":[3]}),
        409,
    )
    .await;
    let qid = &sq["entries"][0]["queue_id"];
    call(
        &a,
        &t,
        &format!("/api/appointment-queue/{qid}/close"),
        json!({"revision":1,"reason":"Release service"}),
        200,
    )
    .await;
    call(&a, &t, "/api/appointments", visit, 201).await;
}
