use super::departures::seat;
use super::implants::state;
use super::instrument_visits::{FIX, PREVIEW, USE, correction, prepare, query};
use super::instruments::{REVIEW, outcome, release};
use super::ortho::{call, date_at};
use super::*;
const TRACE: &str = "/api/instruments/trace";
const RECORD: &str = "/api/instruments/trace/review";
const SIGN: &str = "/api/instruments/trace/status";
async fn view(a: &Router, t: &str) -> Value {
    call(a, t, TRACE, Value::Null, 200).await["loads"][0].clone()
}
fn header(trace: &Value) -> Value {
    json!({"load_id":trace["load_id"],"last_id":trace["last_id"],"decision_id":trace["decision_id"],"digest":trace["digest"],"note":"Private trace correspondence","request_id":format!("sign-off-trace-{:x}",rand::random::<u64>()),"confirm":true})
}
fn step(trace: &Value, codes: Value, outcome: &str) -> Value {
    let mut v = header(trace);
    v["codes"] = codes;
    v["outcome"] = json!(outcome);
    v
}
fn close(trace: &Value) -> Value {
    let mut v = header(trace);
    v["status"] = json!("closed");
    v
}
fn all(view: &Value) -> Value {
    json!(
        view["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| &r["code"])
            .collect::<Vec<_>>()
    )
}
pub(super) async fn account_unused(a: &Router, t: &str) {
    let tr = view(a, t).await;
    call(a, t, RECORD, step(&tr, all(&tr), "located"), 200).await;
    call(a, t, SIGN, close(&view(a, t).await), 200).await;
}
async fn used_hold(a: &Router, t: &str) -> (Value, Value, Value) {
    let (l, approved) = release(a, t).await;
    seat(a, t).await;
    let request = prepare(a, t, query(1, 2, json!(["PACK-B"]))).await;
    call(a, t, USE, request, 200).await;
    let row = state(a, t).await["instrument_pack_events"][0].clone();
    let hold = call(
        a,
        t,
        REVIEW,
        outcome(&l["id"], &approved["id"], "held"),
        200,
    )
    .await;
    (l, hold, row)
}
#[tokio::test]
async fn instrument_trace_closure_rechecks_all_packs_and_a_corrected_scan_reopens_a_closed_hold() {
    let (a, t, _) = demo_with_admin().await;
    let (l, hold, used) = used_hold(&a, &t).await;
    let first = view(&a, &t).await;
    assert_eq!(first["pending"], 3);
    assert_eq!(first["linked"], 1);
    assert_eq!(first["rows"][1]["appointment_id"], 2);
    assert_eq!(first["rows"][1]["patient_id"], 1);
    let release = outcome(&l["id"], &hold["id"], "released");
    call(&a, &t, REVIEW, release.clone(), 409).await;
    call(&a, &t, SIGN, close(&first), 409).await;
    let r = step(&first, json!(["PACK-B"]), "resolved");
    call(&a, &t, RECORD, step(&first, all(&first), "located"), 409).await;
    call(
        &a,
        &t,
        RECORD,
        step(&first, json!(["PACK-A", "PACK-A"]), "located"),
        422,
    )
    .await;
    call(
        &a,
        &t,
        RECORD,
        step(&first, json!(["PACK-A", l["packs"][2]["code"]]), "located"),
        200,
    )
    .await;
    call(&a, &t, RECORD, r, 409).await;
    let next = view(&a, &t).await;
    assert_eq!(next["pending"], 1);
    let final_step = step(&next, json!(["PACK-B"]), "resolved");
    let done = call(&a, &t, RECORD, final_step.clone(), 200).await;
    assert_eq!(done, call(&a, &t, RECORD, final_step, 200).await);
    let pre = view(&a, &t).await;
    call(&a, &t, REVIEW, release.clone(), 409).await;
    let sign = close(&pre);
    let approval = call(&a, &t, SIGN, sign.clone(), 200).await;
    assert_eq!(approval, call(&a, &t, SIGN, sign, 200).await);
    let signed = view(&a, &t).await;
    assert_eq!(signed["closed"], true);
    call(
        &a,
        &t,
        RECORD,
        step(&signed, json!(["PACK-B"]), "resolved"),
        409,
    )
    .await;
    call(&a, &t, FIX, correction(&used), 200).await;
    let recheck = view(&a, &t).await;
    assert_eq!(recheck["closed"], false);
    assert_eq!(recheck["linked"], 0);
    assert_eq!(recheck["pending"], 1);
    assert_eq!(recheck["rows"][1]["corrected"], true);
    assert_eq!(recheck["rows"][1]["patient_id"], Value::Null);
    assert_eq!(recheck["rows"][1]["current"], Value::Null);
    call(&a, &t, REVIEW, release.clone(), 409).await;
    call(
        &a,
        &t,
        RECORD,
        step(&recheck, json!(["PACK-B"]), "resolved"),
        409,
    )
    .await;
    call(
        &a,
        &t,
        RECORD,
        step(&recheck, json!(["PACK-B"]), "verified"),
        200,
    )
    .await;
    call(&a, &t, SIGN, close(&view(&a, &t).await), 200).await;
    call(&a, &t, REVIEW, release, 200).await;
    assert_eq!(view(&a, &t).await["incident"], false);
    let s = state(&a, &t).await;
    assert_eq!(s["instrument_trace_signoffs"].as_array().unwrap().len(), 2);
    assert_eq!(
        s["instrument_trace_signoffs"][0]["rows"][1]["link_id"],
        used["id"]
    );
}
#[tokio::test]
async fn instrument_trace_keeps_retired_codes_off_labels_and_visits_across_repeated_holds() {
    use super::instrument_labels::{LABELS, request};
    let (a, t, _) = demo_with_admin().await;
    let (l, release) = release(&a, &t).await;
    let hold = call(
        &a,
        &t,
        REVIEW,
        outcome(&l["id"], &release["id"], "held"),
        200,
    )
    .await;
    let tr = view(&a, &t).await;
    call(
        &a,
        &t,
        RECORD,
        step(&tr, json!(["PACK-A"]), "withdrawn"),
        200,
    )
    .await;
    let current = view(&a, &t).await;
    assert_eq!(current["rows"][0]["removed"], true);
    call(
        &a,
        &t,
        RECORD,
        step(&current, json!(["PACK-A"]), "located"),
        409,
    )
    .await;
    call(
        &a,
        &t,
        RECORD,
        step(
            &current,
            json!(["PACK-B", l["packs"][2]["code"]]),
            "located",
        ),
        200,
    )
    .await;
    let clear = view(&a, &t).await;
    call(&a, &t, SIGN, close(&clear), 200).await;
    let mut reopen = close(&view(&a, &t).await);
    reopen["status"] = json!("reopened");
    call(&a, &t, SIGN, reopen, 200).await;
    call(&a, &t, SIGN, close(&clear), 409).await;
    call(&a, &t, SIGN, close(&view(&a, &t).await), 200).await;
    let second = call(
        &a,
        &t,
        REVIEW,
        outcome(&l["id"], &hold["id"], "released"),
        200,
    )
    .await;
    call(&a, &t, LABELS, request(&l, &second), 409).await;
    seat(&a, &t).await;
    call(&a, &t, PREVIEW, query(1, 2, json!(["PACK-A"])), 409).await;
    call(&a, &t, PREVIEW, query(1, 2, json!(["PACK-B"])), 200).await;
    call(
        &a,
        &t,
        REVIEW,
        outcome(&l["id"], &second["id"], "failed"),
        200,
    )
    .await;
    let tr = view(&a, &t).await;
    assert_eq!(tr["pending"], 2);
    assert_eq!(tr["rows"][0]["removed"], true);
    assert!(tr["last_id"].is_null());
    assert!(tr["rows"][1]["current"].is_null());
}
#[tokio::test]
async fn instrument_trace_tasks_are_private_assigned_and_roles_are_enforced() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    used_hold(&a, &t).await;
    let tr = view(&a, &doc).await;
    let team = state(&a, &doc).await["team"].clone();
    let mut next = step(&tr, json!(["PACK-B"]), "callback");
    call(&a, &t, RECORD, next.clone(), 422).await;
    next["owner_id"] = team
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["role"] == "clinician")
        .unwrap()["id"]
        .clone();
    next["due_date"] = date_at(-1);
    call(&a, &t, RECORD, next.clone(), 422).await;
    next["due_date"] = date_at(2);
    call(&a, &doc, RECORD, next.clone(), 200).await;
    let work = view(&a, &doc).await;
    assert_eq!(work["rows"][1]["current"]["owner"]["id"], next["owner_id"]);
    assert_eq!(work["pending"], 3);
    call(&a, &doc, SIGN, close(&work), 403).await;
    for role in ["billing", "receptionist", "read_only"] {
        let other = demo_staff(&a, &t, role).await;
        let can_read = role == "read_only";
        call(
            &a,
            &other,
            TRACE,
            Value::Null,
            if can_read { 200 } else { 403 },
        )
        .await;
        call(&a, &other, RECORD, next.clone(), 403).await;
        call(&a, &other, SIGN, close(&work), 403).await;
        let s = state(&a, &other).await;
        assert_eq!(
            s["instrument_trace_reviews"].as_array().unwrap().len(),
            usize::from(can_read)
        );
    }
}
#[tokio::test]
async fn instrument_trace_cannot_assign_followup_to_staff_blocked_from_finishing_it() {
    for k in ["clinical", "supplies"] {
        let (a, t, _) = demo_with_admin().await;
        let doc = super::permissions::setup(&a, &t, "clinician", json!([k])).await;
        used_hold(&a, &t).await;
        let tr = view(&a, &doc).await;
        let team = state(&a, &t).await["team"].clone();
        let id = team
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["role"] == "clinician")
            .unwrap()["id"]
            .clone();
        let users = call(&a, &t, TRACE, Value::Null, 200).await;
        assert!(
            !users["reviewers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["id"] == id)
        );
        let mut body = step(&tr, json!(["PACK-B"]), "assigned");
        body["owner_id"] = id;
        body["due_date"] = date_at(1);
        call(&a, &t, RECORD, body, 422).await;
        call(
            &a,
            &doc,
            RECORD,
            step(&tr, json!(["PACK-B"]), "resolved"),
            403,
        )
        .await;
        assert_eq!(state(&a, &t).await["instrument_trace_reviews"], json!([]));
    }
}
