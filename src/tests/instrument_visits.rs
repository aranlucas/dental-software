use super::departures::seat;
use super::implants::state;
use super::instrument_labels::{CHECK, LABELS, request as labels};
use super::instruments::{REVIEW, outcome, release};
use super::ortho::call;
use super::*;
pub(super) const PREVIEW: &str = "/api/instruments/preview";
pub(super) const USE: &str = "/api/instruments/use";
pub(super) const FIX: &str = "/api/instruments/correct";
pub(super) fn query(pid: i64, vid: i64, codes: Value) -> Value {
    json!({"patient_id":pid,"appointment_id":vid,"codes":codes,"used_at":Local::now().format("%Y-%m-%dT%H:%M").to_string()})
}
pub(super) async fn prepare(a: &Router, t: &str, q: Value) -> Value {
    let prev = call(a, t, PREVIEW, q.clone(), 200).await;
    json!({"query":q,"digest":prev["digest"],"note":"Administrative record","reassign":false,
     "request_id":format!("scan-visit-{}",prev["digest"].as_str().unwrap()),"confirm":true})
}
pub(super) fn correction(r: &Value) -> Value {
    json!({"patient_id":r["patient_id"],"event_id":r["id"],"code":r["code"],"reason":"Wrong selection","confirm":true,"request_id":format!("scan-correction-visit-{}",r["id"])})
}
#[tokio::test]
async fn instrument_visits_check_the_chart_attendance_and_roles_before_linking_and_prevent_reuse() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let (l, result) = release(&a, &t).await;
    let q = query(1, 2, json!(["pack-a", "pack-b"]));
    call(&a, &doc, PREVIEW, q.clone(), 409).await;
    seat(&a, &t).await;
    for (v, status) in [
        (query(4, 2, json!(["PACK-A"])), 422),
        (query(1, 2, json!(["PACK-B", "pack-b"])), 422),
        (query(1, 2, json!(["missing"])), 422),
        (query(1, 2, json!([])), 422),
    ] {
        call(&a, &doc, PREVIEW, v, status).await;
    }
    let sheet = call(&a, &t, LABELS, labels(&l, &result), 200).await;
    let request = prepare(&a, &doc, q.clone()).await;
    for role in ["billing", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, PREVIEW, q.clone(), 403).await;
        call(&a, &u, USE, request.clone(), 403).await;
    }
    let link = call(&a, &doc, USE, request.clone(), 200).await;
    assert_eq!(link, call(&a, &doc, USE, request, 200).await);
    call(&a, &t, CHECK, json!({"sheet_id":sheet["sheet_id"]}), 409).await;
    call(&a, &doc, PREVIEW, q, 409).await;
    let s = state(&a, &t).await;
    let events = s["instrument_pack_events"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1]["code"], "PACK-B");
    assert_eq!(events[1]["batch_id"], link["id"]);
    let visit = &s["appointments"][0];
    call(&a,&t,"/api/appointments/2/edit",json!({"expected_appointment":visit,"start":visit["start"],"end":visit["end"],"operatory":"Room 3"}),409).await;
    call(
        &a,
        &t,
        "/api/appointments/2/edit",
        json!({"expected_appointment":visit,"status":"completed"}),
        200,
    )
    .await;
    let history = call(
        &a,
        &t,
        "/api/patients/1/clinical-history?kind=instrument_pack_events&q=pack-a",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(history["total"], 1);
    assert_eq!(history["events"][0]["record"]["status"], "signed");
    let print = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=instrument_pack_events",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(print["total"], 2);
    assert!(!print.to_string().contains("Administrative record"));
    assert!(!print.to_string().contains("fingerprint"));
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn instrument_visits_review_again_after_an_intervening_hold_or_chart_change() {
    let (a, t, _) = demo_with_admin().await;
    let (load, event) = release(&a, &t).await;
    seat(&a, &t).await;
    let q = query(1, 2, json!(["PACK-A", "PACK-B"]));
    let first = prepare(&a, &t, q.clone()).await;
    let hold = call(
        &a,
        &t,
        REVIEW,
        outcome(&load["id"], &event["id"], "held"),
        200,
    )
    .await;
    call(&a, &t, USE, first.clone(), 409).await;
    super::instrument_trace::account_unused(&a, &t).await;
    call(
        &a,
        &t,
        REVIEW,
        outcome(&load["id"], &hold["id"], "released"),
        200,
    )
    .await;
    call(&a, &t, USE, first, 409).await;
    let changed = prepare(&a, &t, query(1, 2, json!(["PACK-A", "PACK-B"]))).await;
    super::cycles::edit(&a, &t, 1, json!({"name":"Revised patient"})).await;
    call(&a, &t, USE, changed, 409).await;
    assert_eq!(state(&a, &t).await["instrument_pack_events"], json!([]));
}
#[tokio::test]
async fn instrument_visits_corrections_retain_history_and_require_explicit_administrator_reassignment()
 {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    release(&a, &t).await;
    seat(&a, &t).await;
    let q = query(1, 2, json!(["PACK-A"]));
    call(&a, &doc, USE, prepare(&a, &doc, q).await, 200).await;
    let evt = state(&a, &t).await["instrument_pack_events"][0].clone();
    let mut wrong = correction(&evt);
    wrong["code"] = json!("PACK-B");
    call(&a, &doc, FIX, wrong, 409).await;
    let fix = call(&a, &doc, FIX, correction(&evt), 200).await;
    assert_eq!(fix, call(&a, &doc, FIX, correction(&evt), 200).await);
    call(
        &a,
        &t,
        "/api/appointments/5/attendance",
        json!({"action":"arrive","revision":0}),
        200,
    )
    .await;
    let target = query(4, 5, json!(["PACK-A"]));
    call(&a, &doc, PREVIEW, target.clone(), 403).await;
    let mut assignment = prepare(&a, &t, target).await;
    call(&a, &t, USE, assignment.clone(), 409).await;
    assignment["reassign"] = json!(true);
    call(&a, &t, USE, assignment, 200).await;
    let previous = call(
        &a,
        &t,
        "/api/patients/1/clinical-history?kind=instrument_pack_events",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(previous["total"], 2);
    assert_eq!(previous["events"][0]["record"]["status"], "retracted");
    assert_eq!(previous["events"][1]["record"]["status"], "superseded");
    let now = call(
        &a,
        &t,
        "/api/patients/4/clinical-history?kind=instrument_pack_events",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(now["total"], 1);
    assert!(now["events"][0]["record"]["prior_id"].is_null());
    let s = state(&a, &t).await;
    assert_eq!(s["instrument_pack_events"][2]["prior_id"], fix["id"]);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn instrument_visits_require_both_clinical_and_inventory_privileges() {
    for key in ["clinical", "supplies"] {
        let (a, t, _) = demo_with_admin().await;
        let doc = super::permissions::setup(&a, &t, "clinician", json!([key])).await;
        release(&a, &t).await;
        seat(&a, &t).await;
        let q = query(1, 2, json!(["PACK-B"]));
        let request = prepare(&a, &t, q).await;
        call(&a, &doc, USE, request, 403).await;
        assert_eq!(state(&a, &t).await["instrument_pack_actions"], json!([]));
    }
}
#[tokio::test]
async fn instrument_visits_another_clinician_cannot_consume_part_of_a_pending_review() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    release(&a, &t).await;
    seat(&a, &t).await;
    call(
        &a,
        &t,
        "/api/appointments/5/attendance",
        json!({"action":"arrive","revision":0}),
        200,
    )
    .await;
    let first = prepare(&a, &t, query(1, 2, json!(["PACK-A", "PACK-B"]))).await;
    let second = prepare(&a, &doc, query(4, 5, json!(["PACK-B"]))).await;
    call(&a, &doc, USE, second, 200).await;
    call(&a, &t, USE, first, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["instrument_pack_events"].as_array().unwrap().len(), 1);
    assert_eq!(s["instrument_pack_events"][0]["patient_id"], 4);
    assert_eq!(s["instrument_pack_actions"].as_array().unwrap().len(), 1);
    call(&a, &t, PREVIEW, query(1, 2, json!(["PACK-A"])), 200).await;
    call(
        &a,
        &t,
        "/api/appointments/5/attendance",
        json!({"action":"correct","revision":1,"times":{},"reason":"Clear check-in"}),
        409,
    )
    .await;
    assert_eq!(
        state(&a, &t).await["appointments"][1]["attendance_revision"],
        1
    );
}
#[tokio::test]
async fn instrument_visits_machine_and_appointment_offices_must_match() {
    let (a, t, _) = demo_with_admin().await;
    let site = call(
        &a,
        &t,
        "/api/office/sites",
        json!({"name":"West Annex","code":"WEST","active":true}),
        201,
    )
    .await;
    let mut body = super::instruments::setup(&a, &t).await;
    let mut unit = super::instruments::machine();
    unit["previous_id"] = body["device_id"].clone();
    unit["details"]["site_id"] = site["id"].clone();
    unit["request_id"] = json!("update-instrument-site");
    let v = call(&a, &t, super::instruments::DIRECTORY, unit, 200).await;
    body["device_id"] = v["id"].clone();
    let l = call(&a, &t, super::instruments::LOAD, body, 200).await;
    call(
        &a,
        &t,
        REVIEW,
        outcome(&l["id"], &Value::Null, "released"),
        200,
    )
    .await;
    seat(&a, &t).await;
    call(&a, &t, PREVIEW, query(1, 2, json!(["PACK-B"])), 409).await;
}
