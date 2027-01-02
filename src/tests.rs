use super::*;
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use tower::ServiceExt;

/// Inspect the JSON fields shown to a user without confusing incidental
/// digits in RFC 3339 timestamps or hexadecimal digests with hidden fees.
fn contains_display_value(value: &Value, needle: &str) -> bool {
    match value {
        Value::Object(o) => o.iter().any(|(key, v)| {
            if key.contains(needle) {
                return true;
            }
            let digest = (key.ends_with("digest") || key == "fingerprint")
                && v.as_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
            !digest && contains_display_value(v, needle)
        }),
        Value::Array(items) => items.iter().any(|v| contains_display_value(v, needle)),
        Value::String(s) => s.contains(needle) && chrono::DateTime::parse_from_rfc3339(s).is_err(),
        Value::Number(n) => n.to_string().contains(needle),
        _ => false,
    }
}
#[test]
fn privacy_checks_distinguish_real_values_from_fractional_seconds_and_digests() {
    let example = json!({"signed_at":"2027-01-01T19:04:36.709985007+00:00","digest":format!("8500{}","f".repeat(60))});
    assert!(!contains_display_value(&example, "8500"));
    for exposed in [
        json!({"fee_cents":8500}),
        json!([{"lines":[-8500]}]),
        json!("Charge 8500"),
        json!({"digest":"8500"}),
    ] {
        assert!(contains_display_value(&exposed, "8500"));
    }
    assert!(contains_display_value(&json!({"fee_cents":null}), "fee"));
}

fn test_app() -> Router {
    let c = Connection::open_in_memory().unwrap();
    init(&c).unwrap_or_else(|e| panic!("{}", e.1));
    app(Arc::new(Mutex::new(c)))
}

async fn demo_with_admin() -> (Router, String, Db) {
    let c = Connection::open_in_memory().unwrap();
    init(&c).unwrap_or_else(|e| panic!("{}", e.1));
    seed(&c).unwrap_or_else(|e| panic!("{}", e.1));
    let db = Arc::new(Mutex::new(c));
    let app = auth::protect(app(db.clone()), db.clone());
    let (_,a)=request(&app,"POST","/api/auth/bootstrap",json!({"username":"admin","display_name":"Admin","password":"Fictional-only-passphrase-901!"})).await;
    (app, a["token"].as_str().unwrap().to_owned(), db)
}

async fn demo_staff(app: &Router, admin: &str, role: &str) -> String {
    let login = json!({"username":role,"display_name":role,"role":role,"password":"Example-only-passphrase-111!"});
    let (s, v) = authenticated_request(app, admin, "POST", "/api/staff", login.clone()).await;
    assert_eq!(s, 201, "{v}");
    let (_, v) = request(app, "POST", "/api/auth/login", login).await;
    v["token"].as_str().unwrap().to_owned()
}

