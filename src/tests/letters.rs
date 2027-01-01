use super::implants::state;
use super::ortho::call;
use super::*;
pub(super) const PUBLISH: &str = "/api/letters/templates";
pub(super) const PRINT: &str = "/api/letters/check";
pub(super) const PREPARE: &str = "/api/letters/prepare";
pub(super) const PREVIEW: &str = "/api/letters/preview";
pub(super) const RELEASE: &str = "/api/letters/action";
pub(super) fn template() -> Value {
    json!({"name":"Schedule reminder","subject":"Welcome, {name}","body":"Dear {greeting},\nYour appointment is {appointment_date} at {appointment_time}.\nThank you,\n{staff}","purpose":"appointment","active":true,"confirm":true,"request_id":"letter-template-v1-demo"})
}
pub(super) fn query(t: &Value, ids: Value) -> Value {
    json!({"draft":{"template_id":t["id"],"subject":t["subject"],"body":t["body"],"purpose":t["purpose"],"method":"mail"},"patient_ids":ids})
}
pub(super) async fn change(a: &Router, t: &str, pid: i64, v: Value) {
    let (code, v) = authenticated_request(a, t, "PUT", &format!("/api/patients/{pid}"), v).await;
    assert_eq!(code, 200, "{v}");
}
pub(super) async fn proposal(a: &Router, t: &str, q: &Value) -> Value {
    let r = call(a, t, PREVIEW, q.clone(), 200).await;
    let selected = r["ready"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| json!({"patient_id":row["patient_id"],"digest":row["digest"]}))
        .collect::<Vec<_>>();
    json!({"query":q,"selected":selected,"confirm":true,"request_id":"batch-review-demo-id"})
}
pub(super) fn done(ids: Value) -> Value {
    json!({"letter_ids":ids,"confirm":true,"action":"delivered","note":"Outside handoff","request_id":"handed-to-patient-review"})
}
pub(super) async fn copies(a: &Router, t: &str) -> Value {
    let c = state(a, t).await;
    json!(
        c["patient_letters"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].clone())
            .collect::<Vec<_>>()
    )
}
#[tokio::test]
async fn letters_block_stale_versions_unknown_tags_and_duplicate_editions() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let mut v = template();
    call(&a, &desk, PUBLISH, v.clone(), 403).await;
    for (k, x) in [
        ("name", json!("")),
        ("body", json!("unknown {secret}")),
        ("subject", json!("open {name")),
        ("body", json!("oops }")),
        ("active", json!(false)),
        ("purpose", json!("marketing")),
        ("confirm", json!(false)),
    ] {
        let mut wrong = v.clone();
        wrong[k] = x;
        call(&a, &t, PUBLISH, wrong, 422).await;
    }
    let first = call(&a, &t, PUBLISH, v.clone(), 200).await;
    assert_eq!(call(&a, &t, PUBLISH, v.clone(), 200).await, first);
    v["request_id"] = json!("letter-template-v2-demo");
    call(&a, &t, PUBLISH, v.clone(), 409).await;
    v["previous_id"] = first["id"].clone();
    v["subject"] = json!("Different text");
    let second = call(&a, &t, PUBLISH, v.clone(), 200).await;
    assert_eq!(second["version"], 2);
    v["request_id"] = json!("letter-template-v3-demo");
    v["active"] = json!(false);
    call(&a, &t, PUBLISH, v.clone(), 409).await;
    call(&a, &desk, PREVIEW, query(&first, json!([1])), 409).await;
    v["previous_id"] = second["id"].clone();
    let archived = call(&a, &t, PUBLISH, v.clone(), 200).await;
    call(&a, &t, PREVIEW, query(&second, json!([1])), 409).await;
    v["active"] = json!(true);
    v["previous_id"] = archived["id"].clone();
    v["request_id"] = json!("letter-template-restore");
    assert_eq!(call(&a, &t, PUBLISH, v, 200).await["version"], 4);
}
#[tokio::test]
async fn letters_prepare_only_reviewed_charts_preserve_literal_fields_and_stop_duplicate_saves() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let source = call(&a, &t, PUBLISH, template(), 200).await;
    change(&a,&t,1,json!({"address":"100 Demo Street","city":"Beaverton","preferred_name":"{practice} <Alex>"})).await;
    change(&a, &t, 4, json!({"address":"420 Example Street"})).await;
    let mut q = query(&source, json!([1, 4, 7]));
    q["draft"]["subject"] = json!("Edited · {name}");
    let preview = call(&a, &desk, PREVIEW, q.clone(), 200).await;
    assert_eq!(preview["ready"].as_array().unwrap().len(), 2);
    assert_eq!(
        preview["ready"][0]["lines"],
        json!(["100 Demo Street", "Beaverton"])
    );
    assert!(
        preview["ready"][0]["body"]
            .as_str()
            .unwrap()
            .contains("Dear {practice} <Alex>,")
    );
    assert!(
        preview["ready"][0]["body"]
            .as_str()
            .unwrap()
            .contains("09:00")
    );
    assert_eq!(preview["template"]["edited"], true);
    assert_eq!(preview["blocked"].as_array().unwrap().len(), 1);
    assert_eq!(preview["blocked"][0]["patient_id"], 7);
    assert!(!preview.to_string().contains("penicillin"));
    let v = proposal(&a, &desk, &q).await;
    let mut bad = v.clone();
    bad["selected"][1]["digest"] = json!("tampered");
    call(&a, &desk, PREPARE, bad, 409).await;
    assert_eq!(copies(&a, &desk).await, json!([]));
    change(&a, &t, 4, json!({"address":"421 Other Street"})).await;
    call(&a, &desk, PREPARE, v, 409).await;
    let new = proposal(&a, &desk, &q).await;
    let batch = call(&a, &desk, PREPARE, new.clone(), 200).await;
    assert_eq!(batch["count"], 2);
    assert_eq!(call(&a, &desk, PREPARE, new.clone(), 200).await, batch);
    let mut again = new;
    again["request_id"] = json!("another-attempt-duplicate");
    call(&a, &desk, PREPARE, again, 409).await;
    let ids = copies(&a, &t).await;
    assert_eq!(ids.as_array().unwrap().len(), 2);
    assert_eq!(state(&a, &t).await["communications"], json!([]));
    let reviewed = call(&a, &desk, PRINT, json!({"letter_ids":ids}), 200).await;
    assert_eq!(reviewed["copies"][1]["address"], "421 Other Street");
    let delivery = done(ids.clone());
    let recorded = call(&a, &desk, RELEASE, delivery.clone(), 200).await;
    assert_eq!(call(&a, &desk, RELEASE, delivery, 200).await, recorded);
    call(&a, &desk, PRINT, json!({"letter_ids":ids}), 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after["communications"].as_array().unwrap().len(), 2);
    assert_eq!(after["letter_actions"][0]["action"], "delivered");
    assert_eq!(after["ledger"], json!([]));
}
#[tokio::test]
async fn letters_recheck_delivery_after_preference_change_and_keep_withdrawn_original() {
    let (a, t, _) = demo_with_admin().await;
    let b = demo_staff(&a, &t, "billing").await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let mut q = query(&template(), json!([1]));
    q["draft"]["method"] = json!("hand");
    let approved = proposal(&a, &b, &q).await;
    call(&a, &reader, PREPARE, approved.clone(), 403).await;
    call(&a, &b, PREPARE, approved, 200).await;
    let ids = copies(&a, &b).await;
    let v = json!({"letter_ids":ids});
    call(&a, &reader, PRINT, v.clone(), 200).await;
    call(&a,&t,"/api/reminders/settings",json!({"patient_id":1,"blocked_channels":["letter"],"blocked_events":[],"pause_through":"","confirm":true,"note":"Patient declined letters"}),200).await;
    call(&a, &b, PRINT, v, 409).await;
    let mut act = done(ids.clone());
    call(&a, &reader, RELEASE, act.clone(), 403).await;
    call(&a, &b, RELEASE, act.clone(), 409).await;
    act["action"] = json!("void");
    call(&a, &b, RELEASE, act, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["communications"], json!([]));
    assert_eq!(s["letter_actions"][0]["action"], "void");
    assert_eq!(
        s["patient_letters"][0]["copy"]["subject"],
        "Welcome, Alex Rivera"
    );
}
#[tokio::test]
async fn letters_require_an_eligible_person_and_available_fields_and_detect_changed_visit_before_delivery()
 {
    let (a, t, _) = demo_with_admin().await;
    let mut q = query(&template(), json!([1]));
    q["draft"]["method"] = json!("hand");
    for ids in [json!([]), json!([1, 4]), json!([4, 4])] {
        let mut x = q.clone();
        x["patient_ids"] = ids;
        call(&a, &t, PREVIEW, x, 422).await;
    }
    for text in [
        "Hello {practice}",
        "Hello {first_name}",
        "Hello {recall_date}",
    ] {
        let mut x = q.clone();
        x["draft"]["body"] = json!(text);
        let r = call(&a, &t, PREVIEW, x, 200).await;
        assert_eq!(r["ready"], json!([]));
        assert_eq!(r["blocked"][0]["patient_id"], 1);
    }
    call(&a, &t, PREPARE, proposal(&a, &t, &q).await, 200).await;
    let ids = copies(&a, &t).await;
    let visit = state(&a, &t).await["appointments"][0].clone();
    call(
        &a,
        &t,
        "/api/appointments/2/edit",
        json!({"expected_appointment":visit,"status":"cancelled"}),
        200,
    )
    .await;
    call(&a, &t, RELEASE, done(ids), 409).await;
    assert_eq!(state(&a, &t).await["communications"], json!([]));
}
