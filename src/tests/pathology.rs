use super::implants::state;
use super::ortho::{call, date_at};
use super::surgery_time::{EDIT, SIGN, at, begin, request, retract};
use super::*;
pub(super) const ORDER: &str = "/api/pathology/order";
pub(super) const UPDATE: &str = "/api/pathology/update";
pub(super) async fn prepare(a: &Router, t: &str) -> (Value, Value) {
    let lab = call(
        a,
        t,
        "/api/laboratories",
        json!({"name":"Demo pathology","active":true}),
        201,
    )
    .await;
    let e = begin(a, t).await;
    let s = state(a, t).await;
    let visit = &s["appointments"][0];
    let owner = &s["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["role"] == "admin")
        .unwrap()["id"];
    let q = json!({"patient_id":1,"identity":e["identity"],"appointment_id":2,"visit":{"id":2,"start":visit["start"],"status":"completed","provider":visit["provider"],"operatory":visit["operatory"]},
 "surgery_id":e["case_id"],"surgery_revision":2,"reference":"oral-22","collected":at("09:20"),"items":[{"label":"A","site":"Fictional left site","tooth":"14","description":"First label"},{"label":"B","site":"Right side"}],
 "lab_id":lab["id"],"lab_name":lab["name"],"provider":"Dr. Morgan","request":"Fictional outside review","owner_id":owner,"priority":"routine","due_date":date_at(2),"request_id":"signed-pathology-order-A","confirm":true,"revision":0});
    (e, q)
}
pub(super) fn step(r: &Value, n: i64, action: &str, t: &str) -> Value {
    let data = match action {
        "send" => json!({"carrier":"Fictional courier","tracking":"DEL-122","due_date":date_at(5)}),
        "receive" => json!({"accession":"Lab-27","confirmed_by":"Lab staff","due_date":date_at(1)}),
        "issue" | "resolve" => json!({"due_date":date_at(0)}),
        _ => json!({}),
    };
    json!({"case_id":r["case_id"],"order_id":r["id"],"identity":r["identity"],"patient_id":r["patient_id"],"revision":n,"action":action,"data":data,"at":at(t),"notes":"Documented outside action","request_id":format!("order-request-{}-{action}-{n}",r["id"]),"confirm":true})
}
pub(super) async fn dispatch(a: &Router, t: &str, order: &Value) {
    call(a, t, UPDATE, step(order, 1, "send", "09:25"), 200).await;
    call(a, t, UPDATE, step(order, 2, "receive", "10:00"), 200).await;
}
#[tokio::test]
async fn pathology_preserves_identity_sites_handoffs_and_reservations_without_posting_charges() {
    let (a, t, _) = demo_with_admin().await;
    let (_, q) = prepare(&a, &t).await;
    let u = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    let order = call(&a, &u, ORDER, q.clone(), 200).await;
    assert_eq!(order, call(&a, &u, ORDER, q.clone(), 200).await);
    assert_eq!(order["reference"], "ORAL-22");
    assert_eq!(order["items"][0]["tooth"], "14");
    let mut duplicate = q.clone();
    duplicate["request_id"] = json!("second-registration-002");
    call(&a, &u, ORDER, duplicate.clone(), 409).await;
    call(&a, &u, UPDATE, step(&order, 1, "receive", "09:50"), 409).await;
    call(&a, &u, UPDATE, step(&order, 1, "send", "09:01"), 409).await;
    dispatch(&a, &u, &order).await;
    let s = state(&a, &u).await;
    assert_eq!(s["pathology_cases"][0]["accession"], "LAB-27");
    for k in [
        "appointments",
        "ledger",
        "lab_cases",
        "lab_slips",
        "surgery_events",
        "procedures",
    ] {
        assert_eq!(s[k], before[k]);
    }
    let undone = call(&a, &u, UPDATE, step(&order, 3, "undo", "10:40"), 200).await;
    assert_eq!(undone["supersedes_id"], s["pathology_events"][2]["id"]);
    let s = state(&a, &t).await;
    assert_eq!(s["pathology_cases"][0]["stage"], "sent");
    assert_eq!(s["pathology_cases"][0]["due_date"], date_at(5));
    duplicate["reference"] = json!("oral-29");
    let second = call(&a, &t, ORDER, duplicate, 200).await;
    call(&a, &t, UPDATE, step(&second, 1, "send", "09:30"), 200).await;
    call(&a, &t, UPDATE, step(&second, 2, "receive", "09:50"), 409).await;
    call(&a, &t, UPDATE, step(&order, 4, "receive", "09:50"), 200).await;
    let h = call(
        &a,
        &u,
        "/api/patients/1/clinical-history/print?kind=pathology_events&q=LAB-27",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 2);
    assert!(!h.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn pathology_guards_the_attended_visit_and_procedure_window_until_cancellation() {
    let (a, t, _) = demo_with_admin().await;
    let (e, q) = prepare(&a, &t).await;
    let r = call(&a, &t, ORDER, q, 200).await;
    let s = state(&a, &t).await;
    let timeout = &s["surgery_events"][1];
    call(&a, &t, SIGN, retract(&e, 2, timeout), 409).await;
    let mut shift = request(&e, 2, "timeout", "09:32");
    shift["supersedes_id"] = timeout["id"].clone();
    shift["reason"] = json!("New review time");
    call(&a, &t, SIGN, shift, 409).await;
    let changed =
        json!({"expected_appointment":s["appointments"][0],"start":at("11:30"),"end":at("12:00")});
    call(&a, &t, EDIT, changed, 409).await;
    call(&a, &t, UPDATE, step(&r, 1, "issue", "09:28"), 200).await;
    call(&a, &t, UPDATE, step(&r, 2, "send", "09:33"), 409).await;
    call(&a, &t, UPDATE, step(&r, 2, "resolve", "09:23"), 409).await;
    call(&a, &t, UPDATE, step(&r, 2, "resolve", "09:44"), 200).await;
    call(&a, &t, UPDATE, step(&r, 3, "cancel", "09:50"), 200).await;
    call(&a, &t, UPDATE, step(&r, 4, "send", "09:55"), 409).await;
    call(&a, &t, SIGN, retract(&e, 2, timeout), 200).await;
}
#[tokio::test]
async fn pathology_enforces_staff_access_source_versions_and_label_uniqueness() {
    let (a, t, _) = demo_with_admin().await;
    let (_, q) = prepare(&a, &t).await;
    let u = demo_staff(&a, &t, "receptionist").await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &u, ORDER, q.clone(), 403).await;
    call(&a, &restricted, ORDER, q.clone(), 403).await;
    for (k, v, status) in [
        ("collected", at("08:55"), 409),
        ("lab_name", json!("Changed"), 409),
        ("surgery_revision", json!(1), 409),
        (
            "items",
            json!([{"label":"a","site":"Right"},{"label":"A","site":"Left"}]),
            422,
        ),
        ("patient_id", json!(4), 409),
    ] {
        let mut bad = q.clone();
        bad[k] = v;
        call(&a, &t, ORDER, bad, status).await;
    }
    let original = call(&a, &t, ORDER, q.clone(), 200).await;
    let mut revise = q;
    revise["revision"] = json!(1);
    revise["case_id"] = original["case_id"].clone();
    revise["request_id"] = json!("revise-original-reference");
    revise["reason"] = json!("Researched local record");
    revise["reference"] = json!("ORAL-30");
    let revision = call(&a, &t, ORDER, revise.clone(), 200).await;
    assert_eq!(revision["supersedes_id"], original["id"]);
    call(&a, &t, UPDATE, step(&original, 2, "send", "09:30"), 409).await;
    call(&a, &t, UPDATE, step(&revision, 2, "send", "09:30"), 200).await;
    let s = state(&a, &u).await;
    assert_eq!(s["pathology_cases"], json!([]));
    assert_eq!(s["pathology_events"], json!([]));
    assert!(!s.to_string().contains("Fictional outside review"));
}
#[tokio::test]
async fn pathology_rechecks_printable_fields_at_output_and_excludes_private_tracking() {
    let (a, t, _) = demo_with_admin().await;
    let (_, mut q) = prepare(&a, &t).await;
    q["surgery_id"] = Value::Null;
    q["surgery_revision"] = Value::Null;
    let r = call(&a, &t, ORDER, q, 200).await;
    let endpoint = format!("/api/pathology/requisition/{}", r["case_id"]);
    let private = demo_staff(&a, &t, "billing").await;
    call(&a, &private, &endpoint, Value::Null, 403).await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let printed = call(&a, &doc, &endpoint, Value::Null, 200).await;
    assert_eq!(printed["identity"], r["identity"]);
    assert_eq!(printed["items"], r["items"]);
    for key in [
        "owner",
        "notes",
        "fingerprint",
        "priority",
        "surgery",
        "due_date",
        "request_id",
    ] {
        assert!(printed.get(key).is_none());
    }
    call(&a, &t, UPDATE, step(&r, 1, "issue", "09:30"), 200).await;
    call(&a, &doc, &endpoint, Value::Null, 409).await;
    call(&a, &t, UPDATE, step(&r, 2, "resolve", "09:40"), 200).await;
    let second = call(&a, &doc, &endpoint, Value::Null, 200).await;
    assert_ne!(printed["revision"], second["revision"]);
    assert!(!second.to_string().contains("outside action"));
    call(&a, &t, UPDATE, step(&r, 3, "send", "09:41"), 200).await;
    call(&a, &doc, &endpoint, Value::Null, 409).await;
}
