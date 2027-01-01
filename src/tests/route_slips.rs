use super::implants::state;
use super::ortho::{call, date_at};
use super::preparation::{UPDATE, command, step};
use super::*;
const SLIPS: &str = "/api/preparation/slips";
async fn request_for(a: &Router, t: &str) -> Value {
    let appointments = state(a, t).await["appointments"].clone();
    let selected = appointments
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .rev()
        .map(|v| json!({"id":v["id"],"patient_id":v["patient_id"],"start":v["start"]}))
        .collect::<Vec<_>>();
    json!({"selected":selected,"day":date_at(0),"sections":["preparation","next"]})
}
#[tokio::test]
async fn route_slips_sort_visits_separate_patients_and_only_include_selected_sections() {
    let (a, t, _) = demo_with_admin().await;
    let mut options = request_for(&a, &t).await;
    let history = step(&a, &t, "history").await;
    call(&a, &t, UPDATE, command(&history, "exception"), 200).await;
    let compact = call(&a, &t, SLIPS, options.clone(), 200).await;
    assert_eq!(compact["copies"][0]["name"], "Alex Rivera");
    assert_eq!(compact["copies"][1]["name"], "Jamie Chen");
    for k in [
        "in person",
        "penicillin",
        "DEMO-EXAM",
        "Room 3",
        "demo0@example.com",
        "555-",
        "medical_alerts",
        "observations",
        "review_note",
    ] {
        assert!(!compact.to_string().contains(k), "{k}");
    }
    super::benefits::plan(&a, &t).await;
    let visit = state(&a, &t).await["appointments"][0].clone();
    call(
        &a,
        &t,
        "/api/appointments/2/edit",
        json!({"expected_appointment":visit,"procedure_ids":[3],"time_locked":true}),
        200,
    )
    .await;
    call(&a,&t,"/api/ledger",json!({"kind":"payment","amount_cents":-2300,"patient_id":1,"description":"Private batch comment"}),201).await;
    options["sections"] = json!([
        "contact",
        "account",
        "alerts",
        "insurance",
        "planned",
        "services",
        "next",
        "preparation"
    ]);
    let full = call(&a, &t, SLIPS, options, 200).await;
    let alex = &full["copies"][0];
    let jamie = &full["copies"][1];
    assert_eq!(alex["account"]["balance_cents"], -2300);
    assert_eq!(alex["services"][0]["code"], "DEMO-EXAM");
    assert_eq!(alex["planned"], json!([]));
    assert_eq!(jamie["services"], json!([]));
    assert_eq!(jamie["planned"][0]["id"], 6);
    assert_eq!(alex["insurance"][0]["carrier"], "Example");
    assert_eq!(jamie["insurance"], json!([]));
    assert!(alex["alerts"].as_str().unwrap().contains("penicillin"));
    for word in ["penicillin", "Alex", "demo0", "2300", "Example"] {
        assert!(!contains_display_value(jamie, word), "{word}");
    }
    for word in [
        "in person",
        "Private batch",
        "DEMO-123",
        "subscriber_id",
        "fee_cents",
        "8500",
        "notes",
    ] {
        assert!(!contains_display_value(&full["copies"], word), "{word}");
    }
}
#[tokio::test]
async fn route_slips_protect_clinical_and_account_sections_and_internal_appointment_details() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let billing = demo_staff(&a, &t, "billing").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let read = demo_staff(&a, &t, "read_only").await;
    let mut request = request_for(&a, &t).await;
    for (token, k, code) in [
        (&billing, "alerts", 403),
        (&billing, "planned", 403),
        (&clinician, "insurance", 403),
        (&clinician, "account", 403),
        (&front, "account", 403),
        (&front, "services", 403),
        (&front, "alerts", 403),
        (&front, "contact", 200),
        (&read, "account", 200),
        (&clinician, "services", 200),
        (&billing, "insurance", 200),
        (&front, "notes", 422),
    ] {
        request["sections"] = json!([k]);
        call(&a, token, SLIPS, request.clone(), code).await;
    }
    request["sections"] = json!(["contact", "contact"]);
    call(&a, &t, SLIPS, request.clone(), 422).await;
    request["sections"] = json!([]);
    request["selected"][0]["patient_id"] = json!(1);
    call(&a, &front, SLIPS, request.clone(), 409).await;
    request["selected"][0] = request["selected"][1].clone();
    call(&a, &t, SLIPS, request, 422).await;
}
#[tokio::test]
async fn route_slips_recheck_selected_evidence_before_printing_and_audit_every_visit() {
    let (a, t, db) = demo_with_admin().await;
    let mut opts = request_for(&a, &t).await;
    opts["sections"] = json!(["account"]);
    let first = call(&a, &t, SLIPS, opts.clone(), 200).await;
    opts["digest"] = first["digest"].clone();
    let checked = call(&a, &t, SLIPS, opts.clone(), 200).await;
    assert_eq!(checked, json!({"digest":opts["digest"]}));
    call(&a,&t,"/api/ledger",json!({"kind":"payment","amount_cents":-100,"patient_id":4,"description":"Payment after preview"}),201).await;
    call(&a, &t, SLIPS, opts, 409).await;
    let audit_count: i64 = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit WHERE action='check_route_slip' AND entity_id IN (2,5)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 2);
}
