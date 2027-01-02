use super::implants::state;
use super::ortho::call;
use super::*;
const CHANGE: &str = "/api/photos/change";
const LOG: &str = "/api/photos/1/history";
fn rgb(color: u8) -> String {
    STANDARD.encode(vec![color; 256 * 256 * 3])
}
fn add() -> Value {
    json!({"action":"add","patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12","status":"active"},"source":"file","pixels":rgb(84),"reason":"Patient requested picture on chart","permission":true,"confirm":true,"previous_id":null,"request_id":"patient-portrait-fixture-1"})
}
fn src(v: &Value, size: &str) -> String {
    format!("/api/photos/1/{}/{size}", v["id"])
}
async fn fetch_photo(a: &Router, t: &str, path: &str, width: u32) -> Vec<u8> {
    let res = a
        .clone()
        .oneshot(
            Request::get(path)
                .header(header::AUTHORIZATION, format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&bytes[16..20], &width.to_be_bytes());
    assert_eq!(&bytes[20..24], &width.to_be_bytes());
    bytes.to_vec()
}
#[tokio::test]
async fn photos_current_chart_changes_only_and_removal_expires_the_previous_version() {
    let (a, t, db) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let billing = demo_staff(&a, &t, "billing").await;
    let first = add();
    let before = state(&a, &desk).await;
    let r = call(&a, &desk, CHANGE, first.clone(), 201).await;
    assert_eq!(call(&a, &desk, CHANGE, first.clone(), 200).await, r);
    let after = state(&a, &desk).await;
    assert_ne!(before["workspace_token"], after["workspace_token"]);
    assert_eq!(before["patients"], after["patients"]);
    assert_eq!(after["photo_directory"]["1"]["version"], r["id"]);
    assert_eq!(after["photo_directory"]["1"]["visible"], true);
    assert!(after[crate::photos::CHANGE].is_null());
    assert!(!after.to_string().contains("Patient requested picture"));
    assert!(!after.to_string().contains(&rgb(84)[..80]));
    let url = src(&r, "full");
    fetch_photo(&a, &desk, &url, 256).await;
    fetch_photo(&a, &billing, &src(&r, "thumb"), 64).await;
    call(
        &a,
        &desk,
        &url.replace("photos/1/", "photos/4/"),
        Value::Null,
        409,
    )
    .await;
    let mut second = first.clone();
    second["pixels"] = json!(rgb(72));
    call(&a, &desk, CHANGE, second.clone(), 409).await;
    second["request_id"] = json!("patient-portrait-fixture-2");
    call(&a, &t, CHANGE, second.clone(), 409).await;
    second["action"] = json!("replace");
    second["previous_id"] = r["id"].clone();
    let next = call(&a, &t, CHANGE, second, 201).await;
    call(&a, &desk, &url, Value::Null, 409).await;
    fetch_photo(&a, &desk, &src(&next, "full"), 256).await;
    let remove = json!({"action":"remove","patient_id":1,"previous_id":next["id"],"identity":first["identity"],"reason":"Display permission withdrawn","confirm":true,"request_id":"patient-portrait-remove-3"});
    call(&a, &t, CHANGE, remove.clone(), 201).await;
    call(&a, &desk, &src(&next, "full"), Value::Null, 409).await;
    let history = call(&a, &t, LOG, Value::Null, 200).await;
    assert_eq!(history["entries"].as_array().unwrap().len(), 3);
    assert_eq!(history["entries"][0]["action"], "remove");
    for key in ["pixels", "digest", "sha256", "fingerprint", "request_id"] {
        assert!(!history.to_string().contains(key))
    }
    assert_eq!(
        state(&a, &desk).await["photo_directory"]["1"]["visible"],
        false
    );
    assert_eq!(
        db.lock()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM patient_photos WHERE pixels IS NOT NULL",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    let mut stale = first;
    stale["request_id"] = json!("picture-after-removal-attempt");
    call(&a, &t, CHANGE, stale.clone(), 409).await;
    stale["previous_id"] = history["entries"][0]["id"].clone();
    call(&a, &t, CHANGE, stale, 201).await;
}
#[tokio::test]
async fn photos_reject_pass_users_private_documents_cross_patient_sources_unreviewed_data_and_invalid_crops()
 {
    let (a, t, _) = demo_with_admin().await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let billing = demo_staff(&a, &t, "billing").await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["patient"])).await;
    for role in [&reader, &billing, &restricted] {
        call(&a, role, CHANGE, add(), 403).await;
    }
    let mut v = add();
    v["identity"]["name"] = json!("Jamie Chen");
    call(&a, &t, CHANGE, v, 409).await;
    let mut v = add();
    for (key, value) in [
        ("permission", json!(false)),
        ("pixels", json!("/9j/")),
        ("pixels", json!("x".repeat(262140))),
        ("pixels", json!(".".repeat(262144))),
        ("source", json!("unknown")),
        ("patient_photo", json!("no")),
    ] {
        let mut q = v.clone();
        q[key] = value;
        call(&a, &t, CHANGE, q, 422).await;
    }
    let upload = |pid: i64, name: &str| json!({"patient_id":pid,"name":name,"media_type":"image/png","category":"Patient photo","content_base64":STANDARD.encode(b"\x89PNG\r\n\x1a\nsample")});
    let wrong = call(&a, &t, "/api/documents", upload(4, "Other.png"), 201).await;
    v["source"] = json!("document");
    v["document_id"] = wrong["id"].clone();
    v["document_revision"] = json!(1);
    call(&a, &desk, CHANGE, v.clone(), 403).await;
    call(&a, &t, CHANGE, v.clone(), 422).await;
    let mut clinical = upload(1, "Clinical.png");
    clinical["category"] = json!("Study");
    let wrong = call(&a, &t, "/api/documents", clinical, 201).await;
    v["document_id"] = wrong["id"].clone();
    call(&a, &t, CHANGE, v.clone(), 409).await;
    let mut pic = upload(1, "ID.png");
    pic["content_base64"] = json!(STANDARD.encode(b"\x89PNG\r\n\x1a\nsample-2"));
    let current = call(&a, &t, "/api/documents", pic, 201).await;
    v["document_id"] = current["id"].clone();
    v["document_revision"] = json!(2);
    call(&a, &t, CHANGE, v.clone(), 409).await;
    v["document_revision"] = json!(1);
    let saved = call(&a, &t, CHANGE, v, 201).await;
    let url = src(&saved, "thumb");
    fetch_photo(&a, &reader, &url, 64).await;
    let (pass, view) = super::portal_accounts::open(
        &a,
        &t,
        json!({"patient_id":1,"form_ids":[],"show_balance":false}),
    )
    .await;
    assert!(!view.to_string().contains("photo_directory"));
    call(&a, &pass, &url, Value::Null, 401).await;
    call(&a, &pass, LOG, Value::Null, 401).await;
    call(
        &a,
        &desk,
        current["url"].as_str().unwrap(),
        Value::Null,
        403,
    )
    .await;
}
#[tokio::test]
async fn photos_backups_validate_pixel_hash_and_latest_link_and_restore_only_current_picture() {
    let (a, t, db) = demo_with_admin().await;
    let r = call(&a, &t, CHANGE, add(), 201).await;
    let file = download(&a, &t, "/api/backup").await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("practice.sqlite3");
    let dst = dir.path().join("restored.sqlite3");
    std::fs::write(&source, &file).unwrap();
    let stats = crate::recovery::restore_backup(&source, &dst).unwrap();
    assert_eq!(stats["restored"]["patient_pictures"], 1);
    let c = Connection::open(&dst).unwrap();
    assert_eq!(
        crate::photos::verify(&c).unwrap_or_else(|e| panic!("{}", e.1)),
        1
    );
    for sql in [
        "UPDATE patient_photos SET pixels=zeroblob(196608)",
        "UPDATE patient_photos SET patient_id=4",
        "UPDATE patient_photos SET change_id=2",
        "DELETE FROM patient_photos",
    ] {
        std::fs::write(&source, &file).unwrap();
        let c = Connection::open(&source).unwrap();
        c.execute_batch(sql).unwrap();
        drop(c);
        assert!(crate::recovery::verify_backup(&source).is_err(), "{sql}");
    }
    db.lock()
        .unwrap()
        .execute_batch("UPDATE patient_photos SET pixels=zeroblob(196608)")
        .unwrap();
    call(&a, &t, &src(&r, "full"), Value::Null, 409).await;
}
