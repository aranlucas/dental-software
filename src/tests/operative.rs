use super::implants::state;
use super::ortho::call;
use super::surgery_time::{SIGN, at, begin, request, retract};
use super::*;
pub(super) const RECORD: &str = "/api/surgery/observation";
pub(super) fn reading(e: &Value, n: i64, t: &str) -> Value {
    let mut v = request(e, n, "observation", t);
    v["source"] = json!("Manual observation");
    v["readings"] = json!({"pulse":{"value":"071","unit":"bpm"},"systolic":{"value":"122","unit":"mmHg"},"diastolic":{"value":"81","unit":"mmHg"},
    "temperature":{"value":"98.60","unit":"°F"},"pain":{"value":"0","unit":"/10"},"etco2":{"value":"5.20","unit":"kPa"},"oxygen_flow":{"value":"2.50","unit":"L/min"},"fio2":{"value":"30","unit":"%"}});
    v["airway"] = json!("Example observation");
    v
}
#[tokio::test]
async fn operative_readings_are_timed_with_exact_units_and_correctable_without_changing_chart_baselines()
 {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    let u = demo_staff(&a, &t, "clinician").await;
    let v = reading(&e, 2, "09:10");
    let first = call(&a, &u, RECORD, v.clone(), 200).await;
    assert_eq!(call(&a, &u, RECORD, v, 200).await, first);
    assert_eq!(first["readings"]["pulse"]["value"], "071");
    assert_eq!(first["readings"]["temperature"]["value"], "98.60");
    assert_eq!(first["readings"]["temperature"]["metric_value"], 37.0);
    assert_eq!(first["readings"]["etco2"]["value"], "5.20");
    assert_eq!(first["readings"]["etco2"]["unit"], "kPa");
    assert_eq!(first["readings"]["etco2"]["metric_unit"], "mmHg");
    assert!((first["readings"]["etco2"]["metric_value"].as_f64().unwrap() - 39.003).abs() < 0.005);
    assert!(
        first["surgery_summary"]
            .as_str()
            .unwrap()
            .contains("2.50 L/min")
    );
    call(&a, &t, RECORD, reading(&e, 3, "09:10"), 409).await;
    let second = call(&a, &t, RECORD, reading(&e, 3, "09:11"), 200).await;
    let mut changed = reading(&e, 4, "09:11");
    changed["supersedes_id"] = first["id"].clone();
    changed["reason"] = json!("Original device log");
    changed["readings"]["pulse"]["value"] = json!("79");
    call(&a, &t, RECORD, changed.clone(), 409).await;
    changed["at"] = at("09:09");
    let corrected = call(&a, &t, RECORD, changed, 200).await;
    assert_eq!(corrected["supersedes_id"], first["id"]);
    assert_eq!(corrected["readings"]["pulse"]["value"], "79");
    call(&a, &u, SIGN, retract(&e, 5, &first), 409).await;
    call(&a, &t, SIGN, retract(&e, 5, &second), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["vital_signs"], json!([]));
    assert_eq!(s["surgery_events"][2], first);
    assert_eq!(s["surgery_cases"][0]["revision"], 6);
    let history = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=surgery_events&q=kPa",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(history["total"], 3);
    assert!(history.to_string().contains("Example observation"));
    assert!(!history.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn operative_readings_require_the_review_permissions_valid_pairs_units_and_scales() {
    let (a, t, _) = demo_with_admin().await;
    let e = super::surgery_time::evaluated(&a, &t).await;
    call(&a, &t, RECORD, reading(&e, 1, "09:01"), 409).await;
    super::surgery_time::add(&a, &t, &e, 1, "timeout", "09:00").await;
    let v = reading(&e, 2, "09:01");
    for role in ["read_only", "billing", "receptionist"] {
        let r = demo_staff(&a, &t, role).await;
        call(&a, &r, RECORD, v.clone(), 403).await;
    }
    let r = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &r, RECORD, v.clone(), 403).await;
    for bad in [
        json!({}),
        json!({"systolic":{"value":"102","unit":"mmHg"}}),
        json!({"glucose":{"value":"1","unit":"mg/dL"}}),
        json!({"etco2":{"value":"2","unit":"%"}}),
        json!({"pulse":{"value":"1e2","unit":"bpm"}}),
        json!({"oxygen":{"value":"110","unit":"%"}}),
        json!({"fio2":{"value":"0.001","unit":"%"}}),
        json!({"map":{"value":"78","unit":"mmHg","calculated":true}}),
    ] {
        let mut req = v.clone();
        req["readings"] = bad;
        call(&a, &t, RECORD, req, 422).await;
    }
    let mut bad = v.clone();
    bad["at"] = at("08:59");
    call(&a, &t, RECORD, bad, 409).await;
    let mut stale = v.clone();
    stale["revision"] = json!(1);
    call(&a, &t, RECORD, stale, 409).await;
    let mut wrong = v.clone();
    wrong["action"] = json!("timeout");
    call(&a, &t, RECORD, wrong, 422).await;
    let mut forged = v.clone();
    forged["batch_id"] = json!(77);
    call(&a, &t, RECORD, forged, 422).await;
    assert_eq!(
        state(&a, &t).await["surgery_events"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    call(&a, &t, RECORD, v, 200).await;
}
