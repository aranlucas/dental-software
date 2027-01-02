use super::*;
use crate::recovery::{protected_backup, restore_with_key, verify_backup, verify_with_key};
use age::secrecy::SecretString;
use std::fs;
const EXPORT: &str = "/api/recovery/protected";
const HISTORY: &str = "/api/recovery/history";
const EXAMPLE: &str = "Fictional sample — morning orchard 47";
fn body() -> Value {
    json!({"passphrase":EXAMPLE,"repeat":EXAMPLE,"confirm":true})
}
fn pass() -> Option<SecretString> {
    Some(SecretString::from(EXAMPLE.to_owned()))
}
#[tokio::test]
async fn protected_backups_are_admin_only_with_an_explicit_confirmed_passphrase() {
    let (a, t, _) = demo_with_admin().await;
    for role in ["billing", "read_only", "receptionist", "clinician"] {
        let token = demo_staff(&a, &t, role).await;
        let (status, output) = authenticated_request(&a, &token, "POST", EXPORT, body()).await;
        assert_eq!(status, 403);
        assert!(!output.to_string().contains(EXAMPLE));
    }
    let mut short = body();
    short["passphrase"] = json!("abc");
    short["repeat"] = json!("abc");
    let mut mismatch = body();
    mismatch["repeat"] = json!("A different secret value");
    let mut unconfirmed = body();
    unconfirmed["confirm"] = json!(false);
    let mut long = body();
    long["passphrase"] = json!("🌐".repeat(260));
    long["repeat"] = long["passphrase"].clone();
    let mut lines = body();
    lines["repeat"] = json!(format!("{EXAMPLE}\n"));
    lines["passphrase"] = lines["repeat"].clone();
    for v in [short, mismatch, unconfirmed, long, lines, json!({})] {
        let (status, output) = authenticated_request(&a, &t, "POST", EXPORT, v).await;
        assert_eq!(status, 422, "{output}");
        assert!(!output.to_string().contains(EXAMPLE));
    }
    assert_eq!(
        authenticated_request(&a, &t, "GET", HISTORY, Value::Null)
            .await
            .1,
        json!([])
    );
}
#[tokio::test]
async fn protected_backups_recover_originals_and_ledger_but_reject_wrong_input_and_damaged_files() {
    let (a, t, _) = demo_with_admin().await;
    let bytes = b"%PDF-1.4\nDemo export original";
    let (status,_)=authenticated_request(&a,&t,"POST","/api/documents",json!({"patient_id":1,"name":"Original.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(bytes)})).await;
    assert_eq!(status, 201);
    let (status, _) = authenticated_request(
        &a,
        &t,
        "POST",
        "/api/ledger",
        json!({"kind":"charge","amount_cents":2451,"patient_id":1,"description":"Demo charge"}),
    )
    .await;
    assert_eq!(status, 201);
    let response = a
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(EXPORT)
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .body(Body::from(body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        response.headers()["content-disposition"],
        "attachment; filename=enamel-backup.sqlite3.age"
    );
    let encrypted = response.into_body().collect().await.unwrap().to_bytes();
    assert!(encrypted.starts_with(b"age-encryption.org/v1\n"));
    for text in [
        EXAMPLE,
        "Alex Rivera",
        "Demo export original",
        "SQLite format 3",
    ] {
        assert!(!encrypted.windows(text.len()).any(|s| s == text.as_bytes()));
    }
    let (_, history) = authenticated_request(&a, &t, "GET", HISTORY, Value::Null).await;
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert!(!history.to_string().contains(EXAMPLE));
    let r = &history[0];
    assert_eq!(r["sha256"], sha256_bytes(&encrypted));
    assert_eq!(r["bytes"], encrypted.len());
    assert_eq!(r["sessions"], 0);
    assert_eq!(r["protection"], "age");
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("sample.age");
    let to = dir.path().join("new.sqlite3");
    fs::write(&backup, &encrypted).unwrap();
    assert!(protected_backup(&backup).unwrap());
    assert!(verify_backup(&backup).is_err());
    let report = verify_with_key(&backup, pass()).unwrap();
    for k in [
        "sha256",
        "bytes",
        "content_sha256",
        "content_bytes",
        "ledger",
        "account_cents",
        "documents",
        "document_bytes",
        "patients",
        "staff",
        "sessions",
    ] {
        assert_eq!(r[k], report[k], "{k}");
    }
    assert_ne!(report["content_sha256"], report["sha256"]);
    let wrong = Some(SecretString::from("Some unrelated sample words".to_owned()));
    let error = restore_with_key(&backup, &to, wrong).unwrap_err();
    assert!(!error.contains(EXAMPLE));
    assert!(!to.exists());
    let damaged = dir.path().join("partial.age");
    fs::write(&damaged, &encrypted[..encrypted.len() - 1]).unwrap();
    assert!(restore_with_key(&damaged, &to, pass()).is_err());
    assert!(!to.exists());
    let copy = restore_with_key(&backup, &to, pass()).unwrap();
    assert_eq!(copy["source_sha256"], report["sha256"]);
    assert_eq!(copy["restored"]["account_cents"], 2451);
    assert_eq!(copy["restored"]["documents"], 1);
    assert_eq!(copy["restored"]["sessions"], 0);
    assert!(!protected_backup(&to).unwrap());
    assert!(restore_with_key(&backup, &to, pass()).is_err());
    assert!(verify_with_key(&to, pass()).is_err());
    let db = Connection::open(&to).unwrap();
    let file: Vec<u8> = db
        .query_row("SELECT content FROM files", [], |r| r.get(0))
        .unwrap();
    assert_eq!(file, bytes);
    assert!(
        fs::read(&to)
            .unwrap()
            .windows(EXAMPLE.len())
            .all(|x| x != EXAMPLE.as_bytes())
    );
    assert_eq!(fs::read(&backup).unwrap(), encrypted);
}
