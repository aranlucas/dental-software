use super::consult_packet::{plan, release};
use super::consults::{API, entry, progress, start};
use super::implants::state;
use super::ortho::{call, date_at};
use super::specialist::{ACT, ENTER, ISSUE, issue};
use super::uploads::{REVIEW, review};
use super::*;

async fn open(a: &Router, t: &str, packet: &Value, allow: bool, file: bool) -> String {
    let mut v = issue(packet);
    v["allow_reply"] = json!(allow);
    v["allow_file"] = json!(file);
    let granted = call(a, t, ISSUE, v, 200).await;
    let active = state(a, t).await;
    assert_eq!(active["specialist_access"][0]["allow_reply"], allow);
    assert_eq!(active["specialist_access"][0]["allow_file"], file);
    let (_, s) = request(
        a,
        "POST",
        ENTER,
        json!({"recipient":"Dr. Pine","pass":granted["pass"]}),
    )
    .await;
    s["token"].as_str().unwrap().to_owned()
}
fn reply() -> Value {
    json!({"action":"reply","author":"Fictional visiting specialist","message":"Outside letter for review","kind":"report","information":{"report_date":date_at(0)},
 "file":{"media_type":"application/pdf","content_base64":STANDARD.encode(b"%PDF-1.4\nReview copy\n%%EOF"),"title":"Outside report"},"confirm":true})
}
#[tokio::test]
async fn specialist_reply_is_one_use_and_requires_an_explicit_release_for_each_capability() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let packet = release(&a, &t, &plan(&r, json!([]))).await;
    let mut bad = issue(&packet);
    bad["allow_file"] = json!(true);
    call(&a, &t, ISSUE, bad, 422).await;
    for allow in [false, true] {
        let u = open(&a, &t, &packet, allow, false).await;
        call(
            &a,
            &u,
            ACT,
            json!({"action":"acknowledge","confirm":true}),
            200,
        )
        .await;
        call(&a, &u, ACT, reply(), 422).await;
        let mut q = reply();
        q["file"] = Value::Null;
        if allow {
            for (k, val) in [
                ("patient_id", json!(4)),
                ("confirm", json!(false)),
                ("information", json!({"report_date":date_at(1)})),
                ("information", json!({"booking":1})),
            ] {
                let mut v = q.clone();
                v[k] = val;
                call(&a, &u, ACT, v, 422).await;
            }
            let result = call(&a, &u, ACT, q.clone(), 200).await;
            assert_eq!(result, json!({"submitted":true}));
            call(&a, &u, ACT, q, 401).await;
        } else {
            call(&a, &u, ACT, q, 422).await;
            call(&a, &u, ACT, json!({"action":"exit"}), 200).await;
        }
    }
    let s = state(&a, &t).await;
    assert_eq!(s["specialist_replies"].as_array().unwrap().len(), 1);
    assert_eq!(s["patient_uploads"], json!([]));
    assert_eq!(s["referrals"][0], r);
    assert_eq!(s["referral_reviews"], json!([]));
    for role in ["billing", "receptionist"] {
        let staff = demo_staff(&a, &t, role).await;
        assert_eq!(state(&a, &staff).await["specialist_replies"], json!([]));
    }
}
#[tokio::test]
async fn specialist_reply_requires_file_review_and_clinical_signoff_before_closing() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let packet = release(&a, &t, &plan(&r, json!([]))).await;
    let u = open(&a, &t, &packet, true, true).await;
    call(&a, &u, ACT, reply(), 422).await;
    call(
        &a,
        &u,
        ACT,
        json!({"action":"acknowledge","confirm":true}),
        200,
    )
    .await;
    let mut malformed = reply();
    malformed["file"]["content_base64"] = json!("YWJj");
    call(&a, &u, ACT, malformed, 422).await;
    call(&a, &u, ACT, reply(), 200).await;
    let s = state(&a, &t).await;
    let reply = &s["specialist_replies"][0];
    let upload = &s["patient_uploads"][0];
    assert_eq!(upload["id"], reply["upload_id"]);
    assert_eq!(upload["recorded_by"]["role"], "specialist");
    assert_eq!(s["documents"], json!([]));
    progress(&a, &t, &r, 1, "closed", 409).await;
    let mut data = json!({"reply_id":reply["id"],"disposition":"report"});
    call(&a, &t, API, entry(&r, 1, "handle_reply", data.clone()), 409).await;
    let filed = call(&a, &t, REVIEW, review(upload, true), 200).await;
    data["upload_review_id"] = filed["id"].clone();
    data["document_revision"] = json!(1);
    let other = start(&a, &t, "outgoing").await;
    call(
        &a,
        &t,
        API,
        entry(&other, 1, "handle_reply", data.clone()),
        422,
    )
    .await;
    let logged = call(&a, &t, API, entry(&r, 1, "handle_reply", data.clone()), 200).await;
    assert_eq!(
        logged["detail"]["document"]["document_id"],
        filed["document_id"]
    );
    assert_eq!(logged["detail"]["summary"], reply["message"]);
    call(&a, &t, API, entry(&r, 2, "handle_reply", data), 409).await;
    progress(&a, &t, &r, 2, "closed", 409).await;
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            2,
            "review",
            json!({"report_id":logged["id"],"disposition":"no_action"}),
        ),
        200,
    )
    .await;
    progress(&a, &t, &r, 3, "closed", 200).await;
}
#[tokio::test]
async fn specialist_reply_an_outside_time_requires_staff_review_and_never_books_a_room() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let packet = release(&a, &t, &plan(&r, json!([]))).await;
    let u = open(&a, &t, &packet, true, false).await;
    call(
        &a,
        &u,
        ACT,
        json!({"action":"acknowledge","confirm":true}),
        200,
    )
    .await;
    let q = json!({"action":"reply","kind":"visit","author":"Coordinator","message":"Scheduled outside","information":{"visit_date":date_at(8),"provider":"Dr. Pine","location":"Fictional office"},"confirm":true});
    call(&a, &u, ACT, q, 200).await;
    let s = state(&a, &t).await;
    let reply = &s["specialist_replies"][0];
    let mut data = json!({"reply_id":reply["id"],"disposition":"report"});
    call(&a, &t, API, entry(&r, 1, "handle_reply", data.clone()), 422).await;
    data["disposition"] = json!("visit");
    call(&a, &t, API, entry(&r, 1, "handle_reply", data), 200).await;
    let after = state(&a, &t).await;
    assert_eq!(after["appointments"], s["appointments"]);
    assert_eq!(
        after["referrals"][0]["followup"]["visit"]["visit_date"],
        date_at(8)
    );
    assert_eq!(after["ledger"], json!([]));
}
#[tokio::test]
async fn specialist_reply_declines_can_be_acknowledged_without_changing_status() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let packet = release(&a, &t, &plan(&r, json!([]))).await;
    let u = open(&a, &t, &packet, true, false).await;
    call(
        &a,
        &u,
        ACT,
        json!({"action":"acknowledge","confirm":true}),
        200,
    )
    .await;
    call(&a,&u,ACT,json!({"action":"reply","kind":"decline","author":"Sample coordinator","message":"No availability","information":{},"confirm":true}),200).await;
    let s = state(&a, &t).await;
    let id = &s["specialist_replies"][0]["id"];
    for action in ["reply_read", "reply_declined"] {
        call(&a, &t, API, entry(&r, 1, action, json!({})), 422).await;
    }
    let result = call(
        &a,
        &t,
        API,
        entry(
            &r,
            1,
            "handle_reply",
            json!({"reply_id":id,"disposition":"read"}),
        ),
        200,
    )
    .await;
    assert_eq!(result["action"], "reply_read");
    assert_eq!(result["status"], r["status"]);
    progress(&a, &t, &r, 2, "closed", 200).await;
}
