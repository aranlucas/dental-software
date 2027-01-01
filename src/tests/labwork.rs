use super::implants::state;
use super::ortho::call;
use super::*;
pub(super) const SERVICE: &str = "/api/labwork/services";
pub(super) const PREVIEW: &str = "/api/labwork/preview";
pub(super) const CREATE: &str = "/api/labwork/create";
pub(super) async fn catalog(a: &Router, t: &str) -> Value {
    let lab = call(
        a,
        t,
        "/api/laboratories",
        json!({"name":"Fictional lab","phone":"555-0118","active":true}),
        201,
    )
    .await;
    call(a, t, SERVICE, service(&lab), 200).await
}
pub(super) fn service(lab: &Value) -> Value {
    json!({"laboratory_id":lab["id"],"code":"DEMO-C","name":"Demo ceramic","material":"Fictional ceramic","shade_guide":"Example guide",
      "work_days":2,"travel_days":1,"closures":["2026-01-05"],"weekdays":[1,2,3,4,5],"unit_cents":10400,"status":"active"})
}
pub(super) fn input(s: &Value) -> Value {
    json!({"patient_id":1,"laboratory_id":s["laboratory_id"],"description":"Training order","provider":"Dr. Example","dispatch":"2026-01-02","lines":[
        {"service_id":s["id"],"revision":s["revision"],"quantity":2,"teeth":["8","9"],"arch":"Sites","material":"Example material","shade":"C","unit_cents":10400}],
        "instructions":"Sample order","document_ids":[],"procedure_ids":[3],"due_time":"15:30","shipping":"Demo courier","delivery_location":"Front desk"})
}
pub(super) async fn prepare(a: &Router, t: &str, input: Value, key: &str) -> Value {
    let p = call(a, t, PREVIEW, input.clone(), 200).await;
    json!({"input":input,"digest":p["digest"],"request_id":format!("lab-order-example-{key}"),"confirm":true})
}
pub(super) async fn place(a: &Router, t: &str, service: &Value) -> Value {
    let prepared = prepare(a, t, input(service), "create").await;
    call(a, t, CREATE, prepared, 200).await
}
#[tokio::test]
async fn labwork_uses_lab_calendar_skips_closed_days_and_keeps_pricing_after_service_changes() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let s = catalog(&a, &t).await;
    let v = prepare(&a, &clinician, input(&s), "first").await;
    let order = call(&a, &clinician, CREATE, v.clone(), 200).await;
    assert_eq!(call(&a, &clinician, CREATE, v, 200).await, order);
    assert_eq!(order["cost_cents"], 20800);
    assert_eq!(order["due_date"], "2026-01-08");
    let mut changed = service(&json!({"id":s["laboratory_id"]}));
    changed["id"] = s["id"].clone();
    changed["revision"] = json!(1);
    changed["unit_cents"] = json!(7500);
    changed["work_days"] = json!(4);
    changed["reason"] = json!("New fees");
    call(&a, &t, SERVICE, changed.clone(), 200).await;
    call(&a, &t, SERVICE, changed.clone(), 409).await;
    call(&a, &t, PREVIEW, input(&s), 409).await;
    let state = state(&a, &t).await;
    assert_eq!(state["lab_slips"][0], order);
    assert_eq!(state["lab_cases"][0]["slip_id"], order["id"]);
    assert_eq!(state["lab_cases"][0]["revision"], 1);
    assert_eq!(state["lab_cases"][0]["cost_cents"], 20800);
    assert_eq!(state["ledger"], json!([]));
}
#[tokio::test]
async fn labwork_checks_service_and_linked_patient_and_requires_reasons_for_price_and_timing_changes()
 {
    let (a, t, _) = demo_with_admin().await;
    let s = catalog(&a, &t).await;
    let mut v = input(&s);
    v["lines"][0]["teeth"] = json!(["8", "8"]);
    call(&a, &t, PREVIEW, v.clone(), 422).await;
    v["lines"][0]["teeth"] = json!(["8"]);
    v["lines"][0]["unit_cents"] = json!(9600);
    call(&a, &t, PREVIEW, v.clone(), 422).await;
    v["lines"][0]["price_reason"] = json!("Demo discount");
    v["appointment_id"] = json!(5);
    call(&a, &t, PREVIEW, v.clone(), 422).await;
    v["appointment_id"] = json!(2);
    v["procedure_ids"] = json!([6]);
    call(&a, &t, PREVIEW, v.clone(), 422).await;
    v["procedure_ids"] = json!([]);
    v["due_date"] = json!("2099-01-01");
    let mut request = prepare(&a, &t, v, "override").await;
    call(&a, &t, CREATE, request.clone(), 422).await;
    request["timing_reason"] = json!("Rebooking for demonstration");
    let saved = call(&a, &t, CREATE, request, 200).await;
    assert_eq!(saved["cost_cents"], 19200);
    assert_eq!(saved["warnings"].as_array().unwrap().len(), 2);
    assert_eq!(saved["due_date"], "2099-01-01");
}
#[tokio::test]
async fn labwork_revisions_preserve_first_order_and_cannot_bypass_received_or_closed_cases() {
    let (a, t, _) = demo_with_admin().await;
    let s = catalog(&a, &t).await;
    let order = place(&a, &t, &s).await;
    let mut v = input(&s);
    v["case_id"] = order["case_id"].clone();
    v["revision"] = json!(1);
    v["reason"] = json!("Corrected site");
    v["lines"][0]["teeth"] = json!(["9", "10"]);
    let q = prepare(&a, &t, v.clone(), "edited").await;
    let id = order["case_id"].as_i64().unwrap();
    let path = format!("/api/lab-cases/{id}");
    let (status, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &path,
        json!({"revision":1,"due_date":"2028-02-01"}),
    )
    .await;
    assert_eq!(status, 409);
    let path = format!("{path}/status");
    call(
        &a,
        &t,
        &path,
        json!({"status":"sent","revision":1,"note":"Collected"}),
        409,
    )
    .await;
    let first = super::lab_tracking::case(&a, &t, &order).await;
    super::lab_tracking::track(&a, &t, &first, "dispatch").await;
    call(&a, &t, CREATE, q, 409).await;
    v["revision"] = json!(2);
    let saved = call(
        &a,
        &t,
        CREATE,
        prepare(&a, &t, v.clone(), "amended").await,
        200,
    )
    .await;
    assert_eq!(saved["previous_id"], order["id"]);
    assert_eq!(saved["case_revision"], 3);
    let edited = super::lab_tracking::case(&a, &t, &saved).await;
    super::lab_tracking::track(&a, &t, &edited, "receive").await;
    v["revision"] = json!(4);
    call(&a, &t, PREVIEW, v, 409).await;
    let records = state(&a, &t).await;
    assert_eq!(records["lab_slips"][0], order);
    assert_eq!(
        records["lab_cases"][0]["history"].as_array().unwrap().len(),
        4
    );
}
#[tokio::test]
async fn labwork_previews_bind_content_actor_and_laboratory_and_atomic_failure_rolls_back() {
    let (a, t, db) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let s = catalog(&a, &t).await;
    let q = prepare(&a, &t, input(&s), "proof").await;
    call(&a, &clinician, CREATE, q.clone(), 409).await;
    let mut altered = q.clone();
    altered["input"]["instructions"] = json!("Alteration");
    call(&a, &t, CREATE, altered, 409).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER abort_lab BEFORE INSERT ON audit WHEN NEW.action='record_work_order' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, CREATE, q.clone(), 500).await;
    let records = state(&a, &t).await;
    assert_eq!(records["lab_cases"], json!([]));
    assert_eq!(records["lab_slips"], json!([]));
    for r in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, r).await;
        call(&a, &staff, CREATE, q.clone(), 403).await;
        call(&a, &staff, PREVIEW, input(&s), 403).await;
    }
    call(
        &a,
        &clinician,
        SERVICE,
        service(&json!({"id":s["laboratory_id"]})),
        403,
    )
    .await;
}
#[tokio::test]
async fn labwork_mixed_orders_take_the_last_return_and_reject_changed_source_links_and_restricted_writes()
 {
    let (a, t, _) = demo_with_admin().await;
    let s = catalog(&a, &t).await;
    let mut second = service(&json!({"id":s["laboratory_id"]}));
    second["code"] = json!("DEMO-B");
    second["work_days"] = json!(5);
    second["travel_days"] = json!(0);
    second["weekdays"] = json!([1, 2, 3, 4, 5, 6]);
    let extra = call(&a, &t, SERVICE, second, 200).await;
    let mut v = input(&s);
    let other = json!({"service_id":extra["id"],"revision":1,"quantity":1,"arch":"Upper","teeth":[],"unit_cents":10400});
    v["lines"].as_array_mut().unwrap().push(other);
    let preview = call(&a, &t, PREVIEW, v.clone(), 200).await;
    assert_eq!(preview["lines"][0]["expected"], "2026-01-08");
    assert_eq!(preview["expected"], "2026-01-09");
    assert_eq!(preview["cost_cents"], 31200);
    let staff = super::permissions::setup(&a, &t, "clinician", json!(["lab"])).await;
    let input = prepare(&a, &staff, v, "mixed").await;
    call(&a, &staff, CREATE, input, 403).await;
    assert_eq!(state(&a, &t).await["lab_cases"], json!([]));
    let legacy = json!({"patient_id":1,"laboratory_id":s["laboratory_id"],"description":"Fake slip","due_date":"2026-01-09","slip_id":0});
    call(&a, &t, "/api/lab-cases/create", legacy, 422).await;
}
