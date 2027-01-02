use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const RECORD: &str = "/api/endo/record";
pub(super) fn exam() -> Value {
    json!({"patient_id":1,"tooth":"14","revision":0,"action":"assessment","stage":"planned","service_date":date_at(-3),"next_date":date_at(5),
        "provider":"Dr. Morgan","series_ids":[],"procedure_id":3,"plan":"Review with the patient","notes":"Fictional endodontic assessment",
        "assessment":{"complaint":"Example symptom","course":"Short history","pain":0,"clinical":"Example finding","radiographic":"Example image interpretation",
          "pulpal":"Recorded pulp impression","apical":"Recorded apical impression",
          "tests":[{"tooth":"15","cold":"Brief","percussion":"No response"},{"tooth":"14","cold":"Lingering","electric":"21","bite":"Tender","other":"Example description"}]},
        "request_id":"endo-assessment-001","confirm":true})
}
pub(super) fn next(e: &Value, n: i64) -> Value {
    let mut q = exam();
    q["case_id"] = e["case_id"].clone();
    q["revision"] = json!(n);
    q["request_id"] = json!(format!("endo-next-entry-{n}"));
    q
}
pub(super) fn void(e: &Value, n: i64) -> Value {
    json!({"patient_id":1,"tooth":e["tooth"],"case_id":e["case_id"],"supersedes_id":e["id"],"revision":n,
        "reason":"Incorrect example entry","void":true,"request_id":format!("void-endo-case-{n}"),"confirm":true})
}
#[tokio::test]
async fn endo_assessment_attests_comparison_results_linked_referral_and_snapshot_without_charging()
{
    let (a, t, _) = demo_with_admin().await;
    let r=call(&a,&t,"/api/care/referrals",json!({"patient_id":1,"direction":"incoming","specialty":"Endodontics","contact":"Referring office","tooth":"14","reason":"Fictional exercise","due_date":date_at(7)}),201).await;
    let user = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    let mut q = exam();
    q["referral_id"] = r["id"].clone();
    let e = call(&a, &user, RECORD, q.clone(), 200).await;
    assert_eq!(e, call(&a, &user, RECORD, q.clone(), 200).await);
    assert!(
        e["test_summary"]
            .as_str()
            .unwrap()
            .contains("Comparison #15")
    );
    assert!(e["test_summary"].as_str().unwrap().contains("Target #14"));
    assert!(e["endo_details"].as_str().unwrap().contains("Pain · 0/10"));
    assert_eq!(e["procedure"]["code"], "DEMO-EXAM");
    assert_eq!(e["recorded_by"]["role"], "clinician");
    assert_eq!(e["referral_id"], r["id"]);
    q["request_id"] = json!("second-active-case-same-tooth");
    call(&a, &t, RECORD, q, 409).await;
    let st = state(&a, &t).await;
    assert_eq!(st["endo_cases"].as_array().unwrap().len(), 1);
    assert_eq!(st["endo_cases"][0]["current_event_id"], e["id"]);
    assert_eq!(st["endo_events"].as_array().unwrap().len(), 1);
    for key in [
        "ledger",
        "procedures",
        "referrals",
        "appointments",
        "tooth_findings",
        "signed_notes",
    ] {
        assert_eq!(st[key], before[key])
    }
    let printed = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=endo_events&q=lingering",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(printed["total"], 1);
    assert_eq!(
        printed["events"][0]["record"]["test_summary"],
        e["test_summary"]
    );
    for k in [
        "fee_cents",
        "request_id",
        "fingerprint",
        "8500",
        "name_of_insurer",
    ] {
        assert!(!printed.to_string().contains(k))
    }
}
#[tokio::test]
async fn endo_corrections_keep_order_mark_replacements_and_rebuild_the_latest_case() {
    let (a, t, _) = demo_with_admin().await;
    let e = call(&a, &t, RECORD, exam(), 200).await;
    let mut q = next(&e, 1);
    q["service_date"] = date_at(-1);
    q["stage"] = json!("monitor");
    let next_event = call(&a, &t, RECORD, q, 200).await;
    let mut edit = next(&e, 2);
    edit["supersedes_id"] = e["id"].clone();
    edit["reason"] = json!("Transcription error");
    edit["assessment"]["tests"][1]["electric"] = json!("23");
    edit["service_date"] = date_at(0);
    call(&a, &t, RECORD, edit.clone(), 409).await;
    edit["service_date"] = date_at(-3);
    let revised = call(&a, &t, RECORD, edit, 200).await;
    assert_eq!(revised["sequence"], 1);
    let s = state(&a, &t).await;
    assert_eq!(s["endo_cases"][0]["current_event_id"], next_event["id"]);
    assert_eq!(s["endo_cases"][0]["stage"], "monitor");
    assert_eq!(s["endo_events"][0], e);
    call(&a, &t, RECORD, void(&e, 3), 409).await;
    call(&a, &t, RECORD, void(&next_event, 2), 409).await;
    call(&a, &t, RECORD, void(&next_event, 3), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["endo_cases"][0]["current_event_id"], revised["id"]);
    assert_eq!(s["endo_cases"][0]["stage"], "planned");
    call(&a, &t, RECORD, void(&revised, 4), 200).await;
    assert_eq!(state(&a, &t).await["endo_cases"][0]["stage"], "void");
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=endo_events",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 5);
    assert_eq!(h["events"][0]["record"]["status"], "void");
    assert_eq!(h["events"][4]["record"]["status"], "superseded");
    assert_eq!(h["events"][4]["record"]["replacement_id"], revised["id"]);
}
#[tokio::test]
async fn endo_exams_require_recognized_teeth_explicit_findings_permissions_and_current_health() {
    let (a, t, _) = demo_with_admin().await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &limited, RECORD, exam(), 403).await;
    for (path, value) in [
        ("/assessment/pain", json!(11)),
        ("/tooth", json!("00")),
        ("/assessment/pulpal", json!(" ")),
        ("/assessment/tests", json!([])),
        ("/assessment/tests", json!([{"tooth":"14"}])),
        ("/assessment/tests/0/tooth", json!("14")),
        ("/assessment/tests/1/tooth", json!("16")),
        ("/service_date", date_at(3)),
        ("/next_date", date_at(-5)),
        ("/procedure_id", json!(6)),
        ("/confirm", json!(false)),
    ] {
        let mut q = exam();
        *q.pointer_mut(path).unwrap() = value;
        call(&a, &t, RECORD, q, 422).await;
    }
    let mut q = exam();
    q["tooth"] = json!("AS");
    q["assessment"]["tests"] = json!([]);
    q["assessment"]["no_tests_reason"] = json!("Patient declined");
    q["appointment_id"] = json!(2);
    call(&a, &t, RECORD, q.clone(), 422).await;
    q["service_date"] = date_at(0);
    let item = super::summaries::allergy(&a, &t).await;
    call(&a, &t, RECORD, q.clone(), 409).await;
    assert_eq!(state(&a, &t).await["endo_cases"], json!([]));
    q["medical_snapshot"] = json!({"review_id":null,"entry_ids":[item["id"]]});
    let signed = call(&a, &t, RECORD, q, 200).await;
    assert_eq!(signed["appointment_id"], 2);
    assert_eq!(signed["medical_snapshot"]["entry_ids"], json!([item["id"]]));
    assert!(
        signed["test_summary"]
            .as_str()
            .unwrap()
            .contains("Patient declined")
    );
    for role in ["billing", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, RECORD, exam(), 403).await;
        let rows = state(&a, &u).await;
        assert_eq!(
            rows["endo_events"].as_array().unwrap().len(),
            usize::from(role == "read_only")
        );
    }
}
