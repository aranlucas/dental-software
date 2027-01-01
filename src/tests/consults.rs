use super::implants::state;
use super::ortho::{call, date_at};
use super::sharing::add;
use super::*;

pub(super) const API: &str = "/api/consults/record";
pub(super) async fn start(a: &Router, t: &str, direction: &str) -> Value {
    call(a,t,"/api/care/referrals",json!({"patient_id":1,"direction":direction,"contact":"Dr. Pine","specialty":"Demo specialty","tooth":"12","reason":"Review existing notes","due_date":date_at(1)}),201).await
}
pub(super) fn entry(r: &Value, n: i64, action: &str, d: Value) -> Value {
    json!({"patient_id":1,"referral_id":r["id"],"revision":n,"action":action,"due_date":date_at(5),"detail":d,"note":"Signed clinical note","request_id":format!("consult-followup-{}-{n}-{action}",r["id"]),"confirm":true})
}
pub(super) async fn progress(a: &Router, t: &str, r: &Value, n: i64, status: &str, code: u16) {
    call(a,t,&format!("/api/care/referrals/{}/progress",r["id"]),json!({"patient_id":1,"revision":n,"due_date":date_at(12),"status":status,"note":"Test referral progress"}),code).await;
}
fn link(a: &Value) -> Value {
    json!({"appointment_id":a["id"],"start":a["start"],"end":a["end"],"status":a["status"],"provider":a["provider"],"operatory":a["operatory"]})
}
pub(super) fn report(d: &Value) -> Value {
    json!({"author":"Dr. North","summary":"Fictional service reviewed","report_date":date_at(0),"document":if d.is_null(){Value::Null}else{json!({"document_id":d["document_id"],"revision":d["revision"]})}})
}
#[tokio::test]
async fn consults_separate_clinical_assignments_and_protect_every_write() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    let x = entry(&r, 1, "assign", json!({"owner_id":1,"priority":"urgent"}));
    call(&a, &limited, API, x.clone(), 403).await;
    let receipt = call(&a, &t, API, x.clone(), 200).await;
    assert_eq!(receipt, call(&a, &t, API, x.clone(), 200).await);
    assert_eq!(receipt["detail"]["owner"]["name"], "Admin");
    let mut collision = x.clone();
    collision["note"] = json!("Changed");
    call(&a, &t, API, collision, 409).await;
    for role in ["receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, API, x.clone(), 403).await;
        let s = state(&a, &u).await;
        for k in ["referrals", "referral_reviews"] {
            assert_eq!(
                s[k].as_array().unwrap().len(),
                usize::from(role == "read_only")
            );
        }
    }
    let s = state(&a, &t).await;
    let id = &s["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["role"] == "billing")
        .unwrap()["id"];
    call(
        &a,
        &t,
        API,
        entry(&r, 2, "assign", json!({"owner_id":id,"priority":"normal"})),
        422,
    )
    .await;
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            2,
            "outside",
            json!({"visit_date":date_at(15),"provider":"Dr. Pine","location":"Second suite"}),
        ),
        200,
    )
    .await;
    call(
        &a,
        &t,
        API,
        entry(&r, 3, "link", link(&s["appointments"][0])),
        422,
    )
    .await;
    let after = state(&a, &t).await;
    assert_eq!(
        after["referrals"][0]["followup"]["visit"]["visit_date"],
        date_at(15)
    );
    assert_eq!(after["appointments"], s["appointments"]);
    assert_eq!(after["ledger"], s["ledger"]);
}

#[tokio::test]
async fn consults_link_current_same_patient_appointments_and_keep_original_decisions() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "incoming").await;
    call(&a, &t, API, entry(&r, 1, "decline", json!({})), 200).await;
    progress(&a, &t, &r, 2, "contacted", 409).await;
    call(&a, &t, API, entry(&r, 2, "accept", json!({})), 409).await;
    call(&a, &t, API, entry(&r, 2, "reopen", json!({})), 200).await;
    call(&a, &t, API, entry(&r, 3, "accept", json!({})), 200).await;
    call(&a, &t, API, entry(&r, 4, "decline", json!({})), 409).await;
    let s = state(&a, &t).await;
    call(
        &a,
        &t,
        API,
        entry(&r, 4, "link", link(&s["appointments"][1])),
        422,
    )
    .await;
    let v = link(&s["appointments"][0]);
    let mut wrong = v.clone();
    wrong["start"] = json!("2024-01-01T08:30");
    call(&a, &t, API, entry(&r, 4, "link", wrong), 409).await;
    call(&a, &t, API, entry(&r, 4, "link", v.clone()), 200).await;
    let unlinked = call(&a, &t, API, entry(&r, 5, "unlink", json!({})), 200).await;
    assert_eq!(unlinked["detail"], v);
    let s = state(&a, &t).await;
    let card = &s["referrals"][0];
    assert!(card["followup"]["visit"].is_null());
    assert_eq!(card["followup"]["decision"], "accepted");
    assert_eq!(s["referral_reviews"][0]["status"], "declined");
    assert_eq!(s["appointments"][0]["status"], "scheduled");
}
#[tokio::test]
async fn consults_do_not_close_over_unreviewed_reports_or_approve_changed_evidence() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let file = add(&a, &t, 1, true).await;
    call(
        &a,
        &t,
        API,
        entry(&r, 1, "report", report(&add(&a, &t, 4, true).await)),
        422,
    )
    .await;
    let mut future = report(&file);
    future["report_date"] = date_at(1);
    call(&a, &t, API, entry(&r, 1, "report", future), 422).await;
    let log = call(&a, &t, API, entry(&r, 1, "report", report(&file)), 200).await;
    let id = log["id"].as_i64().unwrap();
    let d = file["document_id"].as_i64().unwrap();
    progress(&a, &t, &r, 2, "closed", 409).await;
    assert_eq!(
        authenticated_request(
            &a,
            &t,
            "PUT",
            &format!("/api/documents/{d}/metadata"),
            json!({"revision":1,"note":"Corrected"})
        )
        .await
        .0,
        200
    );
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            2,
            "review",
            json!({"report_id":id,"disposition":"no_action"}),
        ),
        409,
    )
    .await;
    call(
        &a,
        &t,
        API,
        entry(&r, 2, "withdraw", json!({"report_id":id})),
        200,
    )
    .await;
    let new = call(
        &a,
        &t,
        API,
        entry(
            &r,
            3,
            "report",
            report(&json!({"document_id":d,"revision":2})),
        ),
        200,
    )
    .await;
    let j = new["id"].as_i64().unwrap();
    progress(&a, &t, &r, 4, "cancelled", 409).await;
    let other = start(&a, &t, "incoming").await;
    let data = json!({"report_id":j,"disposition":"follow_up"});
    call(&a, &t, API, entry(&other, 1, "review", data.clone()), 422).await;
    let signed = call(&a, &t, API, entry(&r, 4, "review", data.clone()), 200).await;
    call(&a, &t, API, entry(&r, 5, "review", data), 409).await;
    progress(&a, &t, &r, 5, "closed", 200).await;
    let s = state(&a, &t).await;
    let reports = &s["referrals"][0]["followup"]["reports"];
    assert!(reports[0]["withdrawal_id"].is_i64());
    assert_eq!(reports[1]["review_id"], signed["id"]);
    assert_eq!(
        s["referral_reviews"][0]["detail"]["document"]["revision"],
        1
    );
    assert_eq!(
        s["referral_reviews"][2]["detail"]["document"]["revision"],
        2
    );
    assert_eq!(s["referrals"][0]["events"].as_array().unwrap().len(), 5);
}
