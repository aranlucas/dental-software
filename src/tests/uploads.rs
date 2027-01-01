use super::implants::state;
use super::letters::change;
use super::ortho::call;
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::*;
pub(super) const REVIEW: &str = "/api/uploads/review";
const PREVIEW: &str = "/api/uploads/open";
const CONTENT: &[u8] = b"%PDF-1.7\nFictional upload\n%%EOF\n";
pub(super) fn pass(pid: i64) -> Value {
    json!({"patient_id":pid,"form_ids":[],"show_balance":false,"allow_uploads":true})
}
pub(super) fn file() -> Value {
    json!({"action":"upload_file","title":"My referral","media_type":"application/pdf","content_base64":STANDARD.encode(CONTENT),
 "request_id":"kiosk-file-01-request","kind":"referral","comment":"From my other office","confirm":true})
}
fn req(u: &Value) -> Value {
    json!({"patient_id":u["patient_id"],"upload_id":u["id"],"digest":u["digest"]})
}
pub(super) fn review(u: &Value, yes: bool) -> Value {
    let mut q = req(u);
    q["confirm"] = json!(true);
    q["request_id"] = json!(format!("upload-review-{}-{}", u["id"], yes));
    if yes {
        q["decision"] = json!("filed");
        q["document"] = json!({"name":"Incoming letter","category":"Referrals","note":"Private review notes","reviewed":true});
    } else {
        q["decision"] = json!("declined");
        q["reason"] = json!("Duplicate submission");
    }
    q
}
async fn preview(a: &Router, t: &str, v: &Value) -> axum::response::Response {
    a.clone()
        .oneshot(
            Request::post(PREVIEW)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::from(v.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}
async fn uploads(a: &Router, t: &str) -> Vec<Value> {
    state(a, t).await["patient_uploads"]
        .as_array()
        .unwrap()
        .clone()
}
#[tokio::test]
async fn uploads_are_separate_from_documents_and_file_the_exact_bytes_once_with_clinical_review() {
    let (a, t, db) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let (u, start) = open(&a, &clinician, pass(1)).await;
    assert_eq!(start["uploads"], json!({"available":5,"items":[]}));
    for _ in 0..2 {
        let v = act(&a, &u, file(), 200).await;
        assert_eq!(v["uploads"]["available"], 4);
        assert_eq!(v["uploads"]["items"][0]["status"], "pending");
        for s in [
            "digest",
            "content_base64",
            "/file",
            "request_id",
            "From my other office",
            "Private review notes",
        ] {
            assert!(!v["uploads"].to_string().contains(s));
        }
    }
    let pending = uploads(&a, &clinician).await;
    assert_eq!(pending.len(), 1);
    let r = &pending[0];
    assert_eq!(r["recorded_by"]["role"], "patient_portal");
    assert!(!r.to_string().contains("content_base64"));
    assert_eq!(state(&a, &t).await["documents"], json!([]));
    let previewed = preview(&a, &clinician, &req(r)).await;
    assert_eq!(previewed.status(), 200);
    assert_eq!(previewed.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        previewed.headers()[header::CONTENT_SECURITY_POLICY],
        "sandbox"
    );
    assert_eq!(
        previewed
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .as_ref(),
        CONTENT
    );
    let (before, report) = crate::recovery::snapshot(&db, true)
        .await
        .unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(report["pending_uploads"], 1);
    assert_eq!(report["documents"], 0);
    assert!(before.windows(CONTENT.len()).any(|b| b == CONTENT));
    let mut invalid = review(r, true);
    invalid["document"]["tooth"] = json!("90");
    call(&a, &clinician, REVIEW, invalid, 422).await;
    assert_eq!(preview(&a, &clinician, &req(r)).await.status(), 200);
    let entry = call(&a, &clinician, REVIEW, review(r, true), 200).await;
    assert_eq!(
        entry,
        call(&a, &clinician, REVIEW, review(r, true), 200).await
    );
    call(&a, &t, REVIEW, review(r, false), 409).await;
    let s = state(&a, &t).await;
    let docs = s["documents"].as_array().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0]["id"], entry["document_id"]);
    assert_eq!(docs[0]["name"], "Incoming letter.pdf");
    assert_eq!(docs[0]["note"], "Private review notes");
    assert_eq!(docs[0]["recorded_by"]["role"], "clinician");
    assert_eq!(preview(&a, &t, &req(r)).await.status(), 409);
    let view = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert_eq!(view["uploads"]["items"][0]["status"], "filed");
    for s in [
        "Private review notes",
        "Incoming letter.pdf",
        "document_id",
        "clinician",
    ] {
        assert!(!view["uploads"].to_string().contains(s));
    }
    let (_, report) = crate::recovery::snapshot(&db, true)
        .await
        .unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(report["pending_uploads"], 0);
    let c = db.lock().unwrap();
    let bytes: Vec<u8> = c
        .query_row(
            "SELECT content FROM files WHERE id=?",
            [docs[0]["id"].as_i64().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(bytes, CONTENT);
    assert_eq!(
        c.query_row("SELECT count(*) FROM staged_uploads", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[tokio::test]
async fn uploads_only_enter_the_explicit_pass_check_size_format_retries_and_capacity_and_keep_pending_after_exit()
 {
    let (a, t, _) = demo_with_admin().await;
    let mut invalid = pass(1);
    invalid["allow_uploads"] = json!("true");
    call(&a, &t, ISSUE, invalid, 422).await;
    let mut bare = pass(1);
    bare["allow_uploads"] = json!(false);
    let (no, v) = open(&a, &t, bare).await;
    assert!(v["uploads"].is_null());
    act(&a, &no, file(), 409).await;
    let (user, _) = open(&a, &t, pass(1)).await;
    for (key, val) in [
        ("kind", json!("unrestricted")),
        ("content_base64", json!(STANDARD.encode(b"%PDF-incomplete"))),
        ("media_type", json!("image/jpeg")),
        ("filename", json!("unsafe")),
        ("title", json!("a\nb")),
        ("confirm", json!(false)),
        ("patient_id", json!(4)),
        ("digest", json!("forced")),
    ] {
        let mut f = file();
        f[key] = val;
        act(&a, &user, f, 422).await;
    }
    let mut large = file();
    large["content_base64"] = json!(STANDARD.encode(vec![9; 5 * 1024 * 1024 + 1]));
    let (code, _) = authenticated_request(&a, &user, "POST", "/api/portal/action", large).await;
    assert_eq!(code, 422);
    act(&a, &user, file(), 200).await;
    let mut q = file();
    q["title"] = json!("Changed");
    act(&a, &user, q.clone(), 409).await;
    q["request_id"] = json!("repeat-file-user-key");
    act(&a, &user, q, 409).await;
    for i in 1..=5 {
        let mut body = file();
        body["request_id"] = json!(format!("patient-uploads-cap-{i}"));
        body["content_base64"] = json!(STANDARD.encode(format!("%PDF-1.4\n {i}\n%%EOF")));
        act(&a, &user, body, if i == 5 { 409 } else { 200 }).await;
    }
    let (replacement, later) = open(&a, &t, pass(1)).await;
    assert_eq!(later["uploads"]["items"], json!([]));
    act(&a, &replacement, file(), 409).await;
    assert_eq!(uploads(&a, &t).await.len(), 5);
    act(&a, &user, file(), 401).await;
}
#[tokio::test]
async fn uploads_refuse_cross_patient_and_unauthorized_access_and_decline_without_leaking_a_staff_reason()
 {
    let (a, t, db) = demo_with_admin().await;
    let (u, _) = open(&a, &t, pass(1)).await;
    act(&a, &u, file(), 200).await;
    let r = uploads(&a, &t).await.pop().unwrap();
    for role in ["receptionist", "billing", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, ISSUE, pass(1), 403).await;
        call(&a, &staff, PREVIEW, req(&r), 403).await;
        call(&a, &staff, REVIEW, review(&r, true), 403).await;
        if role != "read_only" {
            assert!(
                !state(&a, &staff)
                    .await
                    .to_string()
                    .contains("From my other office")
            );
        }
    }
    let blocked = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    call(&a, &blocked, ISSUE, pass(1), 403).await;
    call(&a, &blocked, REVIEW, review(&r, true), 403).await;
    call(&a, &blocked, REVIEW, review(&r, false), 403).await;
    let mut q = review(&r, true);
    q["patient_id"] = json!(4);
    call(&a, &t, REVIEW, q, 422).await;
    let mut q = req(&r);
    q["digest"] = json!("changed");
    call(&a, &t, PREVIEW, q, 409).await;
    assert_eq!(preview(&a, &u, &req(&r)).await.status(), 401);
    let declined = call(&a, &t, REVIEW, review(&r, false), 200).await;
    assert!(declined["document_id"].is_null());
    let v = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert_eq!(v["uploads"]["items"][0]["status"], "declined");
    assert!(!v.to_string().contains("Duplicate submission"));
    assert_eq!(state(&a, &t).await["documents"], json!([]));
    let (bytes, info) = crate::recovery::snapshot(&db, true)
        .await
        .unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(info["pending_uploads"], 0);
    assert!(!bytes.windows(CONTENT.len()).any(|b| b == CONTENT));
}
#[tokio::test]
async fn uploads_preserve_prior_databases_detect_changed_bytes_and_fail_closed_on_identity_change()
{
    let legacy = storage::reference(7).unwrap_or_else(|e| panic!("{}", e.1));
    storage::initialize(&legacy).unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(crate::uploads::verify(&legacy).ok(), Some(0));
    let (a, t, db) = demo_with_admin().await;
    let (user, _) = open(&a, &t, pass(1)).await;
    act(&a, &user, file(), 200).await;
    let row = uploads(&a, &t).await.pop().unwrap();
    let mut changed = CONTENT.to_vec();
    changed[15] = b'Z';
    db.lock()
        .unwrap()
        .execute("UPDATE staged_uploads SET content=?", [changed])
        .unwrap();
    assert!(crate::recovery::snapshot(&db, true).await.is_err());
    assert_eq!(preview(&a, &t, &req(&row)).await.status(), 409);
    call(&a, &t, REVIEW, review(&row, true), 409).await;
    db.lock()
        .unwrap()
        .execute("UPDATE staged_uploads SET content=?", [CONTENT])
        .unwrap();
    change(&a, &t, 1, json!({"name":"Alex Demo"})).await;
    assert!(act(&a, &user, json!({"action":"refresh"}), 200).await["uploads"].is_null());
    act(&a, &user, file(), 409).await;
    call(&a, &t, REVIEW, review(&row, true), 409).await;
    call(&a, &t, REVIEW, review(&row, false), 200).await;
}
