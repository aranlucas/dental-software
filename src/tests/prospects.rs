use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const NEW: &str = "/api/prospects/new";
pub(super) const UPDATE: &str = "/api/prospects/update";
pub(super) const REVIEW: &str = "/api/prospects/review";
pub(super) const REGISTER: &str = "/api/prospects/register";
pub(super) fn inquiry() -> Value {
    json!({"received_on":date_at(-1),"channel":"phone","assignee_id":1,"next_on":date_at(0),"note":"Fictional callback only",
    "details":{"contact":{"name":"Morgan Example","dob":"1982-01-03","phone":"202-555-0138","email":"morgan@example.test","callback":"phone","permission":true},
    "interest":"First appointment","preference":"Tuesday afternoon"},"confirm":true,"request_id":"front-desk-inquiry-01"})
}
pub(super) fn edit(r: &Value, act: &str) -> Value {
    json!({"id":r["id"],"revision":r["revision"],"action":act,"assignee_id":1,"next_on":date_at(1),"note":"Fictional inquiry entry","confirm":true})
}
pub(super) async fn review(a: &Router, t: &str, r: &Value) -> Value {
    call(
        a,
        t,
        REVIEW,
        json!({"id":r["id"],"revision":r["revision"]}),
        200,
    )
    .await
}
pub(super) fn go(pre: &Value) -> Value {
    json!({"id":pre["id"],"revision":pre["revision"],"digest":pre["digest"],"new_status":"prospective",
    "note":"Reviewed identity and possible duplicates","assign_source":false,"confirm":true,"request_id":format!("finish-registration-{}",pre["id"])})
}
fn slot() -> Value {
    json!({"start":format!("{}T11:00",date_at(5).as_str().unwrap()),"provider":"Dr. Morgan","operatory":"Room 1","minutes":45,"reason":"New patient visit"})
}
#[tokio::test]
async fn prospects_prepare_callback_updates_and_recheck_permission_on_every_contact() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let mut q = inquiry();
    q["details"]["contact"]["permission"] = json!(false);
    call(&a, &desk, NEW, q, 422).await;
    let r = call(&a, &desk, NEW, inquiry(), 200).await;
    assert_eq!(r, call(&a, &desk, NEW, inquiry(), 200).await);
    let mut attempt = edit(&r, "attempted");
    attempt["method"] = json!("email");
    call(&a, &desk, UPDATE, attempt.clone(), 409).await;
    attempt["method"] = json!("phone");
    let contacted = call(&a, &desk, UPDATE, attempt.clone(), 200).await;
    call(&a, &t, UPDATE, attempt, 409).await;
    let stopped = call(&a, &desk, UPDATE, edit(&contacted, "opt_out"), 200).await;
    assert_eq!(stopped["details"]["contact"]["callback"], "none");
    let mut reply = edit(&stopped, "contacted");
    reply["method"] = json!("phone");
    call(&a, &desk, UPDATE, reply.clone(), 409).await;
    reply["method"] = json!("incoming_call");
    let inbound = call(&a, &desk, UPDATE, reply, 200).await;
    let mut close = edit(&inbound, "close");
    close["outcome"] = json!("resolved");
    close["next_on"] = Value::Null;
    let done = call(&a, &desk, UPDATE, close, 200).await;
    call(
        &a,
        &desk,
        REVIEW,
        json!({"id":r["id"],"revision":done["revision"]}),
        409,
    )
    .await;
    call(&a, &desk, UPDATE, edit(&done, "assign"), 409).await;
    let again = call(&a, &desk, UPDATE, edit(&done, "reopen"), 200).await;
    assert_eq!(again["status"], "new");
    assert_eq!(again["events"].as_array().unwrap().len(), 5);
    assert_eq!(again["details"]["contact"]["permission"], false);
    let s = state(&a, &t).await;
    assert_eq!(s["patients"].as_array().unwrap().len(), 4);
    assert_eq!(s["communications"], json!([]));
}
#[tokio::test]
async fn prospects_register_an_inquiry_with_source_and_appointment_in_one_operation() {
    let (a, t, _) = demo_with_admin().await;
    let doc = call(&a, &t, super::sources::DIR, super::sources::doctor(), 200).await;
    let mut q = inquiry();
    q["details"]["source_version_id"] = doc["id"].clone();
    let r = call(&a, &t, NEW, q, 200).await;
    let check = review(&a, &t, &r).await;
    assert_eq!(check["candidates"], json!([]));
    let mut post = go(&check);
    post["assign_source"] = json!(true);
    post["appointment"] = slot();
    let mut conflict = slot();
    conflict["patient_id"] = json!(4);
    conflict["end"] = json!(format!("{}T11:45", date_at(5).as_str().unwrap()));
    conflict.as_object_mut().unwrap().remove("minutes");
    call(&a, &t, "/api/appointments", conflict, 201).await;
    call(&a, &t, REGISTER, post.clone(), 409).await;
    let before = state(&a, &t).await;
    assert_eq!(before["patients"].as_array().unwrap().len(), 4);
    assert_eq!(before["patient_sources"], json!([]));
    assert_eq!(before["prospect_inquiries"][0], r);
    post["appointment"]["start"] = json!(format!("{}T13:00", date_at(5).as_str().unwrap()));
    let registered = call(&a, &t, REGISTER, post.clone(), 200).await;
    assert_eq!(registered, call(&a, &t, REGISTER, post, 200).await);
    let s = state(&a, &t).await;
    let p = &s["patients"][4];
    assert_eq!(p["id"], registered["patient_id"]);
    assert_eq!(p["status"], "prospective");
    assert_eq!(p["consent_text"], "unknown");
    assert!(!p.to_string().contains("callback"));
    assert_eq!(s["patient_sources"][0]["patient_id"], p["id"]);
    assert_eq!(s["patient_sources"][0]["source_id"], doc["id"]);
    assert_eq!(s["appointments"][5]["id"], registered["appointment_id"]);
    assert_eq!(s["appointments"][5]["patient_id"], p["id"]);
    assert_eq!(s["prospect_inquiries"][0]["status"], "registered");
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn prospects_matching_detects_concurrent_registration_and_keeps_existing_demographics() {
    let (a, t, _) = demo_with_admin().await;
    let r = call(&a, &t, NEW, inquiry(), 200).await;
    let old = review(&a, &t, &r).await;
    let p=call(&a,&t,"/api/patients",json!({"name":"Morgan Example","dob":"1982-01-03","phone":"206-555-0150","notes":"Do not copy","consent_text":"no"}),201).await;
    call(&a, &t, REGISTER, go(&old), 409).await;
    let next = review(&a, &t, &r).await;
    assert_eq!(
        next["candidates"][0]["reasons"],
        json!(["name", "birthdate"])
    );
    assert!(!next.to_string().contains("Do not copy"));
    let mut v = go(&next);
    call(&a, &t, REGISTER, v.clone(), 422).await;
    v["new_status"] = Value::Null;
    v["patient_id"] = json!(1);
    call(&a, &t, REGISTER, v.clone(), 422).await;
    v["patient_id"] = p["id"].clone();
    let existing = call(&a, &t, REGISTER, v, 200).await;
    assert_eq!(existing["created_chart"], false);
    assert_eq!(state(&a, &t).await["patients"][4], p);
}
#[tokio::test]
async fn prospects_shared_contacts_need_distinct_birthdate_and_permission_group_review() {
    let (a, t, _) = demo_with_admin().await;
    let mut q = inquiry();
    q["details"]["contact"]["phone"] = json!("+1 (202) 555-0110");
    let r = call(&a, &t, NEW, q, 200).await;
    let info = review(&a, &t, &r).await;
    assert_eq!(info["candidates"][0]["contact_only"], true);
    assert_eq!(
        info["candidates"][0]["reasons"],
        json!(["shared_phone", "different_birthdate"])
    );
    let mut q = go(&info);
    q["patient_id"] = json!(1);
    q["new_status"] = Value::Null;
    call(&a, &t, REGISTER, q, 409).await;
    let user = super::permissions::setup(&a, &t, "receptionist", json!(["new_patient"])).await;
    let mut separate = go(&info);
    separate["different_person"] = json!(true);
    call(&a, &user, REGISTER, separate.clone(), 403).await;
    call(&a, &t, REGISTER, separate, 200).await;
    for role in ["billing", "read_only", "clinician"] {
        let u = demo_staff(&a, &t, role).await;
        let shared = state(&a, &u).await;
        assert!(
            shared
                .get("prospect_inquiries")
                .is_none_or(|x| x == &json!([]))
        );
        assert!(!shared.to_string().contains("Fictional callback only"));
        for path in [NEW, UPDATE, REVIEW, REGISTER] {
            call(&a, &u, path, json!({}), 403).await;
        }
    }
}
#[tokio::test]
async fn prospects_booking_and_linking_obey_independent_rights_with_no_partial_charts() {
    for right in ["outreach", "patient", "book"] {
        let (a, t, _) = demo_with_admin().await;
        let r = call(&a, &t, NEW, inquiry(), 200).await;
        let limited = super::permissions::setup(&a, &t, "receptionist", json!([right])).await;
        let mut booked = go(&review(&a, &limited, &r).await);
        booked["appointment"] = slot();
        call(&a, &limited, REGISTER, booked, 403).await;
        let after = state(&a, &t).await;
        assert_eq!(after["patients"].as_array().unwrap().len(), 4);
        assert_eq!(after["appointments"].as_array().unwrap().len(), 4);
        assert_eq!(after["prospect_registrations"], json!([]));
        assert_eq!(after["prospect_inquiries"][0], r);
    }
}
