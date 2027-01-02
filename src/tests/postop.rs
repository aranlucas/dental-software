use super::implants::state;
use super::ortho::{call, date_at};
use super::surgery_time::{SIGN, at, retract};
use super::surgical_departure::{SIGN_OFF, decision};
use super::surgical_report::{FINAL, PREVIEW, departed, proposal, signature};
use super::*;
const LOG: &str = "/api/surgery/followup";
fn entry(d: &Value, owner: &Value, last: &Value, action: &str) -> Value {
    let mut v = json!({"patient_id":d["patient_id"],"identity":d["identity"],"case_id":d["case_id"],"departure_id":d["id"],"revision":5,"last_id":last["id"],"owner_id":owner,"at":at("11:00"),"action":action,"notes":"Fictional postoperative status","confirm":true,"request_id":format!("postoperative-{action}-{}",last["id"])});
    if action != "close" {
        v["priority"] = json!("priority");
        v["next_date"] = date_at(1);
        v["plan"] = json!("Review contact");
    }
    if matches!(action, "attempt" | "contact") {
        v["channel"] = json!("phone");
        v["verified"] = json!(true);
    }
    v
}
fn member<'a>(s: &'a Value, role: &str) -> &'a Value {
    &s["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["role"] == role)
        .unwrap()["id"]
}
#[tokio::test]
async fn postop_tracks_ownership_and_close_after_lock_without_changing_the_report() {
    let (a, t, _) = demo_with_admin().await;
    let (e, d) = departed(&a, &t).await;
    let u = demo_staff(&a, &t, "clinician").await;
    let s = state(&a, &t).await;
    let owner = member(&s, "clinician");
    let send = entry(&d, owner, &Value::Null, "assign");
    let first = call(&a, &t, LOG, send.clone(), 200).await;
    assert_eq!(first, call(&a, &t, LOG, send, 200).await);
    let plan = proposal(&e, 5);
    let p = call(&a, &u, PREVIEW, plan.clone(), 200).await;
    let report = call(&a, &u, FINAL, signature(&plan, &p), 200).await;
    let mut contact = entry(&d, owner, &first, "contact");
    call(&a, &u, LOG, contact.clone(), 409).await;
    contact["revision"] = json!(6);
    let got = call(&a, &u, LOG, contact, 200).await;
    let mut done = entry(&d, owner, &got, "close");
    done["revision"] = json!(6);
    let closed = call(&a, &u, LOG, done, 200).await;
    let mut later = entry(&d, owner, &closed, "attempt");
    later["revision"] = json!(6);
    call(&a, &u, LOG, later.clone(), 409).await;
    later["action"] = json!("reopen");
    later["channel"] = Value::Null;
    later["verified"] = Value::Null;
    call(&a, &u, LOG, later, 200).await;
    let current = state(&a, &t).await;
    assert_eq!(current["surgery_events"][5], report);
    assert_eq!(current["surgery_cases"][0]["revision"], 6);
    for k in [
        "appointments",
        "ledger",
        "procedures",
        "tasks",
        "communications",
    ] {
        assert_eq!(s[k], current[k]);
    }
    let h = call(
        &a,
        &u,
        "/api/patients/1/clinical-history/print?kind=surgery_followups&q=Fictional",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(h["total"], 4);
    assert!(!h.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn postop_rejects_stale_competing_closures_and_starts_fresh_after_disposition_correction() {
    let (a, t, _) = demo_with_admin().await;
    let (e, d) = departed(&a, &t).await;
    let s = state(&a, &t).await;
    let owner = member(&s, "admin");
    let mut start = entry(&d, owner, &Value::Null, "close");
    start["at"] = at("10:00");
    call(&a, &t, LOG, start, 422).await;
    let closed = call(&a, &t, LOG, entry(&d, owner, &Value::Null, "close"), 200).await;
    call(&a, &t, LOG, entry(&d, owner, &Value::Null, "review"), 409).await;
    let mut change = entry(&d, owner, &closed, "attempt");
    change["supersedes_id"] = closed["id"].clone();
    call(&a, &t, LOG, change.clone(), 422).await;
    change["reason"] = json!("Contact not completed");
    let amended = call(&a, &t, LOG, change, 200).await;
    call(&a, &t, SIGN, retract(&e, 5, &d), 200).await;
    let mut q = entry(&d, owner, &amended, "review");
    q["revision"] = json!(6);
    call(&a, &t, LOG, q.clone(), 409).await;
    let updated = call(
        &a,
        &t,
        SIGN_OFF,
        decision(&e, 6, &s["surgery_events"][3]),
        200,
    )
    .await;
    q["revision"] = json!(7);
    q["departure_id"] = updated["id"].clone();
    call(&a, &t, LOG, q.clone(), 409).await;
    q["last_id"] = Value::Null;
    call(&a, &t, LOG, q, 200).await;
    let now = state(&a, &t).await;
    assert_eq!(now["surgery_followups"][0], closed);
    assert_eq!(now["surgery_followups"][1], amended);
}
#[tokio::test]
async fn postop_private_contacts_require_active_clinical_owners_and_recorded_authority_at_the_time()
{
    let (a, t, _) = demo_with_admin().await;
    let (_, d) = departed(&a, &t).await;
    let u = demo_staff(&a, &t, "receptionist").await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    let s = state(&a, &t).await;
    let mut v = entry(&d, member(&s, "admin"), &Value::Null, "contact");
    call(&a, &u, LOG, v.clone(), 403).await;
    call(&a, &restricted, LOG, v.clone(), 403).await;
    for role in ["receptionist", "clinician"] {
        v["owner_id"] = member(&s, role).clone();
        call(&a, &t, LOG, v.clone(), 422).await;
    }
    v["owner_id"] = member(&s, "admin").clone();
    let guardian=call(&a,&t,"/api/people/contacts",json!({"patient_id":1,"name":"Jamie Chen","relative_id":4,"relationship":"Family","phone":"555-0114","permissions":["guardian","billing"],"starts_on":date_at(-1),"source":"Recorded","attest":true}),201).await;
    v["contact"] = json!({"id":guardian["id"],"revision":1,"permission":"guardian"});
    call(&a, &t, LOG, v.clone(), 409).await;
    v["at"] = json!(format!("{}T11:00", date_at(-1).as_str().unwrap()));
    v["contact"]["permission"] = json!("billing");
    call(&a, &t, LOG, v.clone(), 409).await;
    v["contact"]["permission"] = json!("guardian");
    let r = call(&a, &t, LOG, v, 200).await;
    assert_eq!(r["contact"]["name"], "Jamie Chen");
    assert!(r["contact"]["phone"].is_null());
    assert!(
        !state(&a, &u)
            .await
            .to_string()
            .contains("Fictional postoperative status")
    );
}
