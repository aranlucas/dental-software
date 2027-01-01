use super::*;

pub(super) const CASE: &str = "/api/ortho/case";
pub(super) const VISIT: &str = "/api/ortho/visit";
pub(super) async fn call(a: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, o) =
        authenticated_request(a, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, status, "{path} {o}");
    o
}
pub(super) fn date_at(days: i64) -> Value {
    json!(Local::now().date_naive() + chrono::Duration::days(days))
}
pub(super) fn opening() -> Value {
    json!({"patient_id":1,"title":"Example case","revision":0,"service_date":date_at(-45),"provider":"Dr. Morgan","appliance":"Demo fixed","goals":"Fictional exercise","transfer_from":"Example office","status":"active","expected_end":date_at(410),"target_visits":14,"next_date":date_at(-3),"procedure_id":3,"reason":"Initial plan","confirm":true,"request_id":"ortho-case-open-0001"})
}
pub(super) fn card(case: &Value) -> Value {
    json!({"patient_id":1,"case_id":case["case_id"],"revision":1,"service_date":date_at(0),"visit_type":"adjustment","provider":"Dr. Morgan","upper":"Upper wire example","lower":"Lower wire example","appliance":"Demo fixed","elastics":"Demo supply","hygiene":"Reviewed","cooperation":"Fictional entry","appointment_id":2,"procedure_id":3,"notes":"Example adjustment","next_steps":"Next review","next_date":date_at(42),"confirm":true,"request_id":"ortho-visit-0001"})
}
pub(super) async fn start(a: &Router, t: &str) -> Value {
    call(a, t, CASE, opening(), 200).await
}
fn change(first: &Value, status: &str, revision: u64) -> Value {
    let mut v = opening();
    v["case_id"] = first["case_id"].clone();
    v["revision"] = json!(revision);
    v["status"] = json!(status);
    v["next_date"] = json!("");
    v["service_date"] = date_at(0);
    v["request_id"] = json!(format!("ortho-plan-change-{revision}-{status}"));
    v
}

