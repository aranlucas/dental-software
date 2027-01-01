use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const SIGN: &str = "/api/dentition/sign";
const FINDING: &str = "/api/tooth_findings";
const EXAM: &str = "/api/perio-exams/create";
fn batch(rows: Value) -> Value {
    json!({"patient_id":1,"observed_date":date_at(0),"entries":rows,"note":"Review before visit","provider":"Dr. Example","confirm":true,"request_id":"dentition-review-001"})
}
fn observation(tooth: &str, status: &str) -> Value {
    json!({"patient_id":1,"tooth":tooth,"finding":status,"observed_date":date_at(-1)})
}
fn exam(items: Value) -> Value {
    json!({"patient_id":1,"exam_date":date_at(0),"provider":"Dr. Example","teeth":[],"chart_status_ids":items,"margin_convention":"coronal_positive"})
}
#[tokio::test]
async fn dentition_reconciles_multiple_statuses_and_preserves_other_findings() {
    let (a, t, _) = demo_with_admin().await;
    let clinical = demo_staff(&a, &t, "clinician").await;
    let first = call(&a, &clinical, FINDING, observation("8", "present"), 201).await;
    let second = call(&a, &clinical, FINDING, observation("8", "missing"), 201).await;
    let repair = call(&a, &clinical, FINDING, observation("8", "restoration"), 201).await;
    let q = batch(
        json!([{"tooth":"8","status":"implant","prior_ids":[first["id"],second["id"]]},
       {"tooth":"A","status":"missing","prior_ids":[],"exclude_claim":true},{"tooth":"SS","status":"unerupted","prior_ids":[]},
       {"tooth":"82","status":"present","prior_ids":[]}]),
    );
    let mut invalid = q.clone();
    invalid["entries"][0]["prior_ids"] = json!([second["id"]]);
    call(&a, &t, SIGN, invalid, 409).await;
    let signed = call(&a, &clinical, SIGN, q.clone(), 200).await;
    assert_eq!(signed, call(&a, &clinical, SIGN, q, 200).await);
    assert_eq!(signed["recorded_by"]["role"], "clinician");
    let s = state(&a, &clinical).await;
    let all = s["tooth_findings"].as_array().unwrap();
    assert_eq!(all.len(), 7);
    assert_eq!(all[0], first);
    assert_eq!(all[1], second);
    assert_eq!(all[2], repair);
    assert_eq!(all[3]["additional_status_ids"], json!([second["id"]]));
    let active = crate::dentition::current(all, 1);
    assert_eq!(active["8"].len(), 1);
    assert_eq!(active["8"][0]["finding"], "implant");
    assert_eq!(active["A"][0]["exclude_claim"], true);
    let mut stale = observation("8", "present");
    stale["supersedes_id"] = second["id"].clone();
    call(&a, &t, FINDING, stale, 409).await;
    let hist = call(
        &a,
        &t,
        "/api/patients/1/clinical-history?kind=tooth_findings",
        Value::Null,
        200,
    )
    .await;
    let events = hist["events"].as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e["record"]["status"] == "superseded")
            .count(),
        2
    );
    assert!(s["ledger"].as_array().unwrap().is_empty());
}
#[tokio::test]
async fn dentition_rejects_bad_metadata_unauthorized_signers_and_partial_saves() {
    let (a, t, _) = demo_with_admin().await;
    let q = batch(
        json!([{"tooth":"4","status":"missing","prior_ids":[]},{"tooth":"3","status":"present","prior_ids":[]}]),
    );
    for role in ["receptionist", "billing", "read_only"] {
        let other = demo_staff(&a, &t, role).await;
        call(&a, &other, SIGN, q.clone(), 403).await;
    }
    for (k, v) in [
        ("tooth", json!("33")),
        ("tooth", json!("4")),
        ("tooth", json!("03")),
        ("status", json!("undetermined")),
        ("status", json!("extraction_planned")),
        ("status", json!("invalid")),
        ("procedure_id", json!(3)),
        ("exclude_claim", json!(true)),
        ("exclude_claim", json!("1")),
    ] {
        let mut invalid = q.clone();
        invalid["entries"][1][k] = v;
        call(&a, &t, SIGN, invalid, 422).await;
    }
    for (k, v) in [
        ("additional_status_ids", json!([3])),
        ("exclude_claim", json!(true)),
        ("status_procedure_id", json!(3)),
        ("finding", json!(" extraction_planned ")),
    ] {
        let mut invalid = observation("4", "present");
        invalid[k] = v;
        call(&a, &t, FINDING, invalid, 422).await;
    }
    let s = state(&a, &t).await;
    assert_eq!(s["dentition_reviews"], json!([]));
    assert_eq!(s["tooth_findings"], json!([]));
    call(&a, &t, SIGN, q.clone(), 200).await;
    let mut other = q;
    other["note"] = json!("Modified");
    call(&a, &t, SIGN, other, 409).await;
}
#[tokio::test]
async fn dentition_future_extractions_use_the_same_tooth_and_need_separate_completion() {
    let (a, t, _) = demo_with_admin().await;
    let (s, res) =
        authenticated_request(&a, &t, "PUT", "/api/procedures/3", json!({"tooth":"3"})).await;
    assert_eq!(s, 200, "{res}");
    let mut v =
        batch(json!([{"tooth":"3","status":"extraction_planned","prior_ids":[],"procedure_id":3}]));
    for (key, bad) in [
        ("tooth", json!("2")),
        ("procedure_id", json!(6)),
        ("status", json!("extracted")),
    ] {
        let mut invalid = v.clone();
        invalid["entries"][0][key] = bad;
        call(&a, &t, SIGN, invalid, 422).await;
    }
    let reviewed = call(&a, &t, SIGN, v.clone(), 200).await;
    let first = &reviewed["entries"][0]["finding_id"];
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    let s = state(&a, &t).await;
    v["entries"][0]["prior_ids"] = json!([first]);
    v["request_id"] = json!("dentition-review-002");
    call(&a, &t, SIGN, v.clone(), 422).await;
    v["entries"][0]["status"] = json!("extracted");
    let mut stale = v.clone();
    stale["observed_date"] = date_at(-1);
    call(&a, &t, SIGN, stale, 422).await;
    call(&a, &t, SIGN, v, 200).await;
    let next = state(&a, &t).await;
    assert_eq!(s["ledger"], next["ledger"]);
    assert_eq!(s["procedures"], next["procedures"]);
    assert_eq!(next["tooth_findings"][1]["finding"], "missing");
}
#[tokio::test]
async fn dentition_only_confirmed_current_permanent_findings_seed_new_blank_perio_chart() {
    let (a, t, _) = demo_with_admin().await;
    let q = batch(
        json!([{"tooth":"9","status":"missing","prior_ids":[]},{"tooth":"29","status":"unerupted","prior_ids":[]},{"tooth":"T","status":"missing","prior_ids":[]},{"tooth":"11","status":"implant","prior_ids":[]}]),
    );
    let s = call(&a, &t, SIGN, q, 200).await;
    let id = |i: usize| s["entries"][i]["finding_id"].clone();
    for wrong in [json!([id(2)]), json!([id(3)]), json!([id(0), 3])] {
        call(&a, &t, EXAM, exam(wrong), 409).await;
    }
    let mut foreign = exam(json!([id(0)]));
    foreign["patient_id"] = json!(4);
    call(&a, &t, EXAM, foreign, 409).await;
    let mut stale = exam(json!([id(0)]));
    stale["exam_date"] = date_at(-3);
    call(&a, &t, EXAM, stale, 409).await;
    let e = call(&a, &t, EXAM, exam(json!([id(0), id(1)])), 201).await;
    let rows = e["teeth"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|f| f["tooth"] == "9" && f["missing"] == true)
    );
    assert!(
        rows.iter().any(|f| f["tooth"] == "29"
            && f["skip_reason"] == "Unerupted"
            && f["missing"] == false)
    );
    assert_eq!(e["initial_statuses"].as_array().unwrap().len(), 2);
    let mut change = batch(json!([{"tooth":"9","status":"present","prior_ids":[id(0)]}]));
    change["request_id"] = json!("dentition-review-002");
    call(&a, &t, SIGN, change, 200).await;
    call(&a, &t, EXAM, exam(json!([id(0)])), 409).await;
    assert_eq!(state(&a, &t).await["perio_exams"][0], e);
}
