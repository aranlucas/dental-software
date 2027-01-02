use super::endo::{RECORD, exam, next, void};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) fn visit(e: &Value, n: i64) -> Value {
    let mut q = next(e, n);
    q.as_object_mut().unwrap().remove("assessment");
    q["action"] = json!("treatment");
    q["service_date"] = date_at(-2);
    q["stage"] = json!("treating");
    q["treatment"] = json!({"procedure":"Example clinical narrative","approach":"initial","isolation":"Recorded barrier",
   "anesthesia":"Anesthesia entry","irrigation":"Example irrigation","canals":[
       {"name":"MB1","status":"measured","reference":"Example cusp","working_length":"20.25","working_method":"Device A","length_file":"File A"},
       {"name":"DB","status":"located","pulp":"Observation"},
       {"name":"P","status":"deferred","notes":"Deferred by clinician"}]});
    q
}
fn fill(source: &Value, n: i64) -> Value {
    let mut v = visit(source, n);
    v["service_date"] = date_at(-1);
    v["stage"] = json!("monitor");
    let mut target = source["treatment"]["canals"][0].clone();
    target["previous_id"] = source["id"].clone();
    target["carried"] = json!(true);
    target["status"] = json!("filled");
    target["instrument"] = json!("Test rotary set");
    target["material"] = json!("Example filling");
    target["technique"] = json!("Example technique");
    target["sealer"] = json!("Demo sealer");
    target["fill_length"] = json!("20.1");
    v["treatment"]["canals"] = json!([target]);
    v
}
#[tokio::test]
async fn canal_visit_signs_only_changed_sites_and_keeps_source_amendments_visible() {
    let (a, t, _) = demo_with_admin().await;
    let exam = call(&a, &t, RECORD, exam(), 200).await;
    let first = call(&a, &t, RECORD, visit(&exam, 1), 200).await;
    let q = fill(&first, 2);
    let second = call(&a, &t, RECORD, q.clone(), 200).await;
    assert_eq!(second, call(&a, &t, RECORD, q, 200).await);
    assert_eq!(second["treatment"]["canals"][0]["previous_sequence"], 2);
    assert!(
        second["canal_summary"]
            .as_str()
            .unwrap()
            .contains("20.25 mm")
    );
    let rows = state(&a, &t).await;
    let canals = rows["endo_cases"][0]["canals"].as_array().unwrap();
    assert_eq!(canals.len(), 3);
    assert_eq!(canals[0]["event_id"], first["id"]);
    assert_eq!(canals[1]["event_id"], second["id"]);
    assert_eq!(canals[1]["source_corrected"], false);
    assert_eq!(canals[2]["status"], "deferred");
    call(&a, &t, RECORD, void(&exam, 3), 409).await;
    call(&a, &t, RECORD, void(&first, 3), 409).await;
    let mut correction = visit(&exam, 3);
    correction["supersedes_id"] = first["id"].clone();
    correction["reason"] = json!("Review previous measurements");
    correction["treatment"]["canals"][0]["name"] = json!("MB2");
    call(&a, &t, RECORD, correction.clone(), 409).await;
    correction["treatment"]["canals"][0]["name"] = json!("MB1");
    correction["treatment"]["canals"][0]["working_length"] = json!("20.50");
    let updated = call(&a, &t, RECORD, correction, 200).await;
    let st = state(&a, &t).await;
    assert_eq!(st["endo_cases"][0]["canals"][1]["source_corrected"], true);
    assert_eq!(st["endo_events"][2], second);
    let mut edit = fill(&first, 4);
    edit["supersedes_id"] = second["id"].clone();
    edit["reason"] = json!("Review at changed source");
    call(&a, &t, RECORD, edit.clone(), 409).await;
    edit["treatment"]["canals"][0]["previous_id"] = updated["id"].clone();
    call(&a, &t, RECORD, edit.clone(), 422).await;
    edit["treatment"]["canals"][0]["working_length"] = json!("20.50");
    let corrected = call(&a, &t, RECORD, edit, 200).await;
    let h = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=endo_events&q=sealer",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 2);
    assert!(
        h["events"][0]["record"]["canal_summary"]
            .as_str()
            .unwrap()
            .contains("20.50 mm")
    );
    assert_eq!(
        state(&a, &t).await["endo_cases"][0]["canals"][1]["source_corrected"],
        false
    );
    call(&a, &t, RECORD, void(&corrected, 5), 200).await;
    let st = state(&a, &t).await;
    assert_eq!(st["endo_cases"][0]["canals"][1]["event_id"], updated["id"]);
    assert_eq!(st["endo_cases"][0]["stage"], "treating");
    assert_eq!(st["ledger"], rows["ledger"]);
    assert_eq!(st["procedures"], rows["procedures"]);
}
#[tokio::test]
async fn canal_validation_distinguishes_blanks_negative_lengths_unknown_technique_and_untraced_updates()
 {
    let (a, t, _) = demo_with_admin().await;
    let e = call(&a, &t, RECORD, exam(), 200).await;
    let q = visit(&e, 1);
    for val in [
        "", "0.00", "-2", "20e0", "1.234", "0", " 12.50", "1000", "1.",
    ] {
        let mut v = q.clone();
        v["treatment"]["canals"][0]["working_length"] = json!(val);
        call(&a, &t, RECORD, v, 422).await;
    }
    for (path, value) in [
        ("/0/name", json!("#mb")),
        ("/1/name", json!("mb1")),
        ("/0/status", json!("prepared")),
        ("/0/status", json!("filled")),
        ("/0/reference", json!("")),
        ("/0/working_method", json!("")),
        ("/2/notes", json!("")),
    ] {
        let mut v = q.clone();
        *v["treatment"]["canals"].pointer_mut(path).unwrap() = value;
        call(&a, &t, RECORD, v, 422).await;
    }
    let first = call(&a, &t, RECORD, q, 200).await;
    call(&a, &t, RECORD, visit(&e, 2), 409).await;
    let mut f = fill(&first, 2);
    f["treatment"]["canals"][0]["previous_id"] = e["id"].clone();
    call(&a, &t, RECORD, f, 422).await;
    let mut second = fill(&first, 2);
    second["treatment"]["canals"][0]["sealer"] = json!("");
    call(&a, &t, RECORD, second, 422).await;
    let mut other = visit(&e, 2);
    other["treatment"]["canals"] = json!([]);
    call(&a, &t, RECORD, other.clone(), 422).await;
    other["treatment"]["no_canals_reason"] = json!("Access only");
    call(&a, &t, RECORD, other, 200).await;
    assert_eq!(
        state(&a, &t).await["endo_cases"][0]["canals"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}
#[tokio::test]
async fn canal_update_rejects_different_tooth_case_and_multiple_same_day_visit_snapshots() {
    let (a, t, _) = demo_with_admin().await;
    let e = call(&a, &t, RECORD, exam(), 200).await;
    let first = call(&a, &t, RECORD, visit(&e, 1), 200).await;
    let mut other = exam();
    other["tooth"] = json!("15");
    other["request_id"] = json!("new-endo-tooth-15");
    let e2 = call(&a, &t, RECORD, other, 200).await;
    let mut wrong = fill(&first, 1);
    wrong["case_id"] = e2["case_id"].clone();
    wrong["tooth"] = json!("15");
    wrong["request_id"] = json!("cross-endo-case-source");
    call(&a, &t, RECORD, wrong, 422).await;
    let mut v = fill(&first, 2);
    v["service_date"] = date_at(0);
    v["appointment_id"] = json!(2);
    call(&a, &t, RECORD, v, 200).await;
    let mut extra = visit(&e, 3);
    extra["service_date"] = date_at(0);
    extra["appointment_id"] = json!(2);
    extra["treatment"]["canals"] = json!([{"name":"MB2","status":"located"}]);
    call(&a, &t, RECORD, extra, 409).await;
    let mut visit_assessment = next(&e, 3);
    visit_assessment["service_date"] = date_at(0);
    visit_assessment["appointment_id"] = json!(2);
    call(&a, &t, RECORD, visit_assessment, 200).await;
}
#[tokio::test]
async fn canal_changes_propagate_through_reused_measurements_and_block_further_copying() {
    let (a, t, _) = demo_with_admin().await;
    let e = call(&a, &t, RECORD, exam(), 200).await;
    let first = call(&a, &t, RECORD, visit(&e, 1), 200).await;
    let second = call(&a, &t, RECORD, fill(&first, 2), 200).await;
    let source = |r: &Value, n| {
        let mut v = fill(&first, n);
        v["treatment"]["canals"][0]["previous_id"] = r["id"].clone();
        v
    };
    let third = call(&a, &t, RECORD, source(&second, 3), 200).await;
    let mut change = visit(&e, 4);
    change["treatment"]["canals"][0]["working_length"] = json!("19.75");
    change["supersedes_id"] = first["id"].clone();
    change["reason"] = json!("First revision");
    call(&a, &t, RECORD, change, 200).await;
    let st = state(&a, &t).await;
    let c = &st["endo_cases"][0]["canals"][1];
    assert_eq!(c["event_id"], third["id"]);
    assert_eq!(c["review_event_id"], second["id"]);
    let mut fresh = source(&third, 5);
    call(&a, &t, RECORD, fresh.clone(), 409).await;
    fresh["treatment"]["canals"][0]["carried"] = json!(false);
    fresh["treatment"]["canals"][0]["working_length"] = json!("21");
    call(&a, &t, RECORD, fresh, 200).await;
    assert_eq!(
        state(&a, &t).await["endo_cases"][0]["canals"][1]["source_corrected"],
        false
    );
}
