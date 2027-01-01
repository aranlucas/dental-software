use super::implants::state;
use super::ortho::{call, date_at};
use super::*;

pub(super) const SUBMIT: &str = "/api/vitals/record";
pub(super) fn example() -> Value {
    json!({"patient_id":1,"service_date":date_at(-1),"time":"09:10","context":"Before visit","provider":"Dr. Morgan","arm":"Left","position":"Seated","route":"Temporal",
        "readings":{"systolic":{"value":"120","unit":"mmHg"},"diastolic":{"value":"85","unit":"mmHg"},"pulse":{"value":"72","unit":"bpm"},
        "height":{"value":"70","unit":"in"},"weight":{"value":"165","unit":"lb"},"temperature":{"value":"98.6","unit":"°F"},
        "oxygen":{"value":"99","unit":"%"},"pain":{"value":"0","unit":"/10"},"fev1":{"value":"3.01","unit":"L"}},
        "notes":"Example readings only","confirm":true,"request_id":"record-reading-00001"})
}
#[tokio::test]
async fn vitals_keep_original_units_replay_and_project_history_without_pricing() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let mut q = example();
    let original = call(&a, &clinician, SUBMIT, q.clone(), 200).await;
    assert_eq!(call(&a, &clinician, SUBMIT, q.clone(), 200).await, original);
    assert_eq!(original["readings"]["height"]["value"], "70");
    assert_eq!(original["readings"]["height"]["metric_value"], 177.8);
    assert_eq!(original["readings"]["temperature"]["metric_value"], 37.0);
    assert_eq!(original["readings"]["bmi"]["value"], "23.7");
    assert_eq!(original["readings"]["pain"]["value"], "0");
    q["request_id"] = json!("duplicate-vital-set-01");
    call(&a, &clinician, SUBMIT, q, 409).await;
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=vital_signs&q=temporal",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 1);
    assert!(
        h["events"][0]["record"]["measurements"]
            .as_str()
            .unwrap()
            .contains("98.6 °F")
    );
    assert!(!h.to_string().contains("fingerprint"));
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"], json!([]));
    assert_eq!(s["vital_signs"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn vitals_check_pairs_precision_units_scales_times_and_isolated_patient_links() {
    let (a, t, _) = demo_with_admin().await;
    for (path, value) in [
        ("/time", json!("9:0")),
        ("/time", json!("25:30")),
        ("/service_date", date_at(1)),
        ("/appointment_id", json!(5)),
        ("/appointment_id", json!(2)),
        ("/route", json!("Unknown")),
        ("/readings/pulse/value", json!("65.7")),
        ("/readings/systolic/unit", json!("kg")),
        ("/readings/oxygen/value", json!("101")),
        ("/readings/pain/value", json!("11")),
        ("/readings/height/value", json!("0")),
        ("/readings/weight/value", json!("23e1")),
        ("/readings", json!({})),
        (
            "/readings",
            json!({"systolic":{"value":"123","unit":"mmHg"}}),
        ),
    ] {
        let mut q = example();
        q["appointment_id"] = Value::Null;
        *q.pointer_mut(path).unwrap() = value;
        call(&a, &t, SUBMIT, q, 422).await;
    }
    let mut q = example();
    q["readings"]["bmi"] = json!({"value":"14","unit":"kg/m²"});
    call(&a, &t, SUBMIT, q, 422).await;
    let mut q = example();
    q["readings"].as_object_mut().unwrap().remove("weight");
    q["service_date"] = date_at(0);
    q["time"] = json!("00:00");
    q["appointment_id"] = json!(2);
    let signed = call(&a, &t, SUBMIT, q, 200).await;
    assert!(signed["readings"].get("bmi").is_none());
    assert_eq!(signed["appointment_id"], 2);
}
#[tokio::test]
async fn vitals_corrections_are_append_only_void_is_terminal_and_other_charts_are_rejected() {
    let (a, t, _) = demo_with_admin().await;
    let first = call(&a, &t, SUBMIT, example(), 200).await;
    let mut q = example();
    q["supersedes_id"] = first["id"].clone();
    q["readings"]["pulse"]["value"] = json!("75");
    q["request_id"] = json!("correction-of-vital-signs");
    call(&a, &t, SUBMIT, q.clone(), 422).await;
    q["reason"] = json!("Transcription");
    q["patient_id"] = json!(4);
    call(&a, &t, SUBMIT, q.clone(), 422).await;
    q["patient_id"] = json!(1);
    let second = call(&a, &t, SUBMIT, q.clone(), 200).await;
    q["request_id"] = json!("stale-correction-attempt");
    call(&a, &t, SUBMIT, q, 409).await;
    let mut cancel = json!({"patient_id":1,"void":true,"supersedes_id":second["id"],"reason":"Test entry","request_id":"example-void-reading-001","confirm":true});
    let removed = call(&a, &t, SUBMIT, cancel.clone(), 200).await;
    cancel["request_id"] = json!("example-void-reading-002");
    cancel["supersedes_id"] = removed["id"].clone();
    call(&a, &t, SUBMIT, cancel, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["vital_signs"][0], first);
    assert_eq!(s["vital_signs"][1]["readings"]["pulse"]["value"], "75");
    assert!(s["vital_signs"][2].get("readings").is_none());
}
#[tokio::test]
async fn vitals_can_link_a_specialty_source_once_and_restrict_access() {
    let (a, t, _) = demo_with_admin().await;
    let original=call(&a,&t,"/api/care/specialty",json!({"patient_id":1,"service_date":date_at(-1),"record_type":"Vital signs","reference":"Sample","description":"Original entries","notes":"Example text"}),201).await;
    let mut q = example();
    q["legacy_id"] = original["id"].clone();
    let clinician = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &clinician, SUBMIT, q.clone(), 403).await;
    call(&a, &t, SUBMIT, q.clone(), 200).await;
    q["time"] = json!("10:13");
    q["request_id"] = json!("vital-attempt-source-2");
    call(&a, &t, SUBMIT, q.clone(), 409).await;
    for r in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, r).await;
        call(&a, &staff, SUBMIT, q.clone(), 403).await;
        if r != "read_only" {
            assert_eq!(state(&a, &staff).await["vital_signs"], json!([]));
            call(
                &a,
                &staff,
                "/api/patients/1/clinical-history?kind=vital_signs",
                Value::Null,
                403,
            )
            .await;
        }
    }
}
#[tokio::test]
async fn vitals_linked_exam_preserves_signed_values_and_identifies_later_changes() {
    let (a, t, _) = demo_with_admin().await;
    let first = call(&a, &t, SUBMIT, example(), 200).await;
    let mut exam = json!({"patient_id":1,"exam_date":date_at(-2),"exam_type":"Periodic","vital_id":first["id"],"attest":true,"subjective":"Demo","objective":"Demo","assessment":"Demo","plan":"Demo"});
    call(&a, &t, "/api/care/exams", exam.clone(), 422).await;
    exam["exam_date"] = date_at(0);
    let signed = call(&a, &t, "/api/care/exams", exam.clone(), 201).await;
    assert!(
        signed["vital_reading"]
            .as_str()
            .unwrap()
            .contains("Pulse 72 bpm")
    );
    let mut newer = example();
    newer["supersedes_id"] = first["id"].clone();
    newer["request_id"] = json!("replace-observations-001");
    newer["reason"] = json!("Data entry");
    newer["readings"]["pulse"]["value"] = json!("80");
    let second = call(&a, &t, SUBMIT, newer, 200).await;
    call(&a, &t, "/api/care/exams", exam, 409).await;
    assert_eq!(state(&a, &t).await["examinations"][0], signed);
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=examinations",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(
        h["events"][0]["record"]["vital_correction_id"],
        second["id"]
    );
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=vital_signs",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["events"][1]["record"]["status"], "superseded");
}
#[tokio::test]
async fn vitals_unknown_time_only_allowed_on_reported_or_outside_history() {
    let (a, t, _) = demo_with_admin().await;
    let mut q = example();
    q["time"] = json!("");
    call(&a, &t, SUBMIT, q.clone(), 422).await;
    q["context"] = json!("Outside record");
    let signed = call(&a, &t, SUBMIT, q, 200).await;
    assert_eq!(signed["time"], "");
}