async fn request(app: &Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn patient(app: &Router, name: &str) -> i64 {
    let (status, body) = request(app, "POST", "/api/patients", json!({"name":name})).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_i64().unwrap()
}

#[tokio::test]
async fn rejects_invalid_input_without_creating_records() {
    let app = test_app();
    for body in [
        json!({}),
        json!({"name":" "}),
        json!({"name":"Test","dob":"2999-01-01"}),
        json!([]),
    ] {
        assert_eq!(
            request(&app, "POST", "/api/patients", body).await.0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/notes",
            json!({"patient_id":999,"body":"Example"})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        request(&app, "POST", "/api/unknown", json!({})).await.0,
        StatusCode::NOT_FOUND
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert!(state["patients"].as_array().unwrap().is_empty());
    assert!(state["audit"].as_array().unwrap().is_empty());
}

fn appointment(patient: i64, provider: &str, room: &str, start: &str, end: &str) -> Value {
    json!({"patient_id":patient,"provider":provider,"operatory":room,"start":format!("2026-10-12T{start}"),"end":format!("2026-10-12T{end}")})
}

#[tokio::test]
async fn scheduling_rejects_each_resource_overlap_but_allows_adjacent_and_cancelled() {
    let app = test_app();
    let p1 = patient(&app, "One").await;
    let p2 = patient(&app, "Two").await;
    let (status, created) = request(
        &app,
        "POST",
        "/api/appointments",
        appointment(p1, "A", "1", "09:00", "10:00"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    for body in [
        appointment(p2, "A", "2", "09:30", "10:30"),
        appointment(p2, "B", "1", "09:30", "10:30"),
        appointment(p1, "B", "2", "09:30", "10:30"),
    ] {
        assert_eq!(
            request(&app, "POST", "/api/appointments", body).await.0,
            StatusCode::CONFLICT
        );
    }
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/appointments",
            appointment(p1, "A", "1", "10:00", "11:00")
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/appointments",
            appointment(p2, "B", "2", "09:30", "10:30")
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/appointments",
            appointment(p1, "A", "1", "12:00", "11:00")
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let uri = format!("/api/appointments/{}", created["id"]);
    let (status, changed) = request(
        &app,
        "PUT",
        &uri,
        json!({"expected_appointment":created,"reason":"Updated reason"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(
        request(
            &app,
            "PUT",
            &uri,
            json!({"expected_appointment":changed,"status":"cancelled"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/appointments",
            appointment(p1, "A", "1", "09:00", "09:30")
        )
        .await
        .0,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn procedure_completion_posts_exactly_one_charge_and_locks_treatment() {
    let app = test_app();
    let p = patient(&app, "One").await;
    let procedure = json!({"patient_id":p,"code":"DEMO","description":"Example","fee_cents":12500,"tooth":"14","surfaces":"MO"});
    let (status, created) = request(&app, "POST", "/api/procedures", procedure.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    let uri = format!("/api/procedures/{}", created["id"]);
    assert_eq!(
        request(&app, "PUT", &uri, json!({"status":"completed"}))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for _ in 0..2 {
        let (status, body) = request(&app, "POST", &format!("{uri}/complete"), json!({})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "completed");
    }
    assert_eq!(
        request(&app, "PUT", &uri, json!({"fee_cents":20000}))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    let ledger = state["ledger"].as_array().unwrap();
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0]["amount_cents"], 12500);
    assert_eq!(ledger[0]["procedure_id"], created["id"]);
    assert_eq!(
        state["audit"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["action"] == "complete")
            .count(),
        1
    );
    let mut invalid = procedure;
    invalid["status"] = json!("completed");
    assert_eq!(
        request(&app, "POST", "/api/procedures", invalid).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn payments_are_negative_and_ledger_is_append_only() {
    let app = test_app();
    let p = patient(&app, "One").await;
    for amount in [4000, -4000] {
        let (status, body) = request(
            &app,
            "POST",
            "/api/ledger",
            json!({"patient_id":p,"kind":"payment","description":"Cash","amount_cents":amount}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["amount_cents"], -4000);
        assert_eq!(
            request(
                &app,
                "PUT",
                &format!("/api/ledger/{}", body["id"]),
                json!({"amount_cents":1})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/ledger",
            json!({"patient_id":p,"kind":"charge","description":"Invalid","amount_cents":-1})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn document_validation_and_download_preserve_bytes() {
    let app = test_app();
    let p = patient(&app, "One").await;
    for content in ["", "not-base64!", "aGVsbG8="] {
        assert_eq!(request(&app,"POST","/api/documents",json!({"patient_id":p,"name":"Example.pdf","media_type":"application/pdf","content_base64":content})).await.0,StatusCode::UNPROCESSABLE_ENTITY);
    }
    let bytes = b"%PDF-1.7\nexample";
    let (status, document) = request(&app,"POST","/api/documents",json!({"patient_id":p,"name":"Example.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(bytes)})).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(document.get("content_base64").is_none());
    let response = app
        .oneshot(
            Request::builder()
                .uri(document["url"].as_str().unwrap())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .as_ref(),
        bytes
    );
}

#[tokio::test]
async fn task_updates_are_persisted_and_invalid_status_is_rejected() {
    let app = test_app();
    let (status, task) = request(
        &app,
        "POST",
        "/api/tasks",
        json!({"title":"Call patient","due_date":"2026-10-15"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let uri = format!("/api/tasks/{}", task["id"]);
    assert_eq!(
        request(&app, "PUT", &uri, json!({"status":"bogus"}))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        request(&app, "PUT", &uri, json!({"status":"done"})).await.0,
        StatusCode::OK
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["tasks"][0]["status"], "done");
}

#[tokio::test]
async fn backup_is_readable_sqlite_with_saved_records() {
    let app = test_app();
    patient(&app, "Backup patient").await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/backup")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert!(bytes.starts_with(b"SQLite format 3\0"));
    let path =
        std::env::temp_dir().join(format!("enamel-test-backup-{}.sqlite3", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let c = Connection::open(&path).unwrap();
    assert_eq!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(
        list(&c, "patients").unwrap_or_else(|e| panic!("{}", e.1))[0]["name"],
        "Backup patient"
    );
    drop(c);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn cross_origin_mutations_are_rejected() {
    let app = test_app();
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/patients")
                .header("content-type", "application/json")
                .header("origin", "https://example.com")
                .body(Body::from(r#"{"name":"Injected"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

async fn download(app: &Router, token: &str, uri: &str) -> Vec<u8> {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    bytes.to_vec()
}

/// Every row of every table, so a comparison does not depend on which tables exist.
fn all_rows(path: &std::path::Path) -> std::collections::BTreeMap<String, Vec<String>> {
    let c = Connection::open(path).unwrap();
    let mut q = c
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .unwrap();
    let tables = q
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    tables
        .into_iter()
        .map(|table| {
            let mut q = c
                .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid"))
                .unwrap();
            let columns = q.column_count();
            let rows = q
                .query_map([], |r| {
                    (0..columns)
                        .map(|i| r.get::<_, rusqlite::types::Value>(i))
                        .collect::<Result<Vec<_>, _>>()
                        .map(|row| format!("{row:?}"))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            (table, rows)
        })
        .collect()
}

#[tokio::test]
async fn exported_backup_opens_as_a_database_with_the_same_records() {
    let directory =
        std::env::temp_dir().join(format!("enamel-test-restore-{}", std::process::id()));
    let source_path = directory.join("source.sqlite3");
    let restored_path = directory.join("restored.sqlite3");
    let credentials = json!({"username":"admin","display_name":"Admin","password":"Fictional-only-passphrase-903!"});
    let source = open_app(&source_path, true).unwrap();
    let (_, setup) = request(&source, "POST", "/api/auth/bootstrap", credentials.clone()).await;
    let token = setup["token"].as_str().unwrap();

    let document_bytes = b"%PDF-1.7\n\x00\xffbackup attachment";
    let mut created = Vec::new();
    for (uri, body) in [
        ("/api/patients", json!({"name":"Restore patient"})),
        (
            "/api/documents",
            json!({"name":"Restore.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(document_bytes)}),
        ),
        (
            "/api/ledger",
            json!({"kind":"charge","amount_cents":12_500,"description":"Care"}),
        ),
        (
            "/api/ledger",
            json!({"kind":"payment","amount_cents":4_000,"description":"Paid"}),
        ),
    ] {
        let mut body = body;
        if let Some(patient) = created.first() {
            let patient: &Value = patient;
            body["patient_id"] = patient["id"].clone();
        }
        let (status, value) = authenticated_request(&source, token, "POST", uri, body).await;
        assert_eq!(status, StatusCode::CREATED, "{value}");
        created.push(value);
    }
    let account_uri = format!("/api/patients/{}/account", created[0]["id"]);
    let document_uri = created[1]["url"].as_str().unwrap();
    let (_, source_state) =
        authenticated_request(&source, token, "GET", "/api/state", json!(null)).await;
    let (_, source_account) =
        authenticated_request(&source, token, "GET", &account_uri, json!(null)).await;
    assert_eq!(source_account["balance_cents"], 8_500);

    std::fs::write(
        &restored_path,
        download(&source, token, "/api/backup").await,
    )
    .unwrap();
    let mut source_rows = all_rows(&source_path);
    assert!(!source_rows["sessions"].is_empty());
    source_rows.get_mut("sessions").unwrap().clear();
    assert!(all_rows(&restored_path)["sessions"].is_empty());
    assert!(!source_rows["audit"].is_empty());
    assert_eq!(all_rows(&restored_path), source_rows);

    // Open it the way the server does, then sign in with the credentials it contains.
    let restored = open_app(&restored_path, false).unwrap();
    assert_eq!(
        authenticated_request(&restored, token, "GET", "/api/state", Value::Null)
            .await
            .0,
        401
    );
    assert_eq!(
        authenticated_request(&source, token, "GET", "/api/state", Value::Null)
            .await
            .0,
        200
    );
    let (status, login) = request(&restored, "POST", "/api/auth/login", credentials).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    let token = login["token"].as_str().unwrap();
    let (_, state) =
        authenticated_request(&restored, token, "GET", "/api/state", json!(null)).await;
    for kind in KINDS.iter().chain(crate::workflow::kinds()) {
        assert_eq!(state[*kind], source_state[*kind], "{kind}");
    }
    let (_, account) =
        authenticated_request(&restored, token, "GET", &account_uri, json!(null)).await;
    assert_eq!(account, source_account);
    assert_eq!(
        download(&restored, token, document_uri).await,
        document_bytes
    );

    drop((source, restored));
    std::fs::remove_dir_all(directory).unwrap();
}

async fn patient_status_from_origin(app: &Router, origin: &str) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/patients")
                .header("content-type", "application/json")
                .header("origin", origin)
                .body(Body::from(r#"{"name":"Origin check"}"#))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn mutations_accept_only_the_configured_port_origin() {
    for (app, port, other_port) in [
        (test_app(), 3000, 3456),
        (trust_port(test_app(), 3456), 3456, 3000),
    ] {
        for host in ["127.0.0.1", "localhost"] {
            let trusted = format!("http://{host}:{port}");
            assert_eq!(
                patient_status_from_origin(&app, &trusted).await,
                StatusCode::CREATED,
                "{trusted}"
            );
            for refused in [
                format!("http://{host}:{other_port}"),
                format!("http://{host}:{port}0"),
                format!("http://{host}:{port}/"),
                format!("http://{host}:{port}.example.com"),
                format!("https://{host}:{port}"),
                format!("http://{host}"),
            ] {
                assert_eq!(
                    patient_status_from_origin(&app, &refused).await,
                    StatusCode::FORBIDDEN,
                    "{refused}"
                );
            }
        }
        for refused in [
            format!("http://example.com:{port}"),
            format!("http://0.0.0.0:{port}"),
            "null".into(),
            String::new(),
        ] {
            assert_eq!(
                patient_status_from_origin(&app, &refused).await,
                StatusCode::FORBIDDEN,
                "{refused}"
            );
        }
    }
}

#[tokio::test]
async fn patient_optional_fields_require_strings_on_create_and_update() {
    let app = test_app();
    let id = patient(&app, "Valid patient").await;
    for field in ["phone", "email", "medical_alerts", "notes", "dob"] {
        for invalid in [
            json!({"unexpected": "object"}),
            json!(123),
            json!(null),
            json!([]),
        ] {
            let mut body = json!({"name": "Invalid patient"});
            body[field] = invalid.clone();
            assert_eq!(
                request(&app, "POST", "/api/patients", body).await.0,
                StatusCode::UNPROCESSABLE_ENTITY,
                "create accepted invalid {field}: {invalid}"
            );
            let mut patch = json!({});
            patch[field] = invalid.clone();
            assert_eq!(
                request(&app, "PUT", &format!("/api/patients/{id}"), patch)
                    .await
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY,
                "update accepted invalid {field}: {invalid}"
            );
        }
    }
}

#[tokio::test]
async fn manual_ledger_cannot_forge_procedure_link() {
    let app = test_app();
    let id = patient(&app, "Valid patient").await;
    let (status, body) = request(
        &app,
        "POST",
        "/api/ledger",
        json!({
            "patient_id":id, "kind":"charge", "description":"Manual charge", "amount_cents":100,
            "procedure_id":999
        }),
    )
    .await;
    assert!(
        status == StatusCode::UNPROCESSABLE_ENTITY
            || (status == StatusCode::CREATED && body.get("procedure_id").is_none()),
        "Manual ledger must reject or strip untrusted procedure links: {status}, {body}"
    );
}

#[tokio::test]
async fn whitespace_cannot_bypass_resource_conflicts_or_ledger_sign_rules() {
    let app = test_app();
    let p1 = patient(&app, "One").await;
    let p2 = patient(&app, "Two").await;
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/appointments",
            appointment(p1, "A", "1", "09:00", "10:00")
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (status, _) = request(
        &app,
        "POST",
        "/api/appointments",
        appointment(p2, " A ", "2", "09:00", "10:00"),
    )
    .await;
    assert!(
        status == StatusCode::CONFLICT || status == StatusCode::UNPROCESSABLE_ENTITY,
        "Whitespace provider alias bypassed scheduling: {status}"
    );
    let (status, payment) = request(
        &app,
        "POST",
        "/api/ledger",
        json!({"patient_id":p1,"kind":" payment ","description":"Cash","amount_cents":100}),
    )
    .await;
    assert!(
        status == StatusCode::UNPROCESSABLE_ENTITY
            || (status == StatusCode::CREATED
                && payment["kind"] == "payment"
                && payment["amount_cents"] == -100),
        "Whitespace payment kind bypassed credit sign: {status}, {payment}"
    );
}

#[tokio::test]
async fn task_due_date_requires_string() {
    let app = test_app();
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/tasks",
            json!({"title":"Call patient","due_date":123})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn padded_completed_status_cannot_bypass_charge_posting() {
    let app = test_app();
    let p = patient(&app, "One").await;
    let (status, body) = request(&app,"POST","/api/procedures",json!({"patient_id":p,"code":"DEMO","description":"Example","fee_cents":100,"status":" completed "})).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "Padded completed status bypassed guarded action: {body}"
    );
}

#[tokio::test]
async fn appointment_completion_finishes_attached_treatment_once() {
    let app = test_app();
    let pat = patient(&app, "Appointment patient").await;
    let (_, procedure) = request(
        &app,
        "POST",
        "/api/procedures",
        json!({"patient_id":pat,"code":"DEMO","description":"Test treatment","fee_cents":12500}),
    )
    .await;
    let procedure_id = procedure["id"].as_i64().unwrap();
    let mut visit = appointment(pat, "Dr Test", "Room 1", "09:00", "10:00");
    visit["procedure_ids"] = json!([procedure_id]);
    let (status, visit) = request(&app, "POST", "/api/appointments", visit).await;
    assert_eq!(status, StatusCode::CREATED, "{visit}");
    let uri = format!("/api/appointments/{}", visit["id"]);
    let (status, completed) = request(
        &app,
        "PUT",
        &uri,
        json!({"expected_appointment":visit,"status":"completed"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{completed}");
    assert!(completed["completed_at"].is_string());
    assert_eq!(
        request(
            &app,
            "PUT",
            &uri,
            json!({"expected_appointment":completed,"status":"scheduled"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["procedures"][0]["status"], "completed");
    assert_eq!(state["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(state["ledger"][0]["amount_cents"], 12500);
    assert_eq!(state["procedures"][0]["provider"], "Dr Test");
    assert_eq!(state["ledger"][0]["provider"], "Dr Test");
}

#[tokio::test]
async fn appointment_attachment_rejects_cross_patient_procedures() {
    let app = test_app();
    let pat = patient(&app, "One").await;
    let other = patient(&app, "Two").await;
    let (_, procedure) = request(
        &app,
        "POST",
        "/api/procedures",
        json!({"patient_id":other,"code":"DEMO","description":"Test treatment","fee_cents":12500}),
    )
    .await;
    let mut visit = appointment(pat, "Dr Test", "Room 1", "09:00", "10:00");
    visit["procedure_ids"] = json!([procedure["id"]]);
    assert_eq!(
        request(&app, "POST", "/api/appointments", visit).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn confirmation_is_independent_and_visit_timestamps_cannot_be_forged() {
    let app = test_app();
    let pid = patient(&app, "Confirmation test").await;
    let (status, appointment) = request(&app, "POST", "/api/appointments", json!({"patient_id":pid,"start":"2099-01-01T09:00","end":"2099-01-01T10:00","status":"confirmed","arrived_at":"forged"})).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(appointment["status"], "scheduled");
    assert_eq!(appointment["confirmation"], "confirmed");
    assert!(appointment["arrived_at"].is_null());
    let uri = format!("/api/appointments/{}", appointment["id"]);
    let (status, changed) = request(
        &app,
        "PUT",
        &uri,
        json!({"expected_appointment":appointment,"confirmation":"declined","confirmation_updated_at":"forged"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["status"], "scheduled");
    assert_eq!(changed["confirmation"], "declined");
    assert_ne!(changed["confirmation_updated_at"], "forged");
    let (_, arrived) = request(
        &app,
        "PUT",
        &uri,
        json!({"expected_appointment":changed,"status":"arrived","arrived_at":"forged"}),
    )
    .await;
    assert_eq!(arrived["confirmation"], "declined");
    assert!(
        arrived["arrived_at"]
            .as_str()
            .is_some_and(|s| s != "forged")
    );
    assert_eq!(
        request(
            &app,
            "PUT",
            &uri,
            json!({"expected_appointment":arrived,"confirmation":"invalid"})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["ledger"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn availability_route_and_schedule_changes_preserve_bookings() {
    let app = test_app();
    let pid = patient(&app, "Availability test").await;
    let (_, old) = request(
        &app,
        "POST",
        "/api/appointments",
        json!({"patient_id":pid,"start":"2099-01-02T09:00","end":"2099-01-02T10:00"}),
    )
    .await;
    assert!(old["id"].is_number());
    // First configuring hours must preserve the already-booked unrestricted visit.
    assert_eq!(request(&app,"POST","/api/schedules",json!({"provider":"Dr. Morgan","operatory":"Room 1","start":"2099-01-01T09:00","end":"2099-01-01T12:00"})).await.0,StatusCode::CONFLICT);
    for (kind, payload) in [
        (
            "providers",
            json!({"name":"Dr. Morgan","abbreviation":"DM"}),
        ),
        ("operatories", json!({"name":"Room 1"})),
        (
            "schedules",
            json!({"provider":"Dr. Morgan","operatory":"Room 1","start":"2099-01-02T09:00","end":"2099-01-02T12:00"}),
        ),
        (
            "schedules",
            json!({"provider":"Dr. Morgan","operatory":"Room 1","start":"2099-01-01T09:00","end":"2099-01-01T12:00"}),
        ),
    ] {
        let (status, body) = request(&app, "POST", &format!("/api/{kind}"), payload).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let uri = format!(
        "/api/scheduling/slots?date_from=2099-01-01&date_to=2099-01-01&provider=Dr.%20Morgan&operatory=Room%201&duration_minutes=30&patient_id={pid}"
    );
    let (status, slots) = request(&app, "GET", &uri, json!(null)).await;
    assert_eq!(status, StatusCode::OK, "{slots}");
    assert_eq!(slots["total"], 11);
    let mut booking = slots["slots"][0].clone();
    booking["patient_id"] = json!(pid);
    assert_eq!(
        request(&app, "POST", "/api/appointments", booking.clone())
            .await
            .0,
        StatusCode::CREATED
    );
    assert_eq!(
        request(&app, "POST", "/api/appointments", booking).await.0,
        StatusCode::CONFLICT
    );
    let (status, _) = request(&app,"POST","/api/schedules",json!({"provider":"Dr. Morgan","operatory":"Room 1","start":"2099-01-01T09:00","end":"2099-01-01T10:00","kind":"block"})).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn statements_are_immutable_and_ledger_dates_are_validated() {
    let app = test_app();
    let pid = patient(&app, "Statement patient").await;
    let (status, _) = request(&app,"POST","/api/ledger",json!({"patient_id":pid,"kind":"charge","amount_cents":10000,"description":"Care","service_date":"2020-01-01"})).await;
    assert_eq!(status, StatusCode::CREATED);
    for date in ["2999-01-01", "invalid"] {
        assert_eq!(request(&app,"POST","/api/ledger",json!({"patient_id":pid,"kind":"charge","amount_cents":1,"description":"Bad date","service_date":date})).await.0,StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (status, statement) = request(
        &app,
        "POST",
        "/api/statements/create",
        json!({"patient_id":pid}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{statement}");
    assert_eq!(statement["account"]["balance_cents"], 10000);
    request(
        &app,
        "POST",
        "/api/ledger",
        json!({"patient_id":pid,"kind":"payment","amount_cents":3000,"description":"Paid"}),
    )
    .await;
    request(
        &app,
        "PUT",
        &format!("/api/patients/{pid}"),
        json!({"name":"Changed name"}),
    )
    .await;
    assert_eq!(
        request(
            &app,
            "PUT",
            &format!("/api/statements/{}", statement["id"]),
            json!({"account":{}})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        request(&app, "POST", "/api/statements", statement.clone())
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    let stored = &state["statements"][0];
    assert_eq!(stored["account"]["balance_cents"], 10000);
    assert_eq!(stored["recipient"]["name"], "Statement patient");
    let (_, account) = request(
        &app,
        "GET",
        &format!("/api/patients/{pid}/account"),
        json!(null),
    )
    .await;
    assert_eq!(account["balance_cents"], 7000);
}

#[tokio::test]
async fn concurrent_allocations_cannot_spend_the_same_credit_twice() {
    let app = test_app();
    let pid = patient(&app, "Allocation patient").await;
    let (_, charge) = request(
        &app,
        "POST",
        "/api/ledger",
        json!({"patient_id":pid,"kind":"charge","amount_cents":10000,"description":"Care"}),
    )
    .await;
    let (_, credit) = request(
        &app,
        "POST",
        "/api/ledger",
        json!({"patient_id":pid,"kind":"payment","amount_cents":6000,"description":"Cash"}),
    )
    .await;
    let payload = json!({"patient_id":pid,"credit_id":credit["id"],"charge_id":charge["id"],"amount_cents":6000});
    let (first, second) = tokio::join!(
        request(&app, "POST", "/api/allocations/create", payload.clone()),
        request(&app, "POST", "/api/allocations/create", payload)
    );
    let statuses = [first.0, second.0];
    assert_eq!(
        statuses
            .iter()
            .filter(|&&s| s == StatusCode::CREATED)
            .count(),
        1
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|&&s| s == StatusCode::CONFLICT)
            .count(),
        1
    );
    let (_, account) = request(
        &app,
        "GET",
        &format!("/api/patients/{pid}/account"),
        json!(null),
    )
    .await;
    assert_eq!(account["balance_cents"], 4000);
    assert_eq!(account["outstanding_charges"][0]["outstanding_cents"], 4000);
    assert!(
        account["unallocated_credits"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(account["allocations"].as_array().unwrap().len(), 1);
    let allocation = &account["allocations"][0];
    let uri = format!("/api/allocations/{}/reverse", allocation["id"]);
    assert_eq!(
        request(&app, "POST", &uri, json!({"reason":"Correct allocation"}))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        request(&app, "POST", &uri, json!({"reason":"Repeat"}))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (_, revised) = request(
        &app,
        "GET",
        &format!("/api/patients/{pid}/account"),
        json!(null),
    )
    .await;
    assert_eq!(revised["balance_cents"], 4000);
    assert_eq!(
        revised["outstanding_charges"][0]["outstanding_cents"],
        10000
    );
    assert_eq!(revised["unallocated_credits"][0]["unallocated_cents"], 6000);
    assert_eq!(revised["net_aging"]["current_cents"], 4000);
}

#[tokio::test]
async fn clinical_history_is_patient_isolated_filtered_and_paginated() {
    let app = test_app();
    let first = patient(&app, "First clinical patient").await;
    let second = patient(&app, "Second clinical patient").await;
    for (patient_id, body) in [
        (first, "Review jaw discomfort"),
        (second, "Private jaw note"),
        (first, "Routine examination"),
    ] {
        assert_eq!(
            request(
                &app,
                "POST",
                "/api/notes",
                json!({"patient_id":patient_id,"body":body})
            )
            .await
            .0,
            StatusCode::CREATED
        );
    }
    let uri = format!("/api/patients/{first}/clinical-history");
    let (_, history) = request(&app, "GET", &format!("{uri}?kind=notes&q=jaw"), json!(null)).await;
    assert_eq!(history["total"], 1);
    assert_eq!(
        history["events"][0]["record"]["body"],
        "Review jaw discomfort"
    );
    let (_, page) = request(&app, "GET", &format!("{uri}?limit=1&offset=1"), json!(null)).await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["events"].as_array().unwrap().len(), 1);
    let (_, past) = request(
        &app,
        "GET",
        &format!("{uri}?date_to=2000-01-01"),
        json!(null),
    )
    .await;
    assert_eq!(past["total"], 0);
    for query in [
        "kind=ledger",
        "limit=0",
        "date_from=2026-02-02&date_to=2026-01-01",
    ] {
        assert_eq!(
            request(&app, "GET", &format!("{uri}?{query}"), json!(null))
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[tokio::test]
async fn clinical_print_snapshot_is_complete_filtered_and_clinical_only() {
    let app = test_app();
    let pid = patient(&app, "Printed patient").await;
    let other = patient(&app, "Other patient").await;
    for n in 0..27 {
        request(
            &app,
            "POST",
            "/api/notes",
            json!({"patient_id":pid,"body":format!("Printable note {n}")}),
        )
        .await;
    }
    request(
        &app,
        "POST",
        "/api/notes",
        json!({"patient_id":other,"body":"PRIVATE_OTHER_PATIENT"}),
    )
    .await;
    request(
        &app,
        "POST",
        "/api/procedures",
        json!({"patient_id":pid,"code":"FIX","description":"Planned care","fee_cents":99999}),
    )
    .await;
    let uri = format!("/api/patients/{pid}/clinical-history/print");
    let (status, snapshot) = request(&app, "GET", &uri, json!(null)).await;
    assert_eq!(status, StatusCode::OK, "{snapshot}");
    assert_eq!(snapshot["total"], 28);
    assert_eq!(snapshot["events"].as_array().unwrap().len(), 28);
    assert_eq!(snapshot["patient"]["id"], pid);
    assert_eq!(snapshot["patient"].as_object().unwrap().len(), 3);
    assert!(!snapshot.to_string().contains("PRIVATE_OTHER_PATIENT"));
    assert!(!snapshot.to_string().contains("fee_cents"));
    assert!(!snapshot.to_string().contains("99999"));
    let (_, filtered) = request(
        &app,
        "GET",
        &format!("{uri}?kind=notes&q=Printable%20note%2026"),
        json!(null),
    )
    .await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["filters"]["kind"], "notes");
    let (_, past) = request(
        &app,
        "GET",
        &format!("{uri}?date_to=2000-01-01"),
        json!(null),
    )
    .await;
    assert_eq!(past["total"], 0);
    for query in [
        "limit=25",
        "offset=0",
        "kind=ledger",
        "date_from=invalid",
        "date_from=2026-02-01&date_to=2026-01-01",
    ] {
        assert_eq!(
            request(&app, "GET", &format!("{uri}?{query}"), json!(null))
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(
        request(
            &app,
            "GET",
            "/api/patients/999999/clinical-history/print",
            json!(null)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn claims_allow_secondary_plan_but_reject_duplicate_same_plan() {
    let app = test_app();
    let pid = patient(&app, "Multi-plan patient").await;
    let (_, procedure) = request(
        &app,
        "POST",
        "/api/procedures",
        json!({"patient_id":pid,"code":"DEMO","description":"Example treatment","fee_cents":10000}),
    )
    .await;
    assert_eq!(
        request(
            &app,
            "POST",
            &format!("/api/procedures/{}/complete", procedure["id"]),
            json!({})
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut claims = Vec::new();
    for priority in [1, 12] {
        let (_, plan) = request(
            &app,
            "POST",
            "/api/insurance_plans",
            json!({"carrier":format!("Carrier {priority}"),"plan_name":"Example plan"}),
        )
        .await;
        let enrollment_body = json!({"patient_id":pid,"plan_id":plan["id"],"subscriber_name":"Member","subscriber_id":format!("S{priority}"),"priority":priority,"effective_date":"2020-01-01"});
        let (status, enrollment) =
            request(&app, "POST", "/api/enrollments", enrollment_body.clone()).await;
        assert_eq!(status, StatusCode::CREATED, "{enrollment}");
        assert_eq!(
            request(&app, "POST", "/api/enrollments", enrollment_body)
                .await
                .0,
            StatusCode::CONFLICT
        );
        let payload = json!({"patient_id":pid,"enrollment_id":enrollment["id"],"procedure_ids":[procedure["id"]]});
        let (status, claim) = request(&app, "POST", "/api/claims/create", payload.clone()).await;
        assert_eq!(status, StatusCode::CREATED, "{claim}");
        assert_eq!(
            claim["plan_snapshot"]["carrier"],
            format!("Carrier {priority}")
        );
        assert_eq!(claim["priority"], priority);
        assert_eq!(
            request(&app, "POST", "/api/claims/create", payload.clone())
                .await
                .0,
            StatusCode::CONFLICT
        );
        if priority == 1 {
            assert_eq!(
                request(
                    &app,
                    "PUT",
                    &format!("/api/claims/{}/status", claim["id"]),
                    json!({"status":"void"})
                )
                .await
                .0,
                StatusCode::OK
            );
            assert_eq!(
                request(&app, "POST", "/api/claims/create", payload).await.0,
                StatusCode::CREATED
            );
        }
        claims.push(claim);
    }
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(claims.len(), 2);
}

#[tokio::test]
async fn claims_require_enrollment_coverage_on_service_date() {
    let app = test_app();
    let pid = patient(&app, "Coverage dates").await;
    let (_, plan) = request(
        &app,
        "POST",
        "/api/insurance_plans",
        json!({"carrier":"Carrier","plan_name":"Plan"}),
    )
    .await;
    let (_,enrollment)=request(&app,"POST","/api/enrollments",json!({"patient_id":pid,"plan_id":plan["id"],"subscriber_name":"Member","subscriber_id":"S","effective_date":"2020-01-01","end_date":"2020-12-31"})).await;
    let (_, procedure) = request(
        &app,
        "POST",
        "/api/procedures",
        json!({"patient_id":pid,"code":"DEMO","description":"Example","fee_cents":100}),
    )
    .await;
    request(
        &app,
        "POST",
        &format!("/api/procedures/{}/complete", procedure["id"]),
        json!({}),
    )
    .await;
    for day in ["2019-12-31", "2021-01-01", "2999-01-01"] {
        assert_eq!(request(&app,"POST","/api/claims/create",json!({"patient_id":pid,"enrollment_id":enrollment["id"],"procedure_ids":[procedure["id"]],"service_date":day})).await.0,StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(request(&app,"POST","/api/claims/create",json!({"patient_id":pid,"enrollment_id":enrollment["id"],"procedure_ids":[procedure["id"]],"service_date":"2020-12-31"})).await.0,StatusCode::CREATED);
}

#[tokio::test]
async fn same_plan_distinct_subscribers_are_separate_coverages() {
    let app = test_app();
    let pid = patient(&app, "Dual subscriber coverage").await;
    let (_, plan) = request(
        &app,
        "POST",
        "/api/insurance_plans",
        json!({"carrier":"Carrier","plan_name":"Shared plan"}),
    )
    .await;
    let (_, procedure) = request(
        &app,
        "POST",
        "/api/procedures",
        json!({"patient_id":pid,"code":"DEMO","description":"Example","fee_cents":100}),
    )
    .await;
    request(
        &app,
        "POST",
        &format!("/api/procedures/{}/complete", procedure["id"]),
        json!({}),
    )
    .await;
    for priority in [1, 2] {
        let (status,enrollment)=request(&app,"POST","/api/enrollments",json!({"patient_id":pid,"plan_id":plan["id"],"subscriber_name":format!("Subscriber {priority}"),"subscriber_id":format!("ID{priority}"),"priority":priority,"effective_date":"2020-01-01"})).await;
        assert_eq!(status, StatusCode::CREATED, "{enrollment}");
        let payload = json!({"patient_id":pid,"enrollment_id":enrollment["id"],"procedure_ids":[procedure["id"]]});
        assert_eq!(
            request(&app, "POST", "/api/claims/create", payload.clone())
                .await
                .0,
            StatusCode::CREATED
        );
        assert_eq!(
            request(&app, "POST", "/api/claims/create", payload).await.0,
            StatusCode::CONFLICT
        );
    }
}

async fn authenticated_request(
    app: &Router,
    token: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}
#[tokio::test]
async fn protected_roles_redact_patient_data_and_block_indirect_completion() {
    let c = Connection::open_in_memory().unwrap();
    init(&c).unwrap_or_else(|e| panic!("{}", e.1));
    let db = Arc::new(Mutex::new(c));
    let app = auth::protect(super::app(db.clone()), db);
    let (_,setup)=request(&app,"POST","/api/auth/bootstrap",json!({"username":"admin","display_name":"Admin","password":"Fictional-only-passphrase-901!"})).await;
    let admin = setup["token"].as_str().unwrap();
    let (_, p) = authenticated_request(
        &app,
        admin,
        "POST",
        "/api/patients",
        json!({"name":"Patient","medical_alerts":"Sensitive alert","notes":"Private history"}),
    )
    .await;
    let pid = p["id"].as_i64().unwrap();
    let (_, procedure) = authenticated_request(
        &app,
        admin,
        "POST",
        "/api/procedures",
        json!({"patient_id":pid,"code":"DEMO","description":"Example","fee_cents":5000}),
    )
    .await;
    let (_,appointment)=authenticated_request(&app,admin,"POST","/api/appointments",json!({"patient_id":pid,"start":"2099-01-01T10:00","end":"2099-01-01T11:00","procedure_ids":[procedure["id"]]})).await;
    for role in ["receptionist", "billing", "read_only"] {
        assert_eq!(authenticated_request(&app,admin,"POST","/api/staff",json!({"username":role,"display_name":role,"role":role,"password":"Fictional-only-passphrase-902!"})).await.0,StatusCode::CREATED);
        let (_, login) = request(
            &app,
            "POST",
            "/api/auth/login",
            json!({"username":role,"password":"Fictional-only-passphrase-902!"}),
        )
        .await;
        let token = login["token"].as_str().unwrap();
        let (_, state) = authenticated_request(&app, token, "GET", "/api/state", json!(null)).await;
        assert!(state["audit"].as_array().unwrap().is_empty());
        assert_eq!(
            authenticated_request(&app, token, "GET", "/api/backup", json!(null))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            authenticated_request(
                &app,
                token,
                "POST",
                "/api/notes",
                json!({"patient_id":pid,"body":"Unauthorized"})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        if role != "billing" {
            assert_eq!(
                authenticated_request(&app, token, "POST", "/api/refunds/create", json!({}))
                    .await
                    .0,
                StatusCode::FORBIDDEN
            );
        }
        if role != "read_only" {
            assert!(state["patients"][0].get("medical_alerts").is_none());
            let (status, changed) = authenticated_request(
                &app,
                token,
                "PUT",
                &format!("/api/patients/{pid}"),
                json!({"phone":"555-0100"}),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert!(changed.get("notes").is_none());
            assert_eq!(
                authenticated_request(
                    &app,
                    token,
                    "PUT",
                    &format!("/api/patients/{pid}"),
                    json!({"notes":"Overwrite"})
                )
                .await
                .0,
                StatusCode::FORBIDDEN
            );
        }
        if role == "billing" {
            let (_, family) = authenticated_request(
                &app,
                token,
                "GET",
                &format!("/api/patients/{pid}/family"),
                json!(null),
            )
            .await;
            assert!(family["guarantor"].get("medical_alerts").is_none());
            assert!(family["members"][0].get("notes").is_none());
        }
        if role == "receptionist" {
            assert_eq!(
                authenticated_request(
                    &app,
                    token,
                    "PUT",
                    &format!("/api/appointments/{}", appointment["id"]),
                    json!({"status":" completed "})
                )
                .await
                .0,
                StatusCode::FORBIDDEN
            );
        }
    }
    let (_, state) = authenticated_request(&app, admin, "GET", "/api/state", json!(null)).await;
    assert!(state["ledger"].as_array().unwrap().is_empty());
    assert_eq!(state["procedures"][0]["status"], "planned");
    assert_eq!(state["patients"][0]["notes"], "Private history");
    assert!(
        state["audit"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["action"] == "update" && a["actor_name"] == "billing")
    );
}

#[tokio::test]
async fn recall_scheduling_cancellation_and_completion_are_atomic() {
    let app = test_app();
    let pid = patient(&app, "Recall patient").await;
    let (_, procedure) = request(
        &app,
        "POST",
        "/api/procedures",
        json!({"patient_id":pid,"code":"DEMO","description":"Recall care","fee_cents":10000}),
    )
    .await;
    let (status,recall)=request(&app,"POST","/api/recalls",json!({"patient_id":pid,"kind":"Hygiene","due_date":"2026-01-01","interval_months":6,"procedure_ids":[procedure["id"]],"status":"completed","appointment_id":999})).await;
    assert_eq!(status, StatusCode::CREATED, "{recall}");
    assert_eq!(recall["status"], "due");
    assert!(recall["appointment_id"].is_null());
    let id = recall["id"].as_i64().unwrap();
    let uri = format!("/api/recalls/{id}/schedule");
    let (_,booked)=request(&app,"POST",&uri,json!({"revision":1,"start":"2099-01-01T09:00","end":"2099-01-01T10:00","provider":"Dr A","operatory":"Room A"})).await;
    assert_eq!(booked["recall"]["status"], "scheduled");
    assert_eq!(
        booked["appointment"]["procedure_ids"],
        json!([procedure["id"]])
    );
    let appointment_id = booked["appointment"]["id"].as_i64().unwrap();
    let appointment_uri = format!("/api/appointments/{appointment_id}");
    assert_eq!(
        request(
            &app,
            "PUT",
            &appointment_uri,
            json!({"expected_appointment":booked["appointment"],"procedure_ids":[]})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (status, cancelled) = request(
        &app,
        "PUT",
        &appointment_uri,
        json!({"expected_appointment":booked["appointment"],"status":"cancelled"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(
        request(
            &app,
            "PUT",
            &appointment_uri,
            json!({"expected_appointment":cancelled,"status":"scheduled"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["recalls"][0]["status"], "due");
    let rev = state["recalls"][0]["revision"].clone();
    let (status,booked)=request(&app,"POST",&uri,json!({"revision":rev,"start":"2099-01-01T09:00","end":"2099-01-01T10:00","provider":"Dr A","operatory":"Room A"})).await;
    assert_eq!(status, StatusCode::OK, "{booked}");
    let appointment_uri = format!("/api/appointments/{}", booked["appointment"]["id"]);
    let (status, completed) = request(
        &app,
        "PUT",
        &appointment_uri,
        json!({"expected_appointment":booked["appointment"],"status":"completed"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{completed}");
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(state["recalls"].as_array().unwrap().len(), 2);
    assert_eq!(state["recalls"][0]["status"], "completed");
    assert_eq!(state["recalls"][1]["status"], "due");
    assert_eq!(state["recalls"][1]["previous_recall_id"], id);
    assert!(
        state["recalls"][1]["procedure_ids"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        state["recalls"][1]["due_date"],
        Local::now()
            .date_naive()
            .checked_add_months(chrono::Months::new(6))
            .unwrap()
            .to_string()
    );
    assert_eq!(
        request(
            &app,
            "PUT",
            &appointment_uri,
            json!({"expected_appointment":completed,"status":"completed"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn failed_recall_booking_does_not_consume_recall_or_create_appointment() {
    let app = test_app();
    let pid = patient(&app, "Recall conflict").await;
    request(
        &app,
        "POST",
        "/api/appointments",
        json!({"patient_id":pid,"start":"2099-01-01T09:00","end":"2099-01-01T10:00"}),
    )
    .await;
    let (_, recall) = request(
        &app,
        "POST",
        "/api/recalls",
        json!({"patient_id":pid,"kind":"Exam","due_date":"2026-01-01"}),
    )
    .await;
    assert_eq!(request(&app,"POST",&format!("/api/recalls/{}/schedule",recall["id"]),json!({"revision":1,"start":"2099-01-01T09:00","end":"2099-01-01T10:00","provider":"Dr. Morgan","operatory":"Room 1"})).await.0,StatusCode::CONFLICT);
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["appointments"].as_array().unwrap().len(), 1);
    assert_eq!(state["recalls"][0]["status"], "due");
    assert_eq!(state["recalls"][0]["revision"], 1);
    assert_eq!(
        request(
            &app,
            "PUT",
            &format!("/api/recalls/{}", recall["id"]),
            json!({"revision":0,"status":"disabled"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn refunds_cannot_be_forged_or_released_through_allocation_endpoints() {
    let app = test_app();
    let pid = patient(&app, "Refund patient").await;
    let (_, payment) = request(
        &app,
        "POST",
        "/api/ledger",
        json!({"patient_id":pid,"kind":"payment","amount_cents":10000,"description":"Cash"}),
    )
    .await;
    let payload = json!({"patient_id":pid,"payment_id":payment["id"],"amount_cents":4000,"reason":"Overpayment returned","reference":"Cash refund","request_id":"test-refund-request-001"});
    let (status, refund) = request(&app, "POST", "/api/refunds/create", payload.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{refund}");
    let (status, replay) = request(&app, "POST", "/api/refunds/create", payload).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(refund["id"], replay["id"]);
    assert_eq!(
        request(
            &app,
            "POST",
            &format!("/api/allocations/{}/reverse", refund["allocation_id"]),
            json!({"reason":"Try releasing refunded funds"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/ledger",
            json!({"patient_id":pid,"kind":" refund ","amount_cents":100,"description":"Forged"})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        request(&app, "POST", "/api/refunds", refund.clone())
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(request(&app,"POST","/api/allocations/create",json!({"patient_id":pid,"credit_id":payment["id"],"charge_id":refund["refund_ledger_id"],"amount_cents":1,"system_kind":"refund"})).await.0,StatusCode::UNPROCESSABLE_ENTITY);
    let (_, summary) = request(
        &app,
        "GET",
        &format!("/api/patients/{pid}/account"),
        json!(null),
    )
    .await;
    assert_eq!(summary["balance_cents"], -6000);
    assert_eq!(summary["unallocated_credits"][0]["unallocated_cents"], 6000);
    assert!(
        summary["outstanding_charges"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn refund_receipt_failure_rolls_back_ledger_allocations_and_audit() {
    let c = Connection::open_in_memory().unwrap();
    init(&c).unwrap_or_else(|e| panic!("{}", e.1));
    let p = insert(&c, "patients", json!({"name":"Refund rollback"}))
        .unwrap_or_else(|e| panic!("{}", e.1));
    let payment = insert(
        &c,
        "ledger",
        json!({"patient_id":p["id"],"kind":"payment","amount_cents":10000,"description":"Cash"}),
    )
    .unwrap_or_else(|e| panic!("{}", e.1));
    let before = c
        .query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
        .unwrap();
    c.execute_batch("CREATE TRIGGER fail_refund BEFORE INSERT ON records WHEN NEW.kind='refunds' BEGIN SELECT RAISE(ABORT,'Injected receipt failure'); END;").unwrap();
    let db = Arc::new(Mutex::new(c));
    let app = super::app(db.clone());
    let (status,_)=request(&app,"POST","/api/refunds/create",json!({"patient_id":p["id"],"payment_id":payment["id"],"amount_cents":4000,"reason":"Test failure","request_id":"test-refund-rollback-001"})).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let c = db.lock().unwrap();
    assert_eq!(
        list(&c, "ledger")
            .unwrap_or_else(|e| panic!("{}", e.1))
            .len(),
        1
    );
    assert!(
        list(&c, "allocations")
            .unwrap_or_else(|e| panic!("{}", e.1))
            .is_empty()
    );
    assert!(
        list(&c, "refunds")
            .unwrap_or_else(|e| panic!("{}", e.1))
            .is_empty()
    );
    assert_eq!(
        c.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        before
    );
}

#[tokio::test]
async fn explicit_provider_is_snapshotted_and_referenced_name_cannot_change() {
    let app = test_app();
    let pat = patient(&app, "Provider test").await;
    let (_, provider) = request(
        &app,
        "POST",
        "/api/providers",
        json!({"name":"Dr Source","abbreviation":"SRC"}),
    )
    .await;
    let (_, procedure)=request(&app,"POST","/api/procedures",json!({"patient_id":pat,"code":"DEMO","description":"Provider treatment","fee_cents":9000,"provider":"Dr Source"})).await;
    assert_eq!(
        request(
            &app,
            "PUT",
            &format!("/api/providers/{}", provider["id"]),
            json!({"name":"Changed"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(request(&app,"POST","/api/ledger",json!({"patient_id":pat,"kind":"adjustment","amount_cents":100,"description":"Invalid provider","provider":"Unknown"})).await.0,StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        request(
            &app,
            "POST",
            &format!("/api/procedures/{}/complete", procedure["id"]),
            json!({})
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["ledger"][0]["provider"], "Dr Source");
    assert_eq!(
        request(
            &app,
            "PUT",
            &format!("/api/procedures/{}", procedure["id"]),
            json!({"provider":""})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn patient_match_search_pages_excludes_self_and_never_creates_records() {
    let app = test_app();
    let mut ids = Vec::new();
    for _ in 0..23 {
        ids.push(patient(&app, "Same Name").await);
    }
    let (status, first) = request(
        &app,
        "POST",
        "/api/patients/matches",
        json!({"name":"same name","exclude_id":ids[0]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["total"], 22);
    assert_eq!(first["items"].as_array().unwrap().len(), 20);
    assert_eq!(first["next_offset"], 20);
    let (_, last) = request(
        &app,
        "POST",
        "/api/patients/matches",
        json!({"name":"same name","exclude_id":ids[0],"offset":20}),
    )
    .await;
    assert_eq!(last["items"].as_array().unwrap().len(), 2);
    assert!(last["next_offset"].is_null());
    assert!(last["items"][0]["id"].as_i64().unwrap() > first["items"][19]["id"].as_i64().unwrap());
    let (_, empty) = request(
        &app,
        "POST",
        "/api/patients/matches",
        json!({"dob":"2000-01-01","phone":"---"}),
    )
    .await;
    assert_eq!(empty["total"], 0);
    let (status, _) = request(
        &app,
        "POST",
        "/api/patients/matches",
        json!({"dob":"not-a-date"}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, all) = request(
        &app,
        "POST",
        "/api/patients/matches",
        json!({"name":"Same Name"}),
    )
    .await;
    assert_eq!(all["total"], 23);
}

#[tokio::test]
async fn guarded_appointment_edit_rejects_stale_snapshots_without_history_or_charge() {
    let app = test_app();
    let pid = patient(&app, "Concurrent visit").await;
    let (status, procedure) = request(&app, "POST", "/api/procedures", json!({"patient_id":pid,"code":"DEMO","description":"Guarded visit treatment","fee_cents":12500})).await;
    assert_eq!(status, StatusCode::CREATED, "{procedure}");
    let (status,first)=request(&app,"POST","/api/appointments",json!({"patient_id":pid,"start":"2026-10-15T09:00","end":"2026-10-15T10:00","provider":"A","operatory":"A","reason":"Original","status":"scheduled","procedure_ids":[procedure["id"]]})).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let uri = format!("/api/appointments/{}/edit", first["id"]);
    let (status, changed) = request(
        &app,
        "POST",
        &uri,
        json!({"expected_appointment":first,"reason":"Changed by another editor"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert!(changed.get("expected_appointment").is_none());
    let history_uri = format!(
        "/api/patients/{pid}/appointment-history/{}/changes",
        first["id"]
    );
    let (_, before) = request(&app, "GET", &history_uri, json!(null)).await;
    for (method, endpoint) in [
        ("POST", uri.clone()),
        ("PUT", format!("/api/appointments/{}", first["id"])),
    ] {
        let (status, error) = request(
            &app,
            method,
            &endpoint,
            json!({"expected_appointment":first,"status":"completed"}),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{method}: {error}");
    }
    let (_, after) = request(&app, "GET", &history_uri, json!(null)).await;
    assert_eq!(before, after);
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert!(state["ledger"].as_array().unwrap().is_empty());
    assert_eq!(state["procedures"][0], procedure);
    assert_eq!(state["appointments"][0], changed);
    assert_eq!(
        request(&app, "POST", &uri, json!({"reason":"Missing precondition"}))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (status, latest) = request(
        &app,
        "POST",
        &uri,
        json!({"expected_appointment":changed,"start":"2026-10-16T09:00","end":"2026-10-16T10:00"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{latest}");
    assert_eq!(latest["reason"], "Changed by another editor");
}

#[tokio::test]
async fn every_appointment_edit_requires_a_valid_current_snapshot() {
    let app = test_app();
    let pid = patient(&app, "Required snapshot").await;
    let (status, mut current) = request(
        &app,
        "POST",
        "/api/appointments",
        appointment(pid, "A", "1", "09:00", "10:00"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    for (method, endpoint) in [
        ("POST", format!("/api/appointments/{}/edit", current["id"])),
        ("PUT", format!("/api/appointments/{}", current["id"])),
    ] {
        let (_, before) = request(&app, "GET", "/api/state", json!(null)).await;
        for patch in [
            json!({"priority":"asap"}),
            json!({"expected_appointment":null}),
            json!({"expected_appointment":"invalid"}),
            json!({"expected_appointment":[]}),
            json!({"expected_appointment":true}),
            json!({"expected_appointment":12}),
        ] {
            let (status, error) = request(&app, method, &endpoint, patch).await;
            assert_eq!(
                status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{method}: {error}"
            );
        }
        assert_eq!(
            request(
                &app,
                method,
                &endpoint,
                json!({"expected_appointment":{},"status":"cancelled"})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
        let (_, after) = request(&app, "GET", "/api/state", json!(null)).await;
        assert_eq!(
            before, after,
            "Rejected edits must leave all records and audit unchanged"
        );
        let (status, saved) = request(&app, method, &endpoint, json!({"expected_appointment":current,"priority":if current["priority"]=="asap" {"normal"} else {"asap"}})).await;
        assert_eq!(status, StatusCode::OK, "{method}: {saved}");
        assert!(saved.get("expected_appointment").is_none());
        assert_eq!(
            request(
                &app,
                method,
                &endpoint,
                json!({"expected_appointment":current,"reason":"Stale priority"})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
        current = saved;
    }
}

#[tokio::test]
async fn appointment_editor_detects_confirmation_attendance_and_reschedule_changes() {
    let app = test_app();
    let pid = patient(&app, "Cross-workflow edit").await;
    let (_, first) = request(
        &app,
        "POST",
        "/api/appointments",
        appointment(pid, "A", "1", "09:00", "10:00"),
    )
    .await;
    let base = format!("/api/appointments/{}", first["id"]);
    let mut current = first;
    for (endpoint, patch) in [
        (
            format!("{base}/confirmation"),
            json!({"revision":0,"expected_start":current["start"],"confirmation":"confirmed","channel":"phone","note":"Patient confirmed"}),
        ),
        (
            format!("{base}/edit"),
            json!({"start":"2026-10-13T09:00","end":"2026-10-13T10:00"}),
        ),
        (
            format!("{base}/attendance"),
            json!({"revision":0,"action":"arrive"}),
        ),
    ] {
        let mut patch = patch;
        if endpoint.ends_with("/edit") {
            patch["expected_appointment"] = current.clone();
        }
        let (status, saved) = request(&app, "POST", &endpoint, patch).await;
        assert_eq!(status, StatusCode::OK, "{endpoint}: {saved}");
        let (_, before) = request(&app, "GET", "/api/state", json!(null)).await;
        for (method, endpoint) in [("PUT", base.clone()), ("POST", format!("{base}/edit"))] {
            assert_eq!(
                request(
                    &app,
                    method,
                    &endpoint,
                    json!({"expected_appointment":current,"reason":"Stale editor"})
                )
                .await
                .0,
                StatusCode::CONFLICT
            );
        }
        let (_, after) = request(&app, "GET", "/api/state", json!(null)).await;
        assert_eq!(before, after);
        current = saved;
    }
    let (status, final_visit) = request(
        &app,
        "PUT",
        &base,
        json!({"expected_appointment":current,"reason":"Reviewed all changes"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{final_visit}");
    assert!(final_visit["arrived_at"].is_string());
    assert_eq!(final_visit["confirmation"], "unconfirmed");
}

#[tokio::test]
async fn legacy_secondary_defaults_do_not_fabricate_history_and_action_snapshots_are_editable() {
    let c = Connection::open_in_memory().unwrap();
    init(&c).unwrap_or_else(|e| panic!("{}", e.1));
    let p = insert(&c, "patients", json!({"name":"Legacy secondary fixture"}))
        .unwrap_or_else(|e| panic!("{}", e.1));
    let a = insert(
        &c,
        "appointments",
        appointment(p["id"].as_i64().unwrap(), "A", "1", "09:00", "10:00"),
    )
    .unwrap_or_else(|e| panic!("{}", e.1));
    let id = a["id"].as_i64().unwrap();
    let db = Arc::new(Mutex::new(c));
    let strip_optional = || {
        let c = db.lock().unwrap();
        c.execute("UPDATE records SET data=json_remove(data,'$.secondary_provider','$.is_hygiene','$.is_mirrored') WHERE kind='appointments' AND id=?",[id]).unwrap();
    };
    strip_optional();
    let app = app(db.clone());
    let uri = format!("/api/appointments/{id}");
    let history_uri = format!("/api/patients/{}/appointment-history/{id}/changes", p["id"]);
    let (_, before) = request(&app, "GET", &history_uri, json!(null)).await;
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    let (status, current) = request(
        &app,
        "PUT",
        &uri,
        json!({"expected_appointment":state["appointments"][0]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(
        request(&app, "GET", &history_uri, json!(null)).await.1,
        before
    );
    for action in ["confirmation", "attendance"] {
        strip_optional();
        let body = if action == "confirmation" {
            json!({"revision":0,"expected_start":a["start"],"confirmation":"confirmed","channel":"phone","note":"Confirmed"})
        } else {
            json!({"revision":0,"action":"arrive"})
        };
        let (status, snapshot) = request(&app, "POST", &format!("{uri}/{action}"), body).await;
        assert_eq!(status, StatusCode::OK, "{snapshot}");
        assert_eq!(snapshot["secondary_provider"], "");
        assert_eq!(snapshot["is_hygiene"], false);
        assert_eq!(snapshot["is_mirrored"], false);
        let (status, saved) = request(
            &app,
            "PUT",
            &uri,
            json!({"expected_appointment":snapshot,"reason":format!("Reviewed {action}")}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
    }
}

#[tokio::test]
async fn provider_pattern_edits_are_guarded_and_do_not_silently_resize_or_post_charges() {
    let app = test_app();
    let pid = patient(&app, "Pattern editor").await;
    let mut seconds = appointment(pid, "Dr A", "Room 1", "07:00:00", "07:10:59");
    seconds["pattern"] = json!("XX");
    assert_eq!(
        request(&app, "POST", "/api/appointments", seconds.clone())
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    seconds["start"] = json!("2026-10-12T07:00:30");
    seconds["end"] = json!("2026-10-12T07:10:30");
    let (status, aligned) = request(&app, "POST", "/api/appointments", seconds).await;
    assert_eq!(status, StatusCode::CREATED, "{aligned}");
    let (_,procedure)=request(&app,"POST","/api/procedures",json!({"patient_id":pid,"code":"DEMO","description":"Patterned care","provider":"Hyg B","fee_cents":12500})).await;
    let mut input = appointment(pid, "Dr A", "Room 1", "09:00", "10:00");
    input["secondary_provider"] = json!("Hyg B");
    input["pattern"] = json!("XXXXXX//////");
    input["pattern_secondary"] = json!("//////XXXXXX");
    input["procedure_ids"] = json!([procedure["id"]]);
    let (status, visit) = request(&app, "POST", "/api/appointments", input).await;
    assert_eq!(status, StatusCode::CREATED, "{visit}");
    let uri = format!("/api/appointments/{}/edit", visit["id"]);
    let (status, changed) = request(
        &app,
        "POST",
        &uri,
        json!({"expected_appointment":visit,"pattern":"///XXX//////"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let history_uri = format!(
        "/api/patients/{pid}/appointment-history/{}/changes",
        visit["id"]
    );
    let (_, history) = request(&app, "GET", &history_uri, json!(null)).await;
    assert_eq!(history["events"].as_array().unwrap().len(), 2);
    assert_eq!(history["events"][0]["after"]["pattern"], "///XXX//////");
    for (body, expected) in [
        (
            json!({"expected_appointment":visit,"status":"completed"}),
            StatusCode::CONFLICT,
        ),
        (
            json!({"expected_appointment":changed,"end":"2026-10-12T09:30"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"expected_appointment":changed,"pattern":" XXXXXXXXXXXX "}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"expected_appointment":changed,"pattern_secondary":null}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        assert_eq!(request(&app, "POST", &uri, body).await.0, expected);
    }
    let (_, after_history) = request(&app, "GET", &history_uri, json!(null)).await;
    assert_eq!(after_history, history);
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(
        state["appointments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == changed["id"])
            .unwrap(),
        &changed
    );
    assert_eq!(state["procedures"][0]["status"], "planned");
    assert!(state["ledger"].as_array().unwrap().is_empty());
    let (status, completed) = request(
        &app,
        "POST",
        &uri,
        json!({"expected_appointment":changed,"status":"completed"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{completed}");
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(state["ledger"][0]["provider"], "Hyg B");
    assert_eq!(state["ledger"][0]["amount_cents"], 12500);
}

#[tokio::test]
async fn mirrored_appointment_history_and_completion_use_one_canonical_visit() {
    let app = test_app();
    let pid = patient(&app, "Mirrored completion").await;
    let (_,procedure)=request(&app,"POST","/api/procedures",json!({"patient_id":pid,"code":"DEMO","description":"Assigned hygiene care","provider":"Hyg B","fee_cents":12500})).await;
    let mut body = appointment(pid, "Dr A", "Hygiene room", "09:00", "10:00");
    body["secondary_provider"] = json!("Hyg B");
    body["is_hygiene"] = json!(true);
    body["is_mirrored"] = json!(true);
    body["procedure_ids"] = json!([procedure["id"]]);
    let (status, visit) = request(&app, "POST", "/api/appointments", body).await;
    assert_eq!(status, StatusCode::CREATED, "{visit}");
    let (_, history) = request(
        &app,
        "GET",
        &format!("/api/patients/{pid}/appointment-history?provider=Hyg%20B"),
        json!(null),
    )
    .await;
    assert_eq!(history["total"], 1);
    assert_eq!(history["visits"][0]["secondary_provider"], "Hyg B");
    let uri = format!("/api/appointments/{}/edit", visit["id"]);
    let (status, completed) = request(
        &app,
        "POST",
        &uri,
        json!({"expected_appointment":visit,"status":"completed"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{completed}");
    assert_eq!(
        request(
            &app,
            "POST",
            &uri,
            json!({"expected_appointment":completed,"status":"completed"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (_, state) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(state["appointments"].as_array().unwrap().len(), 1);
    assert_eq!(state["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(state["ledger"][0]["amount_cents"], 12500);
    assert_eq!(state["ledger"][0]["provider"], "Hyg B");
    assert_eq!(state["procedures"][0]["provider"], "Hyg B");
    let (_, changes) = request(
        &app,
        "GET",
        &format!(
            "/api/patients/{pid}/appointment-history/{}/changes",
            visit["id"]
        ),
        json!(null),
    )
    .await;
    assert_eq!(changes["events"].as_array().unwrap().len(), 2);
    assert_eq!(changes["events"][0]["after"]["secondary_provider"], "Hyg B");
    assert_eq!(changes["events"][0]["after"]["is_mirrored"], true);
}

// Compatibility fixtures for the dependency migration. All values are synthetic.
#[test]
fn sha256_hex_matches_fixed_vectors_and_legacy_lowercase_format() {
    assert_eq!(
        sha256_hex("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn argon2_hash_from_independent_reference_implementation_still_verifies() {
    use argon2::{
        Argon2,
        password_hash::{PasswordVerifier, phc::PasswordHash},
    };
    // Produced by the reference C `argon2` tool with synthetic input, not by this crate.
    let stored = "$argon2id$v=19$m=16384,t=2,p=1$c3ludGhldGljc2FsdDAx$ybapuruWpMmxpzGPl4NWzoP+JbqaOgtEd/nPNj/yx88";
    let parsed = PasswordHash::new(stored).unwrap();
    assert!(
        Argon2::default()
            .verify_password(b"synthetic-passphrase-1", &parsed)
            .is_ok()
    );
    assert!(
        Argon2::default()
            .verify_password(b"synthetic-passphrase-2", &parsed)
            .is_err()
    );
}

mod care;
mod case_decisions;
mod case_estimates;

mod access;
mod acknowledge;
mod acquisition;
mod activation;
mod activity;
mod aftercare;
mod agreements;
mod answers;
mod ar_tasks;
mod arch_presentations;
mod assets;
mod attachment_advice;
mod attachment_retry;
mod attachments;
mod balances;
mod benefits;
mod booking;
mod books;
mod calendar;
mod callbacks;
mod campaign_delivery;
mod campaign_tracking;
mod campaigns;
mod canals;
mod capture;
mod care_import;
mod cashier;
mod catalog;
mod categories;
mod ccd;
mod chairside;
mod changes;
mod claim_275;
mod closures;
mod cob;
mod compare_openings;
mod compensation;
mod consents;
mod consolidation;
mod consult_packet;
mod consult_services;
mod consults;
mod contracts;
mod conversations;
mod copays;
mod copies;
mod coverage_intake;
mod coverage_visits;
mod credits;
mod cycles;
mod dentition;
mod departures;
mod diagnosis;
mod dicom;
mod discounts;
mod documentation;
mod duplicates;
mod eligibility;
mod endo;
mod endo_handoff;
mod endo_review;
mod era;
mod estimate_files;
mod evidence;
mod exchange;
mod factor;
mod family_statements;
mod fee_tools;
mod feedback;
mod fhir_document;
mod financing;
mod form_conditions;
mod form_receipts;
mod groups;
mod home_offices;
mod households;
mod implants;
mod inbound_files;
mod income;
mod incoming;
mod incoming_summary;
mod inquiries;
mod insights;
mod installments;
mod instrument_labels;
mod instrument_trace;
mod instrument_visits;
mod instruments;
mod insurance_cards;
mod intake;
mod intake_comparison;
mod intake_prefill;
mod invitations;
mod joint_quotes;
mod lab_bills;
mod lab_tracking;
mod labwork;
mod late_fees;
mod letters;
mod limits;
mod location_coverage;
mod mailbox;
mod mailing;
mod manager;
mod marketing;
mod medical;
mod member_benefits;
mod member_end;
mod member_offers;
mod member_pricing;
mod member_register;
mod memberships;
mod migration;
mod monitor;
mod notation;
mod notes;
mod notices;
mod office;
mod office_calls;
mod office_picker;
mod openings;
mod operative;
mod ortho;
mod ortho_billing;
mod ortho_claims;
mod outside_review;
mod overlays;
mod packet_languages;
mod packets;
mod pathology;
mod pathology_contact;
mod pathology_handoff;
mod pathology_results;
mod patient_lists;
mod pay_periods;
mod payer_benefits;
mod payers;
mod payment_requests;
mod perio_paths;
mod permissions;
mod photos;
mod pivot;
mod plan_terms;
mod portal;
mod portal_accounts;
mod portal_languages;
mod portal_prefill;
mod portions;
mod postop;
mod predet;
mod preparation;
mod pricing;
mod prior;
mod professional;
mod projections;
mod prospects;
mod prostheses;
mod protected_backups;
mod provider_ar;
mod provider_load;
mod reassign;
mod recare;
mod receivables;
mod recovery;
mod recovery_planning;
mod regions;
mod relatives;
mod reminders;
mod representatives;
mod retention;
mod revenue;
mod route_slips;
mod routing;
mod rx;
mod schedule_copy;
mod screenings;
mod sequence_revision;
mod sequences;
mod series;
mod setup;
mod shared_contacts;
mod sharing;
mod site_stock;
mod site_transfers;
mod sources;
mod specialist;
mod specialist_reply;
mod staff_chat;
mod statement_messages;
mod stock_counts;
mod subscribers;
mod substitutions;
mod summaries;
mod summary_pass;
mod supplies;
mod surgery;
mod surgery_time;
mod surgical_agents;
mod surgical_departure;
mod surgical_panels;
mod surgical_report;
mod surgical_reviews;
mod survey_review;
mod task_routines;
mod tasklists;
mod team;
mod time_rules;
mod tissue;
mod tissue_track;
mod tracking;
mod transfer;
mod translations;
mod travel;
mod treatment_outreach;
mod treatment_results;
mod unbooked;
mod uploads;
mod virtual_material;
mod virtual_reviews;
mod virtual_visits;
mod visit_checklists;
mod vitals;
mod walkouts;
mod welcome;
mod windowing;
mod work_offices;
mod workforce;
mod worksheets;
#[test]
fn dedicated_workflows_have_unique_names_separate_from_generic_routes() {
    let mut seen = std::collections::BTreeSet::new();
    for &kind in KINDS.iter().chain(workflow::kinds()) {
        assert!(seen.insert(kind), "Duplicate workflow collection {kind}");
    }
}
