use super::*;
use crate::recovery::{restore_backup, verify_backup};
use std::fs;

#[tokio::test]
async fn recovery_trials_and_downloads_have_distinct_admin_only_receipts_and_no_sessions() {
    let (app, admin, _) = demo_with_admin().await;
    let reader = demo_staff(&app, &admin, "read_only").await;
    for (method, path) in [
        ("POST", "/api/recovery/trial"),
        ("GET", "/api/recovery/history"),
    ] {
        assert_eq!(
            authenticated_request(&app, &reader, method, path, json!({}))
                .await
                .0,
            403
        );
    }
    let (status, trial) =
        authenticated_request(&app, &admin, "POST", "/api/recovery/trial", json!({})).await;
    assert_eq!(status, 200, "{trial}");
    assert_eq!(trial["patients"], 4);
    assert_eq!(trial["sessions"], 0);
    assert_eq!(trial["staff"], 2);
    assert_eq!(trial["trial"], true);
    assert_eq!(trial["by"], "Admin");
    let bytes = download(&app, &admin, "/api/backup").await;
    let (_, history) =
        authenticated_request(&app, &admin, "GET", "/api/recovery/history", Value::Null).await;
    assert_eq!(history[1], trial);
    assert_eq!(history[0]["trial"], false);
    assert_eq!(history[0]["sha256"], sha256_bytes(&bytes));
    assert_eq!(history[0]["bytes"], bytes.len());
    assert!(!history.to_string().contains("Rivera"));
    assert!(!history.to_string().contains("password_hash"));
    assert_eq!(
        authenticated_request(&app, &reader, "GET", "/api/state", Value::Null)
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn recovery_restores_older_files_with_sessions_and_original_documents_without_size_metadata()
{
    let (app, t, db) = demo_with_admin().await;
    let file = b"%PDF-1.4\nFictional record";
    let (_,doc)=authenticated_request(&app,&t,"POST","/api/documents",json!({"patient_id":1,"name":"Early.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(file)})).await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("historical.sqlite3");
    let target = dir.path().join("rehearsal").join("new.sqlite3");
    let bytes = {
        let mut c = db.lock().unwrap();
        c.execute(
            "UPDATE records SET data=json_remove(data,'$.byte_count') WHERE kind='documents'",
            [],
        )
        .unwrap();
        c.serialize("main").unwrap().to_vec()
    };
    fs::write(&source, &bytes).unwrap();
    let info = verify_backup(&source).unwrap();
    assert_eq!(info["sessions"], 1);
    assert_eq!(info["document_bytes"], file.len());
    let result = restore_backup(&source, &target).unwrap();
    assert_eq!(result["source_sha256"], info["sha256"]);
    assert_eq!(result["sessions_removed"], 1);
    assert_eq!(result["restored"]["sessions"], 0);
    assert_eq!(
        result["restored"]["audit"].as_i64(),
        Some(info["audit"].as_i64().unwrap() + 1)
    );
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert_eq!(verify_backup(&target).unwrap(), result["restored"]);
    let other = open_app(&target, false).unwrap();
    assert_eq!(
        authenticated_request(&other, &t, "GET", "/api/state", Value::Null)
            .await
            .0,
        401
    );
    let (_, login) = request(
        &other,
        "POST",
        "/api/auth/login",
        json!({"username":"admin","password":"Fictional-only-passphrase-901!"}),
    )
    .await;
    assert_eq!(
        download(
            &other,
            login["token"].as_str().unwrap(),
            doc["url"].as_str().unwrap()
        )
        .await,
        file
    );
}

#[tokio::test]
async fn recovery_never_replaces_an_existing_file_or_replays_sidecars() {
    let (app, t, _) = demo_with_admin().await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("copy.sqlite3");
    let target = dir.path().join("destination.sqlite3");
    let bytes = download(&app, &t, "/api/backup").await;
    fs::write(&source, &bytes).unwrap();
    assert!(restore_backup(&source, &source).is_err());
    for file in [
        "destination.sqlite3-wal",
        "destination.sqlite3-journal",
        "destination.sqlite3-shm",
        "copy.sqlite3-wal",
    ] {
        let extra = dir.path().join(file);
        fs::write(&extra, b"do not replace").unwrap();
        assert!(restore_backup(&source, &target).is_err());
        assert!(!target.exists());
        assert_eq!(fs::read(&extra).unwrap(), b"do not replace");
        fs::remove_file(&extra).unwrap();
    }
    fs::write(&target, b"working practice").unwrap();
    assert!(restore_backup(&source, &target).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"working practice");
    assert_eq!(fs::read(source).unwrap(), bytes);
}

#[tokio::test]
async fn recovery_rejects_truncation_wrong_schema_stale_links_and_corrupt_records() {
    let (app, t, _) = demo_with_admin().await;
    let bytes = download(&app, &t, "/api/backup").await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("damaged.sqlite3");
    let target = dir.path().join("empty.sqlite3");
    for payload in [
        &[][..],
        b"SQLite format 3\0",
        &bytes[..bytes.len() - 1],
        &bytes[..bytes.len() - 4096],
    ] {
        fs::write(&source, payload).unwrap();
        assert!(verify_backup(&source).is_err());
        assert!(restore_backup(&source, &target).is_err());
        assert!(!target.exists());
    }
    for sql in [
        "PRAGMA user_version=72",
        "DROP TRIGGER appointment_changes_no_update",
        "CREATE TABLE unknown(data TEXT)",
        "UPDATE records SET data=json_set(data,'$.id',82) WHERE id=1",
        "UPDATE records SET data=json_set(data,'$.patient_id',999) WHERE id=2",
        "UPDATE records SET kind='documents' WHERE id=3",
        "UPDATE records SET kind='ledger' WHERE id=3",
        "UPDATE staff SET active=0",
    ] {
        fs::write(&source, &bytes).unwrap();
        Connection::open(&source)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        assert!(restore_backup(&source, &target).is_err(), "{sql}");
        assert!(!target.exists());
    }
}
#[test]
fn recovery_verifies_v10_before_indexing_and_preserves_ordered_matches_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("before-indexes.sqlite3");
    let target = dir.path().join("after-indexes.sqlite3");
    let mut old = storage::reference(10).unwrap_or_else(|e| panic!("{}", e.1));
    old.execute_batch(
        "INSERT INTO records(kind,data) VALUES
       ('patients','{\"id\":1,\"name\":\"Recorded Person\"}'),
       ('signed_entries','{\"id\":2,\"patient_id\":1,\"request_id\":\"historical-request-a\"}'),
       ('signed_entries','{\"id\":3,\"patient_id\":1,\"request_id\":\"historical-request-b\"}');",
    )
    .unwrap();
    let original = old.serialize("main").unwrap().to_vec();
    fs::write(&source, &original).unwrap();
    drop(old);
    assert_eq!(verify_backup(&source).unwrap()["schema"], 10);
    assert_eq!(
        restore_backup(&source, &target).unwrap()["restored"]["schema"],
        10
    );
    for _ in 0..2 {
        let c = Connection::open(&target).unwrap();
        init(&c).unwrap_or_else(|e| panic!("{}", e.1));
        let rows = patient_records(&c, "signed_entries", 1).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"], 2);
        assert_eq!(rows[1]["id"], 3);
        let prior = lookups::request(&c, "signed_entries", "historical-request-a")
            .unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(prior.as_ref(), Some(&rows[0]));
    }
    let current = verify_backup(&target).unwrap();
    assert_eq!(current["schema"], storage::SCHEMA_VERSION);
    assert_eq!(current["records"], 3);
    assert_eq!(fs::read(source).unwrap(), original);
}
