use super::implants::state;
use super::incoming::{CLASSIFY, decision, grant, item, pass, register, request_form};
use super::ortho::{call, date_at};
use super::uploads::{REVIEW, review};
use super::welcome::ACT;
use super::*;
fn file(n: i32) -> Value {
    json!({"title":format!("Fictional consult {n}"),"taken_on":date_at(-10),"media_type":"application/pdf","content_base64":STANDARD.encode(format!("%PDF-1.7\nExample content {n}\n%%EOF"))})
}
fn form(files: Value) -> Value {
    let mut q = request_form();
    q["referral"]["files"] = files;
    q
}
async fn pending(db: &Db, n: i64) {
    let (_, report) = crate::recovery::snapshot(db, true)
        .await
        .unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(report["pending_uploads"], n);
}
#[tokio::test]
async fn inbound_files_are_staged_verified_and_forwarded_only_to_the_registered_chart() {
    let (a, t, db) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    let u = grant(&a, &desk, true).await;
    let body = form(json!([file(1), file(2)]));
    assert_eq!(call(&a, &u, ACT, body, 200).await, json!({"received":true}));
    pending(&db, 2).await;
    let staff = state(&a, &desk).await;
    assert!(!staff.to_string().contains("Fictional consult"));
    assert_eq!(staff["patient_uploads"], json!([]));
    let registration = register(&a, &desk).await;
    let r = item(&a, &t).await;
    let files = &r["files"];
    assert_eq!(files.as_array().unwrap().len(), 2);
    assert!(!r.to_string().contains("content_base64"));
    let mut q = decision(&r);
    q["include"] = json!([files[1]["id"]]);
    call(&a, &t, CLASSIFY, q.clone(), 422).await;
    q["confirm_files"] = json!(true);
    call(&a, &limited, CLASSIFY, q.clone(), 403).await;
    let mut bad = q.clone();
    bad["include"] = json!([files[1]["id"], 54737]);
    call(&a, &t, CLASSIFY, bad, 422).await;
    assert_eq!(state(&a, &t).await["referrals"], json!([]));
    pending(&db, 2).await;
    let received = call(&a, &t, CLASSIFY, q.clone(), 200).await;
    assert_eq!(call(&a, &t, CLASSIFY, q, 200).await, received);
    assert_eq!(received["files"][0]["outcome"], "discarded");
    let s = state(&a, &t).await;
    let u = &s["patient_uploads"][0];
    assert_eq!(u["patient_id"], registration["patient_id"]);
    assert_eq!(u["intake"]["referral_id"], received["referral_id"]);
    assert_eq!(u["digest"], files[1]["digest"]);
    assert_eq!(s["documents"], json!([]));
    pending(&db, 1).await;
    let close = json!({"patient_id":u["patient_id"],"revision":1,"due_date":date_at(7),"status":"closed","note":"Reviewed separately"});
    let path = format!("/api/care/referrals/{}/progress", received["referral_id"]);
    call(&a, &t, &path, close.clone(), 409).await;
    call(&a, &t, REVIEW, review(u, true), 200).await;
    pending(&db, 0).await;
    call(&a, &t, &path, close, 200).await;
}
#[tokio::test]
async fn inbound_files_roll_back_duplicates_invalid_metadata_and_attempts_on_unreleased_passes() {
    let (a, t, db) = demo_with_admin().await;
    let u = pass(&a, &t).await;
    call(&a, &u, ACT, form(json!([file(1)])), 422).await;
    let u = grant(&a, &t, true).await;
    for (k, v) in [
        ("content_base64", json!("broken")),
        ("taken_on", date_at(1)),
        ("patient_id", json!(7)),
    ] {
        let mut bad = file(2);
        bad[k] = v;
        call(&a, &u, ACT, form(json!([file(1), bad])), 422).await;
    }
    call(&a, &u, ACT, form(json!([file(1), file(1)])), 422).await;
    call(
        &a,
        &u,
        ACT,
        form(json!([
            file(1),
            file(2),
            file(3),
            file(4),
            file(5),
            file(6)
        ])),
        422,
    )
    .await;
    let mut big = file(1);
    big["content_base64"] =
        json!(STANDARD.encode([b"%PDF-1.4".as_slice(), &vec![b' '; 5242850], b"%%EOF"].concat()));
    call(&a, &u, ACT, form(json!([big, file(2)])), 422).await;
    pending(&db, 0).await;
    assert_eq!(state(&a, &t).await["prospect_inquiries"], json!([]));
    call(&a, &u, ACT, form(json!([file(3)])), 200).await;
    let r = item(&a, &t).await;
    let q = json!({"form_id":r["form"]["id"],"digest":r["digest"],"outcome":"dismiss","confirm_files":true,"note":"Wrong office","request_id":"decline-referral-00001","confirm":true});
    call(&a, &t, CLASSIFY, q, 200).await;
    pending(&db, 0).await;
    assert_eq!(state(&a, &t).await["patient_uploads"], json!([]));
}
#[tokio::test]
async fn inbound_files_detect_inconsistent_original_bytes_before_review_or_backup() {
    let (a, t, db) = demo_with_admin().await;
    let u = grant(&a, &t, true).await;
    call(&a, &u, ACT, form(json!([file(3)])), 200).await;
    register(&a, &t).await;
    let r = item(&a, &t).await;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE staged_uploads SET content=?",
            [b"%PDF-1.7\nEdited\n%%EOF".as_slice()],
        )
        .unwrap();
    assert!(crate::recovery::snapshot(&db, true).await.is_err());
    let mut q = decision(&r);
    q["confirm_files"] = json!(true);
    call(&a, &t, CLASSIFY, q, 409).await;
    assert_eq!(state(&a, &t).await["referrals"], json!([]));
}
