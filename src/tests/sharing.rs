use super::implants::state;
use super::letters::change;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::*;

pub(super) const SHARE: &str = "/api/sharing/prepare";
const REVOKE: &str = "/api/sharing/withdraw";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfictional patient display";
const PDF: &[u8] = b"%PDF-1.5 \nsample pdf";
pub(super) async fn add(a: &Router, t: &str, id: i64, pdf: bool) -> Value {
    let (kind, bytes) = if pdf {
        ("application/pdf", PDF)
    } else {
        ("image/png", PNG)
    };
    let row=call(a,t,"/api/documents",json!({"patient_id":id,"name":"Internal acquisition","category":"Private chart","note":"Insurance treatment note","content_base64":STANDARD.encode(bytes),"media_type":kind}),201).await;
    json!({"document_id":row["id"],"revision":row["revision"],"title":if pdf{"Your handout"}else{"Your picture"}})
}
pub(super) fn draft(files: Value) -> Value {
    json!({"patient_id":1,"patient":{"name":"Alex Rivera","dob":"1990-04-12"},"request_id":"test-prepare-share-01","title":"Photos and notes","through":date_at(6),"files":files,"reviewed_originals":true,"confirm":true})
}
pub(super) fn pass(r: &Value) -> Value {
    json!({"patient_id":1,"share_id":r["id"],"form_ids":[],"show_balance":false})
}
async fn download(a: &Router, t: &str, i: i64) -> axum::response::Response {
    a.clone()
        .oneshot(
            Request::post("/api/portal/action")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::from(
                    json!({"action":"open_file","index":i}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap()
}
async fn read(a: &Router, t: &str, i: i64, mime: &str, original: &[u8]) {
    let response = download(a, t, i).await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CONTENT_TYPE], mime);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    assert_eq!(
        response.headers()[header::CONTENT_SECURITY_POLICY],
        "sandbox"
    );
    assert!(
        response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment; filename=enamel-file.")
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&bytes[..], original);
}
#[tokio::test]
async fn sharing_releases_only_listed_files_and_acknowledges_all_once_after_retrieval() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let png = add(&a, &t, 1, false).await;
    let pdf = add(&a, &t, 1, true).await;
    add(&a, &t, 1, true).await;
    let req = draft(json!([png, pdf]));
    let share = call(&a, &clinician, SHARE, req.clone(), 200).await;
    assert_eq!(share, call(&a, &clinician, SHARE, req, 200).await);
    let (none, bare) = open(&a, &t, pass(&Value::Null)).await;
    assert!(bare["shared"].is_null());
    assert_eq!(download(&a, &none, 0).await.status(), 409);
    let (user, view) = open(&a, &clinician, pass(&share)).await;
    assert_eq!(view["shared"]["files"].as_array().unwrap().len(), 2);
    assert_eq!(view["shared"]["files"][0]["title"], "Your picture");
    assert_eq!(view["shared"]["received"], false);
    for hidden in [
        "Internal acquisition",
        "Private chart",
        "Insurance treatment note",
        "digest",
        "content_base64",
        "document_id",
        "penicillin",
        "Jamie Chen",
        "request_id",
        "recorded_by",
        "identity",
        "share_id",
        "/api/documents",
    ] {
        assert!(!view.to_string().contains(hidden), "{hidden}");
    }
    assert_eq!(download(&a, &t, 0).await.status(), 401);
    assert_eq!(download(&a, &user, 2).await.status(), 409);
    assert_eq!(download(&a, &user, -1).await.status(), 409);
    act(
        &a,
        &user,
        json!({"action":"open_file","index":0,"document_id":png["document_id"]}),
        422,
    )
    .await;
    let ack = json!({"action":"received_files","confirm":true});
    act(&a, &user, ack.clone(), 409).await;
    read(&a, &user, 0, "image/png", PNG).await;
    let updated = act(&a, &user, json!({"action":"refresh"}), 200).await;
    assert_eq!(updated["shared"]["files"][0]["opened"], true);
    assert_eq!(updated["shared"]["files"][1]["opened"], false);
    act(&a, &user, ack.clone(), 409).await;
    read(&a, &user, 1, "application/pdf", PDF).await;
    act(
        &a,
        &user,
        json!({"action":"received_files","confirm":false}),
        422,
    )
    .await;
    assert_eq!(
        act(&a, &user, ack.clone(), 200).await["shared"]["received"],
        true
    );
    act(&a, &user, ack, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["share_receipts"].as_array().unwrap().len(), 1);
    assert_eq!(
        s["share_receipts"][0]["recorded_by"]["role"],
        "patient_portal"
    );
    let (other, later) = open(&a, &t, pass(&share)).await;
    assert_eq!(later["shared"]["received"], true);
    assert_eq!(later["shared"]["files"][0]["opened"], false);
    assert_eq!(download(&a, &user, 0).await.status(), 401);
    let void = json!({"patient_id":1,"share_id":share["id"],"reason":"Replaced record","request_id":"withdraw-release-01","confirm":true});
    let first = call(&a, &t, REVOKE, void.clone(), 200).await;
    assert_eq!(first, call(&a, &t, REVOKE, void, 200).await);
    assert!(act(&a, &other, json!({"action":"refresh"}), 200).await["shared"].is_null());
    assert_eq!(download(&a, &other, 0).await.status(), 409);
    call(&a, &t, ISSUE, pass(&share), 409).await;
    assert_eq!(
        state(&a, &t).await["documents"].as_array().unwrap().len(),
        3
    );
}
#[tokio::test]
async fn sharing_locks_patient_scope_documents_and_identity_again_at_access() {
    let (a, t, db) = demo_with_admin().await;
    let f = add(&a, &t, 1, true).await;
    let other = add(&a, &t, 4, false).await;
    call(&a, &t, SHARE, draft(json!([f, other])), 422).await;
    let req = draft(json!([f]));
    let share = call(&a, &t, SHARE, req, 200).await;
    let mut bad = pass(&share);
    bad["patient_id"] = json!(4);
    call(&a, &t, ISSUE, bad, 422).await;
    let (user, _) = open(&a, &t, pass(&share)).await;
    let id = f["document_id"].as_i64().unwrap();
    let mut changed = PDF.to_vec();
    changed[12] = b'R';
    db.lock()
        .unwrap()
        .execute(
            "UPDATE files SET content=? WHERE id=?",
            params![changed, id],
        )
        .unwrap();
    assert_eq!(download(&a, &user, 0).await.status(), 409);
    db.lock()
        .unwrap()
        .execute("UPDATE files SET content=? WHERE id=?", params![PDF, id])
        .unwrap();
    read(&a, &user, 0, "application/pdf", PDF).await;
    let (code, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/documents/{id}/metadata"),
        json!({"revision":1,"note":"Corrected"}),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(download(&a, &user, 0).await.status(), 409);
    act(
        &a,
        &user,
        json!({"action":"received_files","confirm":true}),
        409,
    )
    .await;
    call(&a, &t, ISSUE, pass(&share), 409).await;
    let newer = add(&a, &t, 1, false).await;
    let mut second = draft(json!([newer]));
    second["request_id"] = json!("test-share-after-note");
    let fresh = call(&a, &t, SHARE, second, 200).await;
    let (token, _) = open(&a, &t, pass(&fresh)).await;
    change(&a, &t, 1, json!({"dob":"1990-01-01"})).await;
    assert_eq!(download(&a, &token, 0).await.status(), 409);
    assert!(act(&a, &token, json!({"action":"refresh"}), 200).await["shared"].is_null());
}
#[tokio::test]
async fn sharing_checks_roles_group_permissions_dates_and_exact_selection() {
    let (a, t, _) = demo_with_admin().await;
    let f = add(&a, &t, 1, true).await;
    let req = draft(json!([f]));
    for (key, value, code) in [
        ("through", date_at(-1), 422),
        ("through", date_at(30), 422),
        ("reviewed_originals", json!(false), 422),
        ("confirm", json!(false), 422),
        ("files", json!([]), 422),
        ("files", json!([f, f]), 422),
        (
            "files",
            json!([{"document_id":f["document_id"],"revision":987,"title":"Changed"}]),
            409,
        ),
        (
            "files",
            json!([{"document_id":f["document_id"],"revision":1,"title":"New","name":"Injected"}]),
            422,
        ),
        ("patient", json!({"name":"Alex Rivera"}), 409),
    ] {
        let mut q = req.clone();
        q[key] = value;
        call(&a, &t, SHARE, q, code).await;
    }
    let blocked = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    call(&a, &blocked, SHARE, req.clone(), 403).await;
    let r = call(&a, &t, SHARE, req.clone(), 200).await;
    call(&a, &blocked, ISSUE, pass(&r), 403).await;
    for role in ["receptionist", "billing", "read_only"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, SHARE, req.clone(), 403).await;
        call(&a, &user, ISSUE, pass(&r), 403).await;
        let s = state(&a, &user).await;
        if role != "read_only" {
            assert!(!s.to_string().contains("Photos and notes"));
        }
    }
}
