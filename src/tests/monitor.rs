use super::implants::state;
use super::ortho::{call, date_at};
use super::surgery_time::{SIGN, add, begin, retract};
use super::*;
const PREVIEW: &str = "/api/surgery/measurements/preview";
const IMPORT: &str = "/api/surgery/measurements/import";
fn query(e: &Value) -> Value {
    json!({"patient_id":1,"identity":e["identity"],"revision":2,"evaluation_id":e["id"],"case_id":e["case_id"],"source":"Unit 3","reference":"Case:2027/13","format":"time","day":date_at(-2),
 "columns":[{"column":"Time","key":"at"},{"column":"Pulse","key":"pulse","unit":"bpm"},{"column":"Patient","key":"name"},{"column":"Birth","key":"dob"},{"column":"Temp","key":"temperature","unit":"°F"}],
 "rows":[["09:20","77","Alex Rivera","1990-04-12","98.60"],["09:05","074","Alex Rivera","1990-04-12",""],["09:18","","Alex Rivera","1990-04-12","98.50"]]})
}
fn sign(q: &Value, preview: &Value) -> Value {
    json!({"query":q,"digest":preview["digest"],"confirm":true,"patient_match":true,"request_id":"monitor-import-case-1"})
}
#[tokio::test]
async fn monitor_import_binds_selected_values_and_units_creates_one_batch_and_preserves_each_source_row()
 {
    let (a, t, _) = demo_with_admin().await;
    let u = demo_staff(&a, &t, "clinician").await;
    let e = begin(&a, &t).await;
    let q = query(&e);
    let view = call(&a, &u, PREVIEW, q.clone(), 200).await;
    assert_eq!(view["first"], super::surgery_time::at("09:05"));
    assert!(
        view["rows"][0]["measurements"]
            .as_str()
            .unwrap()
            .contains("98.60 °F")
    );
    assert!(!view.to_string().contains("Alex Rivera"));
    let before = state(&a, &t).await;
    let req = sign(&q, &view);
    call(&a, &t, IMPORT, req.clone(), 409).await;
    for path in [
        "/query/rows/0/1",
        "/query/columns/4/unit",
        "/query/reference",
    ] {
        let mut changed = req.clone();
        *changed.pointer_mut(path).unwrap() =
            json!(if path.contains("unit") { "°C" } else { "80" });
        call(&a, &u, IMPORT, changed, 409).await;
    }
    let mut unsure = req.clone();
    unsure["patient_match"] = json!(false);
    call(&a, &u, IMPORT, unsure, 422).await;
    assert_eq!(
        state(&a, &t).await["surgery_events"],
        before["surgery_events"]
    );
    let receipt = call(&a, &u, IMPORT, req.clone(), 200).await;
    assert_eq!(call(&a, &u, IMPORT, req, 200).await, receipt);
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_measurement_imports"], json!([receipt]));
    assert_eq!(s["surgery_events"].as_array().unwrap().len(), 5);
    let first = &s["surgery_events"][2];
    assert_eq!(first["batch_id"], receipt["id"]);
    assert_eq!(first["import_row"], 1);
    assert_eq!(first["readings"]["temperature"]["value"], "98.60");
    assert_eq!(first["readings"]["temperature"]["metric_value"], 37.0);
    assert_eq!(first["recorded_by"]["role"], "clinician");
    assert_eq!(s["surgery_cases"][0]["revision"], 3);
    assert_eq!(s["vital_signs"], before["vital_signs"]);
    assert_eq!(s["ledger"], before["ledger"]);
    let mut duplicate = q.clone();
    duplicate["revision"] = json!(3);
    duplicate["reference"] = json!("CASE:2027/13");
    call(&a, &t, PREVIEW, duplicate.clone(), 409).await;
    duplicate["reference"] = json!("Another session");
    call(&a, &t, PREVIEW, duplicate, 409).await;
    call(&a, &u, SIGN, retract(&e, 3, first), 200).await;
    assert_eq!(state(&a, &t).await["surgery_events"][2], *first);
}
#[tokio::test]
async fn monitor_import_ignores_no_invalid_lines_and_requires_an_unambiguous_mapping_and_chart() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    let q = query(&e);
    for (path, bad, code) in [
        ("/rows/2/3", json!("1990-04-13"), 409),
        ("/rows/2/2", json!("Chris Doe"), 409),
        ("/rows/1/1", json!(""), 422),
        ("/rows/0/1", json!("7,1"), 422),
        ("/rows/1/1", json!(75), 422),
        ("/columns/1/unit", json!(""), 422),
        ("/columns/1/column", json!("temp"), 422),
        ("/columns/2/key", json!("at"), 422),
        ("/rows/2/0", json!("09:20"), 422),
        ("/rows/1/0", json!("09:00:30"), 422),
        ("/rows/1/0", json!("08:59"), 409),
        ("/rows/2", json!(["09:20"]), 422),
        ("/rows", json!(vec![q["rows"][0].clone(); 241]), 422),
    ] {
        let mut v = q.clone();
        *v.pointer_mut(path).unwrap() = bad;
        call(&a, &t, PREVIEW, v, code).await;
    }
    let mut dt = q.clone();
    dt["format"] = json!("datetime");
    dt["day"] = json!("");
    for row in dt["rows"].as_array_mut().unwrap() {
        row[0] = json!(format!(
            "{} {}",
            e["service_date"].as_str().unwrap(),
            row[0].as_str().unwrap()
        ));
    }
    let preview = call(&a, &t, PREVIEW, dt.clone(), 200).await;
    let request = sign(&dt, &preview);
    add(&a, &t, &e, 2, "note", "09:02").await;
    call(&a, &t, IMPORT, request, 409).await;
    assert_eq!(
        state(&a, &t).await["surgery_measurement_imports"],
        json!([])
    );
}
