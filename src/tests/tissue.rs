use super::implants::state;
use super::ortho::{call, date_at};
use super::sharing::add;
use super::*;
pub(super) const SIGN: &str = "/api/tissue/sign";
pub(super) const TERMS: &str = "/api/tissue/terms";
pub(super) fn exam() -> Value {
    json!({"action":"exam","patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12"},"provider":"Dr. Morgan","service_date":date_at(-2),"reviewed":["upper_lip","dorsum"],"photos":[],
 "findings":[{"name":"Example change","region":"right_buccal","scope":"spot","point":{"x":170,"y":245},"detail":"Fictional chart finding","location":"Near midline mark","length":"4.5","width":"3","angle":126},{"name":"Example observation","scope":"region","region":"palate","detail":"Original observation"}],"notes":"Fictional clinical review","plan":"Review progress","next_date":date_at(5),"request_id":"tissue-exam-first-entry","confirm":true})
}
pub(super) fn correct(q: &Value, e: &Value) -> Value {
    let mut v = q.clone();
    v["request_id"] = json!(format!("soft-tissue-correction-{}", e["id"]));
    v["reason"] = json!("Corrected location");
    v["supersedes_id"] = e["id"].clone();
    v
}
#[tokio::test]
async fn tissue_saves_region_and_spot_findings_revisions_and_history_independently() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let q = exam();
    let before = state(&a, &t).await;
    let e = call(&a, &doc, SIGN, q.clone(), 200).await;
    assert_eq!(e, call(&a, &doc, SIGN, q.clone(), 200).await);
    assert_eq!(e["findings"][0]["area"], "Right buccal mucosa");
    assert_eq!(e["findings"][0]["measurements"]["width"], "3.0");
    assert_eq!(e["findings"][1]["scope"], "region");
    let mut dup = q.clone();
    dup["request_id"] = json!("same-day-duplicate-tissue");
    call(&a, &t, SIGN, dup, 409).await;
    let mut update = correct(&q, &e);
    update["findings"][0]["point"]["x"] = json!(190);
    let changed = call(&a, &doc, SIGN, update.clone(), 200).await;
    assert_eq!(changed["original_id"], e["id"]);
    update["request_id"] = json!("stale-chart-exam-editor");
    call(&a, &t, SIGN, update, 409).await;
    let v = json!({"patient_id":1,"action":"retract","identity":q["identity"],"supersedes_id":changed["id"],"service_date":q["service_date"],"reason":"Wrong visit date","confirm":true,"request_id":"tissue-retract-example"});
    let r = call(&a, &t, SIGN, v, 200).await;
    assert_eq!(r["original_id"], e["id"]);
    let current = state(&a, &t).await;
    for k in [
        "appointments",
        "procedures",
        "ledger",
        "tooth_findings",
        "perio_exams",
    ] {
        assert_eq!(current[k], before[k]);
    }
    assert_eq!(current["tissue_exams"][0], e);
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=tissue_exams&q=Fictional",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 2);
    assert!(h.to_string().contains("superseded"));
    assert!(!h.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn tissue_rejects_unexamined_conflicting_or_impossible_locations_and_stale_chart_reviews() {
    let (a, t, _) = demo_with_admin().await;
    let q = exam();
    for (k, bad) in [
        ("region", json!("upper_lip")),
        ("region", json!("left_buccal")),
        ("point", json!({"x":1,"y":2})),
        ("point", json!({"x":i64::MAX,"y":14})),
        ("scope", json!("region")),
        ("length", json!("1.22")),
        ("length", json!("-2")),
        ("width", json!("NaN")),
        ("angle", json!(360)),
        ("photo_id", json!(17)),
    ] {
        let mut v = q.clone();
        v["findings"][0][k] = bad;
        call(&a, &t, SIGN, v, 422).await;
    }
    let mut v = q.clone();
    v["findings"] = json!([]);
    v["reviewed"] = json!([]);
    call(&a, &t, SIGN, v.clone(), 422).await;
    v["reviewed"] = json!(["lower_lip"]);
    v["health_review_id"] = json!(334);
    call(&a, &t, SIGN, v.clone(), 409).await;
    v["health_review_id"] = Value::Null;
    v["medical_snapshot"] = json!({"old":true});
    call(&a, &t, SIGN, v.clone(), 409).await;
    v["medical_snapshot"] = Value::Null;
    let item = call(&a, &t, SIGN, v, 200).await;
    assert_eq!(item["reviewed"], json!(["lower_lip"]));
}
#[tokio::test]
async fn tissue_terms_and_photos_are_versioned_scoped_and_permission_checked() {
    let (a, t, _) = demo_with_admin().await;
    let u = demo_staff(&a, &t, "receptionist").await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    let catalog = json!({"name":"Example change","group":"appearance","description":"Fictional vocabulary","action":"save","request_id":"tissue-vocabulary-example","confirm":true});
    call(&a, &limited, TERMS, catalog.clone(), 403).await;
    let term = call(&a, &t, TERMS, catalog, 200).await;
    let mut q = exam();
    q["findings"][0]["term_id"] = term["id"].clone();
    call(&a, &u, SIGN, q.clone(), 403).await;
    let wrong = add(&a, &t, 4, false).await;
    q["photos"] = json!([{"document_id":wrong["document_id"],"revision":1}]);
    call(&a, &t, SIGN, q.clone(), 422).await;
    let local = add(&a, &t, 1, false).await;
    q["photos"] = json!([{"document_id":local["document_id"],"revision":2}]);
    call(&a, &t, SIGN, q.clone(), 409).await;
    q["photos"][0]["revision"] = json!(1);
    q["findings"][0]["photo_id"] = local["document_id"].clone();
    call(&a, &limited, SIGN, q.clone(), 403).await;
    let saved = call(&a, &t, SIGN, q.clone(), 200).await;
    assert_eq!(saved["findings"][0]["term"]["name"], "Example change");
    let archive = json!({"action":"archive","previous_id":term["id"],"reason":"Training list updated","request_id":"archive-tissue-term-example","confirm":true});
    call(&a, &t, TERMS, archive, 200).await;
    q["notes"] = json!("Corrected general review");
    call(&a, &t, SIGN, correct(&q, &saved), 200).await;
    q["service_date"] = date_at(-1);
    q["request_id"] = json!("later-tissue-exam-example");
    call(&a, &t, SIGN, q, 409).await;
    let outside = state(&a, &u).await;
    assert_eq!(outside["tissue_exams"], json!([]));
    assert!(!outside.to_string().contains("Fictional chart finding"));
}
