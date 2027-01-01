use super::ortho::{call, date_at};
use super::portal::{act, enter};
use super::*;
const T: &str = "/api/aftercare/templates";
const S: &str = "/api/aftercare/sign";
const I: &str = "/api/portal/issue";
fn template() -> Value {
    json!({"active":true,"title":"After your visit","language":"English","body":"Template · staff version","codes":["demo-exam"],"request_id":"handout-template-001","confirm":true})
}
fn letter() -> Value {
    json!({"patient_id":1,"patient_name":"Alex Rivera","procedure_ids":[3],"prompt_ids":[],"service_date":date_at(0),"title":"About your visit","language":"English","body":"A fictional handout.\nThank you for visiting.","request_id":"signed-aftercare-001","confirm":true})
}
fn path(s: &Value) -> String {
    format!("/api/aftercare/letters/{}", s["id"])
}
fn copy(s: &Value) -> String {
    format!("/api/aftercare/copy/{}", s["id"])
}
fn event(action: &str, revision: u64) -> Value {
    json!({"action":action,"revision":revision,"patient_id":1,"confirm":true,"note":"Confidential staff comment"})
}
fn issue(s: &Value) -> Value {
    json!({"patient_id":1,"show_balance":false,"form_ids":[],"instruction_ids":[s["id"]]})
}
async fn state(a: &Router, t: &str) -> Value {
    call(a, t, "/api/state", Value::Null, 200).await
}
async fn complete(a: &Router, t: &str) {
    call(a, t, "/api/procedures/3/complete", json!({}), 200).await;
}
pub(super) async fn signed(a: &Router, t: &str) -> Value {
    complete(a, t).await;
    call(a, t, S, letter(), 200).await
}
#[tokio::test]
async fn aftercare_review_is_queued_once_and_only_closes_when_signed_or_dismissed() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let x = call(&a, &clinician, T, template(), 200).await;
    assert_eq!(x["codes"], json!(["DEMO-EXAM"]));
    assert_eq!(call(&a, &clinician, T, template(), 200).await, x);
    let mut other = template();
    other["language"] = json!("Español");
    other["request_id"] = json!("handout-template-002");
    call(&a, &clinician, T, other, 200).await;
    complete(&a, &clinician).await;
    complete(&a, &clinician).await;
    let st = state(&a, &t).await;
    assert_eq!(st["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(st["aftercare_prompts"].as_array().unwrap().len(), 2);
    assert_eq!(st["aftercare_letters"], json!([]));
    let mut input = letter();
    input["template_id"] = x["id"].clone();
    input["prompt_ids"] = json!([st["aftercare_prompts"][1]["id"]]);
    call(&a, &clinician, S, input.clone(), 409).await;
    input["prompt_ids"] = json!([st["aftercare_prompts"][0]["id"]]);
    let r = call(&a, &clinician, S, input.clone(), 200).await;
    assert_eq!(r["recorded_by"]["role"], "clinician");
    assert_eq!(call(&a, &clinician, S, input.clone(), 200).await, r);
    input["request_id"] = json!("signed-aftercare-002");
    call(&a, &clinician, S, input, 409).await;
    let to_dismiss = format!(
        "/api/aftercare/dismiss/{}",
        st["aftercare_prompts"][1]["id"]
    );
    let detail =
        json!({"patient_id":1,"note":"Requested another language","confirm":true,"revision":1});
    call(&a, &clinician, &to_dismiss, detail.clone(), 200).await;
    call(&a, &clinician, &to_dismiss, detail, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after["ledger"], st["ledger"]);
    assert_eq!(after["procedures"], st["procedures"]);
    assert_eq!(after["aftercare_prompts"][0]["letter_id"], r["id"]);
    assert_eq!(after["aftercare_prompts"][1]["status"], "dismissed");
}
#[tokio::test]
async fn aftercare_template_revisions_are_preserved_and_old_versions_cannot_sign() {
    let (a, t, _) = demo_with_admin().await;
    let x = call(&a, &t, T, template(), 200).await;
    let mut v = template();
    v["request_id"] = json!("handout-template-002");
    call(&a, &t, T, v.clone(), 409).await;
    v["root_id"] = x["id"].clone();
    v["prior_id"] = x["id"].clone();
    v["body"] = json!("Revised");
    v["active"] = json!(false);
    let y = call(&a, &t, T, v.clone(), 200).await;
    assert_eq!(y["version"], 2);
    v["request_id"] = json!("handout-template-003");
    v["active"] = json!(true);
    call(&a, &t, T, v.clone(), 409).await;
    complete(&a, &t).await;
    let mut input = letter();
    for ver in [&x, &y] {
        input["template_id"] = ver["id"].clone();
        call(&a, &t, S, input.clone(), 409).await;
    }
    let st = state(&a, &t).await;
    assert_eq!(st["aftercare_templates"][0], x);
    assert_eq!(st["aftercare_prompts"], json!([]));
    v["prior_id"] = y["id"].clone();
    let z = call(&a, &t, T, v, 200).await;
    input["template_id"] = z["id"].clone();
    call(&a, &t, S, input, 200).await;
}
#[tokio::test]
async fn aftercare_requires_same_day_completed_procedures_and_matching_patient() {
    let (a, t, _) = demo_with_admin().await;
    call(&a, &t, S, letter(), 422).await;
    complete(&a, &t).await;
    call(&a, &t, "/api/procedures/6/complete", json!({}), 200).await;
    for (k, value, code) in [
        ("procedure_ids", json!([3, 6]), 422),
        ("procedure_ids", json!([3, 3]), 422),
        ("procedure_ids", json!([]), 422),
        ("service_date", date_at(-1), 422),
        ("patient_name", json!("Jamie Chen"), 409),
        ("follow_up", date_at(-1), 422),
        ("confirm", json!(false), 422),
        ("patient_id", json!(4), 409),
        ("recorded_by", json!("Me"), 422),
    ] {
        let mut v = letter();
        v[k] = value;
        call(&a, &t, S, v, code).await;
    }
    let r = call(&a, &t, S, letter(), 200).await;
    let mut reuse = letter();
    reuse["body"] = json!("Different");
    call(&a, &t, S, reuse, 409).await;
    let events = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=aftercare_letters&q=fictional",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(events["total"], 1);
    assert_eq!(events["events"][0]["record"]["body"], r["body"]);
    assert!(!events.to_string().contains("fingerprint"));
}
#[tokio::test]
async fn aftercare_private_pass_acknowledgment_is_scoped_and_corrected_copies_require_fresh_release()
 {
    let (a, t, _) = demo_with_admin().await;
    let r = signed(&a, &t).await;
    let mut v = letter();
    v["request_id"] = json!("signed-aftercare-002");
    v["body"] = json!("Separate handout");
    let second = call(&a, &t, S, v.clone(), 200).await;
    call(&a, &t, &path(&r), event("handed", 1), 200).await;
    let mut pass = issue(&r);
    pass["patient_id"] = json!(4);
    call(&a, &t, I, pass, 422).await;
    let p = call(&a, &t, I, issue(&r), 200).await;
    let (token, view) = enter(&a, json!({"pass":p["pass"]})).await;
    assert_eq!(view["instructions"].as_array().unwrap().len(), 1);
    assert_eq!(view["instructions"][0]["body"], r["body"]);
    for fragment in [
        "Separate handout",
        "procedure_ids",
        "events",
        "Confidential staff",
        "follow_up",
        "revision",
        "fingerprint",
        "request_id",
    ] {
        assert!(
            !view["instructions"].to_string().contains(fragment),
            "{fragment}"
        );
    }
    let mut ack = json!({"action":"acknowledge-instructions","id":second["id"],"received":true});
    act(&a, &token, ack.clone(), 409).await;
    ack["id"] = r["id"].clone();
    for _ in 0..2 {
        assert!(
            act(&a, &token, ack.clone(), 200).await["instructions"][0]["acknowledged_at"]
                .is_string()
        )
    }
    let st = state(&a, &t).await;
    assert_eq!(st["aftercare_letters"][0]["revision"], 3);
    assert_eq!(
        st["aftercare_letters"][0]["events"][1]["recorded_by"]["role"],
        "patient_portal"
    );
    v["previous_id"] = r["id"].clone();
    v["previous_revision"] = json!(2);
    v["body"] = json!("Corrected text");
    v["request_id"] = json!("signed-aftercare-003");
    v["reason"] = json!("Revised staff direction");
    call(&a, &t, S, v.clone(), 409).await;
    v["previous_revision"] = json!(3);
    let updated = call(&a, &t, S, v, 200).await;
    let refreshed = act(&a, &token, json!({"action":"refresh"}), 200).await;
    assert_eq!(refreshed["instructions"], json!([]));
    act(&a, &token, ack, 409).await;
    call(&a, &t, I, issue(&r), 409).await;
    let p2 = call(&a, &t, I, issue(&updated), 200).await;
    let (_, view2) = enter(&a, json!({"pass":p2["pass"]})).await;
    assert_eq!(view2["instructions"][0]["body"], "Corrected text");
    let st = state(&a, &t).await;
    assert_eq!(st["aftercare_letters"][0]["body"], r["body"]);
    assert_eq!(st["aftercare_letters"][0]["status"], "superseded");
}
#[tokio::test]
async fn aftercare_copy_followup_and_withdrawal_validate_actor_and_revision() {
    let (a, t, _) = demo_with_admin().await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &limited, T, template(), 403).await;
    call(&a, &t, T, template(), 200).await;
    complete(&a, &limited).await;
    call(&a, &limited, S, letter(), 403).await;
    let mut v = letter();
    v["follow_up"] = date_at(2);
    let r = call(&a, &t, S, v, 200).await;
    let input = json!({"patient_id":1,"revision":1});
    for role in ["receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, S, letter(), 403).await;
        call(&a, &u, &copy(&r), input.clone(), 403).await;
        call(&a, &u, I, issue(&r), 403).await;
        if role != "read_only" {
            assert!(
                !state(&a, &u)
                    .await
                    .to_string()
                    .contains("A fictional handout")
            )
        }
    }
    call(&a, &limited, I, issue(&r), 403).await;
    call(&a, &limited, &copy(&r), input.clone(), 403).await;
    let handout = call(&a, &t, &copy(&r), input.clone(), 200).await;
    assert!(handout["follow_up"].is_null());
    call(&a, &t, &path(&r), event("followed", 1), 200).await;
    call(&a, &t, &path(&r), event("followed", 2), 409).await;
    call(&a, &t, &copy(&r), input, 409).await;
    call(&a, &t, &path(&r), event("withdrawn", 2), 200).await;
    call(&a, &t, &copy(&r), json!({"patient_id":1,"revision":3}), 409).await;
    call(&a, &t, I, issue(&r), 409).await;
}
