use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const REVIEW: &str = "/api/diagnosis/review";
const TERM: &str = "/api/diagnosis/term";

pub(super) fn service(p: &Value, last: Value) -> Value {
    json!({"procedure_id":p["id"],"code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"status":p["status"],"previous_id":last})
}
pub(super) fn input(p: &Value) -> Value {
    json!({"patient_id":1,"action":"record","provider":"Dr. Example","service_date":date_at(0),"codes":[{"code":"X99.001"},{"code":"Z77.777"}],
       "notes":"Private fictional review","services":[service(p,Value::Null)],"request_id":"fictional-coding-001","confirm":true})
}
fn term() -> Value {
    json!({"code":"x99001","label":"Example code","active":true,"last_id":null,"request_id":"example-term-publish-1","confirm":true})
}
#[test]
fn diagnosis_code_normalization_checks_representation_only() {
    use crate::diagnosis::canonical;
    for raw in [
        "123",
        "x",
        "A00.",
        "C01.23456",
        "X.90",
        "007.77",
        "YAA.1",
        "X~2",
        "C01.2.3",
        "AAA*",
        "ZXX",
        "U8東京",
        "dd0",
        "A99:1",
        "D9K",
        " X12",
        "A1.0",
    ] {
        assert!(canonical(raw).is_err(), "{raw}");
    }
    for (raw, expected) in [
        ("x9912", "X99.12"),
        ("Z01", "Z01"),
        ("K0A.1BXX", "K0A.1BXX"),
        ("t88.xx", "T88.XX"),
    ] {
        assert_eq!(
            canonical(raw).unwrap_or_else(|e| panic!("{}", e.1)),
            expected
        );
    }
}
#[tokio::test]
async fn diagnosis_pick_list_revision_and_coding_keep_separate_immutable_snapshots() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let p = state(&a, &t).await["procedures"][0].clone();
    call(&a, &clinician, TERM, term(), 403).await;
    let published = call(&a, &t, TERM, term(), 200).await;
    assert_eq!(published["code"], "X99.001");
    assert_eq!(call(&a, &t, TERM, term(), 200).await, published);
    let mut v = input(&p);
    v["codes"][0]["term_id"] = published["id"].clone();
    let recorded = call(&a, &clinician, REVIEW, v.clone(), 200).await;
    assert_eq!(recorded["recorded_by"]["role"], "clinician");
    assert_eq!(recorded["codes"][0]["label"], "Example code");
    assert_eq!(call(&a, &clinician, REVIEW, v.clone(), 200).await, recorded);
    let mut retired = term();
    retired["request_id"] = json!("example-term-retire-1");
    retired["active"] = json!(false);
    call(&a, &t, TERM, retired.clone(), 409).await;
    retired["last_id"] = published["id"].clone();
    call(&a, &t, TERM, retired, 200).await;
    v["request_id"] = json!("other-review-123456");
    v["services"][0]["previous_id"] = recorded["id"].clone();
    v["reason"] = json!("Amended coding");
    call(&a, &clinician, REVIEW, v.clone(), 409).await;
    v["codes"] = json!([{"code":"z99xxx"}]);
    let second = call(&a, &clinician, REVIEW, v.clone(), 200).await;
    v["request_id"] = json!("withdraw-review-123456");
    v["action"] = json!("withdraw");
    v["codes"] = json!([]);
    call(&a, &clinician, REVIEW, v.clone(), 409).await;
    v["services"][0]["previous_id"] = second["id"].clone();
    v["reason"] = json!(" ");
    call(&a, &clinician, REVIEW, v.clone(), 422).await;
    v["reason"] = json!("Entered in error");
    call(&a, &clinician, REVIEW, v, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["diagnosis_reviews"].as_array().unwrap().len(), 3);
    assert_eq!(s["diagnosis_reviews"][0], recorded);
    assert_eq!(s["diagnosis_terms"][0], published);
    assert_eq!(s["ledger"], json!([]));
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=diagnosis_reviews&q=x99.001",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["events"].as_array().unwrap().len(), 1);
    assert_eq!(h["events"][0]["record"]["description"], "X99.001, Z77.777");
    assert!(!h.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn diagnosis_group_corrections_have_independent_procedure_histories() {
    let (a, t, _) = demo_with_admin().await;
    let p = state(&a, &t).await["procedures"][0].clone();
    let other=call(&a,&t,"/api/procedures",json!({"patient_id":1,"tooth":"3","status":"planned","code":"TEST","description":"Example","fee_cents":1000}),201).await;
    let mut v = input(&p);
    v["services"] = json!([service(&p, Value::Null), service(&other, Value::Null)]);
    let original = call(&a, &t, REVIEW, v, 200).await;
    let mut stale = input(&p);
    stale["request_id"] = json!("fictional-coding-002");
    stale["reason"] = json!("New review");
    call(&a, &t, REVIEW, stale.clone(), 409).await;
    stale["services"][0]["previous_id"] = original["id"].clone();
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    call(&a, &t, REVIEW, stale.clone(), 409).await;
    let s = state(&a, &t).await;
    stale["services"][0]["status"] = json!("completed");
    stale["codes"] = json!([{"code":"A00.X"}]);
    let newer = call(&a, &t, REVIEW, stale, 200).await;
    let saved = state(&a, &t).await;
    let reviews = saved["diagnosis_reviews"].as_array().unwrap();
    assert_eq!(crate::diagnosis::current(reviews, 1, 3).unwrap().0, &newer);
    assert_eq!(
        crate::diagnosis::current(reviews, 1, other["id"].as_i64().unwrap())
            .unwrap()
            .0,
        &original
    );
    assert_eq!(saved["procedures"], s["procedures"]);
    assert_eq!(saved["ledger"], s["ledger"]);
}
#[tokio::test]
async fn diagnosis_rejects_forged_sources_duplicate_codes_and_nonclinical_edits() {
    let (a, t, _) = demo_with_admin().await;
    let p = state(&a, &t).await["procedures"][0].clone();
    let v = input(&p);
    for values in [
        json!([]),
        json!([{"code":"A123"},{"code":"a12.3"}]),
        json!([{"code":"X99","label":"unapproved"}]),
        json!([{"code":"X01"},{"code":"X02"},{"code":"X03"},{"code":"X04"},{"code":"X05"}]),
    ] {
        let mut bad = v.clone();
        bad["codes"] = values;
        call(&a, &t, REVIEW, bad, 422).await;
    }
    {
        let mut bad = v.clone();
        bad["services"][0]["tooth"] = json!("9");
        call(&a, &t, REVIEW, bad, 409).await;
    }
    let mut foreign = v.clone();
    foreign["services"][0]["procedure_id"] = json!(6);
    call(&a, &t, REVIEW, foreign, 422).await;
    let mut duplicated = v.clone();
    duplicated["services"] = json!([v["services"][0], v["services"][0]]);
    call(&a, &t, REVIEW, duplicated, 422).await;
    assert_eq!(state(&a, &t).await["diagnosis_reviews"], json!([]));
    call(&a, &t, REVIEW, v.clone(), 200).await;
    for role in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, REVIEW, v.clone(), 403).await;
        if role != "read_only" {
            assert_eq!(state(&a, &staff).await["diagnosis_reviews"], json!([]));
        }
    }
}
