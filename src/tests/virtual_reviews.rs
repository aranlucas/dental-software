use super::implants::state;
use super::ortho::{call, date_at};
use super::virtual_visits::{self as room, *};
use super::*;
use crate::virtual_visits::{EVENT, REVIEW};
const SIGN: &str = "/api/virtual/review";

fn sign(id: &Value, t: &str) -> Value {
    json!({"patient_id":1,"visit_id":id,"operation":"sign","outcome":"consulted","summary":"Plan an in-office evaluation.","note_id":null,"follow":false,"request_id":format!("virtual-review-{t}-request"),"confirm":true})
}
async fn picture(a: &Router, t: &str, db: &Db) -> Value {
    let v = super::arch_presentations::prepare(a, t, db).await;
    call(a, t, "/api/arch-model/file", v, 200).await
}
fn figure(id: &Value, item: &Value, op: &str) -> Value {
    let mut v = room::host(id, "figure");
    v["operation"] = json!(op);
    v["illustration_id"] = item["id"].clone();
    if op == "show" {
        v["confirm"] = json!(true);
        v["digest"] = item["document_digest"].clone();
    }
    v
}
#[tokio::test]
async fn virtual_reviews_visibility_ends_on_withdrawal_and_only_a_patient_matched_original_can_be_shown()
 {
    let (a, t, db) = demo_with_admin().await;
    let img = picture(&a, &t, &db).await;
    let (id, token) = connect(&a, &t).await;
    let preview = figure(&id, &img, "preview");
    let show = figure(&id, &img, "show");
    call(&a, &t, HOST, preview.clone(), 422).await;
    admit(&a, &t, &id).await;
    call(&a, &t, HOST, show.clone(), 422).await;
    let mut other = preview.clone();
    other["illustration_id"] = img["document_id"].clone();
    call(&a, &t, HOST, other, 422).await;
    let data = call(&a, &t, HOST, preview, 200).await;
    assert!(data["display"].is_null());
    let bytes = &data["image"]["bytes"];
    assert_eq!(
        sha256_bytes(&STANDARD.decode(bytes.as_str().unwrap()).unwrap()),
        img["document_digest"]
    );
    let mut altered = show.clone();
    altered["digest"] = json!("changed");
    call(&a, &t, HOST, altered, 422).await;
    let guest = |op: &str| json!({"action":"figure","operation":op});
    call(&a, &token, GUEST, guest("preview"), 422).await;
    call(&a, &token, GUEST, guest("show"), 422).await;
    let shared = call(&a, &t, HOST, show.clone(), 200).await;
    let receipt = shared["display"]["receipt"].clone();
    assert_eq!(receipt.as_str().unwrap().len(), 32);
    assert_eq!(shared["display"]["opened"], false);
    let public = call(&a, &token, GUEST, json!({"action":"poll"}), 200).await;
    assert_eq!(public["display"], json!({"receipt":receipt}));
    assert!(public.get("image").is_none());
    let mut open = guest("open");
    open["receipt"] = json!("wrong");
    call(&a, &token, GUEST, open.clone(), 422).await;
    open["receipt"] = receipt.clone();
    let shown = call(&a, &token, GUEST, open.clone(), 200).await;
    assert_eq!(shown["image"], json!({"receipt":receipt,"bytes":bytes}));
    for key in [
        "document_id",
        "illustration_id",
        "patient_id",
        "request_id",
        "document_digest",
        "note",
        "frame",
        "share_event",
    ] {
        assert!(shown.get(key).is_none());
    }
    call(&a, &token, GUEST, open.clone(), 200).await;
    let mut hide = room::host(&id, "figure");
    hide["receipt"] = receipt.clone();
    hide["operation"] = json!("hide");
    call(&a, &t, HOST, hide, 200).await;
    call(&a, &token, GUEST, open, 422).await;
    call(&a, &t, HOST, show, 422).await;
    let all = state(&a, &t).await;
    let events = all[EVENT].as_array().unwrap();
    assert_eq!(events.iter().filter(|r| r["event"] == "opened").count(), 1);
    assert!(
        !events
            .iter()
            .any(|r| r.to_string().contains(receipt.as_str().unwrap()))
    );
}
#[tokio::test]
async fn virtual_reviews_outcome_assignment_correction_and_replay_leave_visit_and_money_alone() {
    let (a, t, _) = demo_with_admin().await;
    let before = state(&a, &t).await;
    let (id, _) = connect(&a, &t).await;
    let mut v = sign(&id, "outcome");
    admit(&a, &t, &id).await;
    call(&a, &t, SIGN, v.clone(), 409).await;
    call(&a, &t, HOST, room::host(&id, "leave"), 200).await;
    v["outcome"] = json!("no_contact");
    call(&a, &t, SIGN, v.clone(), 422).await;
    v["outcome"] = json!("consulted");
    v["follow"] = json!(true);
    v["due"] = json!(date_at(2));
    v["instructions"] = json!("Call to check attendance.");
    v["owner_id"] = json!(-1);
    call(&a, &t, SIGN, v.clone(), 422).await;
    v["owner_id"] = before["team"][0]["id"].clone();
    let first = call(&a, &t, SIGN, v.clone(), 200).await;
    assert_eq!(first["review"]["follow_up"]["owner"]["id"], v["owner_id"]);
    assert_eq!(call(&a, &t, SIGN, v.clone(), 200).await, first);
    v["request_id"] = json!("virtual-review-different");
    call(&a, &t, SIGN, v.clone(), 409).await;
    v["operation"] = json!("correct");
    v["previous_id"] = first["id"].clone();
    v["reason"] = json!("Updated follow-up target");
    v["due"] = json!(date_at(3));
    let correction = call(&a, &t, SIGN, v, 200).await;
    let mut finish = json!({"patient_id":1,"visit_id":id,"operation":"complete","previous_id":first["id"],"reason":"Appointment arranged.","request_id":"virtual-review-task-closed","confirm":true});
    call(&a, &t, SIGN, finish.clone(), 409).await;
    finish["previous_id"] = correction["id"].clone();
    let completed = call(&a, &t, SIGN, finish, 200).await;
    assert_eq!(completed["review"], correction["review"]);
    let after = state(&a, &t).await;
    assert_eq!(after[REVIEW], json!([first, correction, completed]));
    for k in ["appointments", "procedures", "signed_notes", "ledger"] {
        assert_eq!(after[k], before[k]);
    }
}
#[tokio::test]
async fn virtual_reviews_permissions_and_consent_do_not_grant_chart_document_access() {
    let (a, t, db) = demo_with_admin().await;
    let img = picture(&a, &t, &db).await;
    let staff = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    let (id, token) = connect(&a, &staff).await;
    admit(&a, &staff, &id).await;
    for op in ["preview", "show"] {
        call(&a, &staff, HOST, figure(&id, &img, op), 403).await;
    }
    let patient = call(&a, &token, GUEST, json!({"action":"poll"}), 200).await;
    assert!(patient["display"].is_null());
    call(&a, &token, GUEST, json!({"action":"leave"}), 200).await;
    let signed = call(&a, &staff, SIGN, sign(&id, "with-clinical"), 200).await;
    assert_eq!(signed["recorded_by"]["role"], "clinician");
    for role in ["receptionist", "read_only", "billing"] {
        let member = demo_staff(&a, &t, role).await;
        call(&a, &member, SIGN, sign(&id, role), 403).await;
        let s = state(&a, &member).await;
        if role != "read_only" {
            assert!(s[REVIEW].as_array().is_none_or(|a| a.is_empty()));
        }
    }
}
#[tokio::test]
async fn virtual_reviews_expired_unadmitted_pass_cannot_imply_care_and_rejects_other_patient() {
    let (a, t, db) = demo_with_admin().await;
    let id = call(&a, &t, INVITE, start(&a, &t).await, 200).await["room"]["visit_id"].clone();
    db.lock()
        .unwrap()
        .execute("UPDATE temp.virtual_rooms SET expires=0", [])
        .unwrap();
    let mut v = sign(&id, "expired");
    call(&a, &t, SIGN, v.clone(), 422).await;
    v["outcome"] = json!("no_contact");
    v["patient_id"] = json!(4);
    call(&a, &t, SIGN, v.clone(), 422).await;
    v["patient_id"] = json!(1);
    v["confirm"] = json!(false);
    call(&a, &t, SIGN, v.clone(), 422).await;
    v["confirm"] = json!(true);
    let saved = call(&a, &t, SIGN, v, 200).await;
    assert_eq!(saved["source"]["admitted"], false);
    assert_eq!(saved["review"]["outcome"], "no_contact");
}