#[tokio::test]
async fn ortho_case_is_unique_private_and_clinical_writes_are_restricted() {
    let (a, t, db) = demo_with_admin().await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &limited, CASE, opening(), 403).await;
    let first = start(&a, &t).await;
    assert_eq!(start(&a, &t).await, first);
    assert_eq!(first["start_date"], date_at(-45));
    let mut other = opening();
    other["request_id"] = json!("ortho-other-case-1001");
    call(&a, &t, CASE, other, 409).await;
    call(&a, &limited, VISIT, card(&first), 403).await;
    for role in ["billing", "read_only", "receptionist"] {
        let staff = demo_staff(&a, &t, role).await;
        for endpoint in [CASE, VISIT] {
            call(&a, &staff, endpoint, opening(), 403).await;
        }
        let s = call(&a, &staff, "/api/state", Value::Null, 200).await;
        assert_eq!(
            s["ortho_cases"].as_array().unwrap().len(),
            usize::from(role == "read_only")
        );
    }
    let c = db.lock().unwrap();
    for k in ["ortho_cases", "ortho_plans"] {
        assert_eq!(list(&c, k).unwrap_or_default().len(), 1);
    }
}
#[tokio::test]
async fn ortho_visit_signing_rechecks_revisions_and_retains_linked_facts_in_nonfinancial_history() {
    let (a, t, _) = demo_with_admin().await;
    let dentist = demo_staff(&a, &t, "clinician").await;
    let first = start(&a, &dentist).await;
    let q = card(&first);
    let item = call(&a, &dentist, VISIT, q.clone(), 200).await;
    assert_eq!(item["code"], "DEMO-EXAM");
    assert_eq!(item["room"], "Room 1");
    assert_eq!(item, call(&a, &dentist, VISIT, q.clone(), 200).await);
    call(&a, &t, VISIT, q.clone(), 409).await;
    let mut stale = q.clone();
    stale["request_id"] = json!("ortho-visit-extra-00002");
    call(&a, &t, VISIT, stale.clone(), 409).await;
    stale["revision"] = json!(2);
    call(&a, &t, VISIT, stale, 409).await;
    call(&a, &t, CASE, change(&first, "retention", 1), 409).await;
    let history = call(
        &a,
        &dentist,
        "/api/patients/1/clinical-history/print?kind=ortho_visits&q=upper",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(history["events"][0]["record"]["notes"], q["notes"]);
    assert_eq!(history["events"][0]["record"]["upper"], q["upper"]);
    for key in ["fee_cents", "request_id", "fingerprint"] {
        assert!(!history.to_string().contains(key));
    }
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["procedures"].as_array().unwrap().len(), 4);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn ortho_no_cross_chart_links_or_out_of_order_visits_and_failed_writes_roll_back() {
    let (a, t, db) = demo_with_admin().await;
    let first = start(&a, &t).await;
    for (field, value) in [
        ("procedure_id", json!(6)),
        ("patient_id", json!(4)),
        ("appointment_id", json!(5)),
        ("service_date", date_at(1)),
        ("service_date", date_at(-48)),
        ("service_date", date_at(-1)),
        ("next_date", date_at(0)),
        ("tray_number", json!(2)),
        ("void", json!("no")),
        ("confirm", json!(false)),
        ("notes", json!("")),
    ] {
        let mut q = card(&first);
        q[field] = value;
        call(&a, &t, VISIT, q, 422).await;
    }
    let mut q = card(&first);
    q["tray_number"] = json!(3);
    q["tray_total"] = json!(2);
    call(&a, &t, VISIT, q, 422).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_ortho BEFORE INSERT ON audit WHEN NEW.action='sign_ortho_visit' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, VISIT, card(&first), 500).await;
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["ortho_visits"], json!([]));
    assert_eq!(s["ortho_cases"][0]["revision"], 1);
}
#[tokio::test]
async fn ortho_pauses_closure_and_signed_corrections_preserve_the_original_card() {
    let (a, t, db) = demo_with_admin().await;
    let first = start(&a, &t).await;
    let item = call(&a, &t, VISIT, card(&first), 200).await;
    let pause = call(&a, &t, CASE, change(&first, "paused", 2), 200).await;
    assert_eq!(pause["previous_id"], first["id"]);
    let mut backdate = change(&first, "active", 3);
    backdate["service_date"] = date_at(-3);
    call(&a, &t, CASE, backdate, 409).await;
    call(&a, &t, CASE, change(&first, "completed", 3), 409).await;
    call(&a, &t, CASE, change(&first, "active", 3), 200).await;
    call(&a, &t, CASE, change(&first, "retention", 4), 200).await;
    call(&a, &t, CASE, change(&first, "completed", 5), 200).await;
    let mut correction = card(&first);
    correction["revision"] = json!(6);
    correction["request_id"] = json!("ortho-visit-correction-3");
    call(&a, &t, VISIT, correction.clone(), 409).await;
    correction["supersedes_id"] = item["id"].clone();
    correction["notes"] = json!("Corrected wording");
    call(&a, &t, VISIT, correction.clone(), 422).await;
    correction["reason"] = json!("Correction");
    let updated = call(&a, &t, VISIT, correction.clone(), 200).await;
    assert_eq!(updated["plan_id"], first["id"]);
    correction["revision"] = json!(7);
    correction["request_id"] = json!("ortho-visit-void-4");
    correction["void"] = json!(true);
    call(&a, &t, VISIT, correction.clone(), 409).await;
    correction["supersedes_id"] = updated["id"].clone();
    let voided = call(&a, &t, VISIT, correction, 200).await;
    assert_eq!(voided["status"], "void");
    let c = db.lock().unwrap();
    assert_eq!(
        list(&c, "ortho_visits").unwrap_or_default(),
        [item, updated, voided]
    );
    assert!(
        crate::ortho::current_visits(&c, first["case_id"].as_i64().unwrap())
            .unwrap_or_else(|e| panic!("{}", e.1))
            .is_empty()
    );
}
