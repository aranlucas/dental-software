use super::*;
use std::fs;
const STAFF_PW: &str = "Example-only-passphrase-111!";
const ADMIN_PW: &str = "Fictional-only-passphrase-901!";
async fn login(a: &Router, user: &str, pw: &str, status: u16) -> Value {
    let (s, r) = request(
        a,
        "POST",
        "/api/auth/login",
        json!({"username":user,"password":pw}),
    )
    .await;
    assert_eq!(s, status, "{r}");
    r
}
async fn call(a: &Router, t: &str, op: &str, v: Value, code: u16) -> Value {
    let (s, r) = authenticated_request(
        a,
        t,
        if v.is_null() { "GET" } else { "POST" },
        &format!("/api/access/{op}"),
        v,
    )
    .await;
    assert_eq!(s, code, "{op} {r}");
    r
}
async fn sessions(a: &Router, t: &str) -> Value {
    call(a, t, "sessions", Value::Null, 200).await
}
fn serial(v: &Value) -> &Value {
    &v["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["current"] == true)
        .unwrap()["session_id"]
}
async fn active(a: &Router, t: &str, code: u16) {
    let (s, r) = authenticated_request(a, t, "GET", "/api/auth/me", Value::Null).await;
    assert_eq!(s, code, "{r}");
}
#[tokio::test]
async fn access_staff_can_only_end_their_other_sessions_and_admin_batches_are_atomic() {
    let (a, t, _) = demo_with_admin().await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let second = login(&a, "read_only", STAFF_PW, 200).await;
    let other = second["token"].as_str().unwrap();
    call(&a, other, "label", json!({"station":"Front desk"}), 200).await;
    let public = sessions(&a, &reader).await;
    assert_eq!(public["sessions"].as_array().unwrap().len(), 2);
    for hidden in [&t, &reader, other, "password", "token_hash"] {
        assert!(!public.to_string().contains(hidden))
    }
    let other_id = serial(&sessions(&a, other).await).clone();
    assert_ne!(other_id, other);
    let view = sessions(&a, &t).await;
    assert_eq!(view["sessions"].as_array().unwrap().len(), 3);
    assert!(view.to_string().contains("Front desk"));
    let admin_id = serial(&view);
    call(
        &a,
        &reader,
        "sign-out",
        json!({"session_ids":[other_id,admin_id],"confirm":true}),
        409,
    )
    .await;
    active(&a, other, 200).await;
    active(&a, &t, 200).await;
    call(
        &a,
        &reader,
        "sign-out",
        json!({"session_ids":[serial(&public)],"confirm":true}),
        422,
    )
    .await;
    call(
        &a,
        &reader,
        "sign-out",
        json!({"session_ids":[other_id],"confirm":true}),
        200,
    )
    .await;
    active(&a, other, 401).await;
    active(&a, &reader, 200).await;
    call(
        &a,
        &t,
        "sign-out",
        json!({"session_ids":[serial(&public)],"confirm":true}),
        200,
    )
    .await;
    active(&a, &reader, 401).await;
    assert_eq!(
        sessions(&a, &t).await["sessions"].as_array().unwrap().len(),
        1
    );
}
#[tokio::test]
async fn access_policy_is_versioned_and_idle_expiration_cannot_be_extended_by_polling() {
    let (a, t, db) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let req = json!({"minutes":2,"revision":1,"confirm":true});
    call(&a, &desk, "policy", req.clone(), 403).await;
    call(&a, &t, "policy", req.clone(), 200).await;
    call(&a, &t, "policy", req, 409).await;
    let v = sessions(&a, &desk).await;
    assert_eq!(v["minutes"], 2);
    let id = serial(&v).as_str().unwrap();
    let back = |seconds: i64| {
        db.lock()
            .unwrap()
            .execute(
                "UPDATE sessions SET last_active=? WHERE session_id=?",
                params![Utc::now().timestamp() - seconds, id],
            )
            .unwrap();
    };
    back(62);
    for _ in 0..2 {
        let state = call(&a, &desk, "activity", json!({"active":false}), 200).await;
        assert!(state["remaining_seconds"].as_i64().unwrap() <= 58);
    }
    let active = call(&a, &desk, "activity", json!({"active":true}), 200).await;
    assert!(active["remaining_seconds"].as_i64().unwrap() > 110);
    back(121);
    call(&a, &desk, "activity", json!({"active":true}), 401).await;
    call(
        &a,
        &t,
        "policy",
        json!({"minutes":30,"revision":2,"confirm":true}),
        200,
    )
    .await;
    call(&a, &desk, "sessions", Value::Null, 401).await;
    let history = super::migration::state(&a, &t).await;
    assert!(
        history["audit"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["action"] == "idle_sign_out")
    );
}
#[tokio::test]
async fn access_shortening_an_idle_limit_retires_inactive_sessions_without_extending_absolute_expiry()
 {
    let (a, t, db) = demo_with_admin().await;
    let earlier = login(&a, "admin", ADMIN_PW, 200).await;
    let other = earlier["token"].as_str().unwrap();
    let v = sessions(&a, other).await;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET last_active=last_active-200 WHERE session_id=?",
            [serial(&v).as_str().unwrap()],
        )
        .unwrap();
    call(
        &a,
        &t,
        "policy",
        json!({"minutes":2,"revision":1,"confirm":true}),
        200,
    )
    .await;
    call(
        &a,
        &t,
        "policy",
        json!({"minutes":15,"revision":2,"confirm":true}),
        200,
    )
    .await;
    active(&a, other, 401).await;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET expires_at=?",
            [Utc::now().timestamp() + 20],
        )
        .unwrap();
    let v = call(&a, &t, "activity", json!({"active":true}), 200).await;
    assert!(v["remaining_seconds"].as_i64().unwrap() <= 20);
    db.lock()
        .unwrap()
        .execute("UPDATE sessions SET expires_at=0", [])
        .unwrap();
    active(&a, &t, 401).await;
}
#[tokio::test]
async fn access_password_change_requires_the_current_password_revokes_sessions_and_preserves_other_accounts()
 {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let v = login(&a, "clinician", STAFF_PW, 200).await;
    let other = v["token"].as_str().unwrap();
    let new_pw = "New-dental-demo-phrase-456";
    let (status, _) =
        authenticated_request(&a, &t, "PUT", "/api/staff/1", json!({"password":new_pw})).await;
    assert_eq!(status, 422);
    for request in [
        json!({"current_password":"wrong","password":new_pw}),
        json!({"current_password":STAFF_PW,"password":"short"}),
        json!({"current_password":STAFF_PW,"password":STAFF_PW}),
        json!({"current_password":STAFF_PW,"password":new_pw,"staff_id":1}),
    ] {
        call(&a, &clinician, "password", request, 422).await;
    }
    active(&a, other, 200).await;
    let result = call(
        &a,
        &clinician,
        "password",
        json!({"current_password":STAFF_PW,"password":new_pw}),
        200,
    )
    .await;
    assert_eq!(result, json!({"signed_out":true}));
    active(&a, other, 401).await;
    active(&a, &clinician, 401).await;
    active(&a, &t, 200).await;
    login(&a, "clinician", STAFF_PW, 401).await;
    login(&a, "clinician", new_pw, 200).await;
    let state = super::migration::state(&a, &t).await;
    assert!(!state.to_string().contains(new_pw));
    assert!(!state.to_string().contains(STAFF_PW));
}
#[tokio::test]
async fn access_credentials_share_login_attempt_limits_without_disclosing_auth_material() {
    let (a, t, _) = demo_with_admin().await;
    let user = demo_staff(&a, &t, "read_only").await;
    let rejected = json!({"current_password":"no current passphrase provided","password":"An-example-replacement"});
    for _ in 0..5 {
        call(&a, &user, "password", rejected.clone(), 422).await;
    }
    login(&a, "read_only", STAFF_PW, 401).await;
    call(
        &a,
        &user,
        "password",
        json!({"current_password":STAFF_PW,"password":"An-example-replacement"}),
        422,
    )
    .await;
    let s = super::migration::state(&a, &t).await;
    assert!(s["audit"].to_string().contains("temporary_login_block"));
    assert!(!s.to_string().contains("An-example-replacement"));
}
#[test]
fn access_legacy_backup_can_be_checked_and_upgraded_and_sessions_are_removed() {
    let mut legacy = storage::reference(4).unwrap_or_else(|e| panic!("{}", e.1));
    legacy
        .execute(
            "INSERT INTO staff VALUES(1,'admin','Fictional administrator','no-login','admin',1)",
            [],
        )
        .unwrap();
    legacy
        .execute("INSERT INTO sessions VALUES('unused',1,2000000000)", [])
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("previous.sqlite3");
    let destination = dir.path().join("clean.sqlite3");
    fs::write(&source, legacy.serialize("main").unwrap().to_vec()).unwrap();
    let original = crate::recovery::verify_backup(&source).unwrap();
    assert_eq!(original["schema"], 4);
    let report = crate::recovery::restore_backup(&source, &destination).unwrap();
    assert_eq!(report["sessions_removed"], 1);
    assert_eq!(report["restored"]["sessions"], 0);
    let target = Connection::open(destination).unwrap();
    init(&target).unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(
        target
            .query_row("SELECT minutes FROM access_policy", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        15
    );
    init(&legacy).unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(
        legacy
            .query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(crate::recovery::verify_backup(&source).unwrap(), original);
}
#[tokio::test]
async fn access_dictation_is_bound_to_active_editors_and_never_refreshes_idle_time() {
    let (a, t, db) = demo_with_admin().await;
    let admin = call(&a, &t, "dictation", Value::Null, 200).await;
    assert_eq!(admin, json!({"session_id":serial(&sessions(&a,&t).await)}));
    for role in ["read_only", "billing", "receptionist"] {
        let other = demo_staff(&a, &t, role).await;
        call(&a, &other, "dictation", Value::Null, 403).await;
    }
    let clinician = demo_staff(&a, &t, "clinician").await;
    let session = serial(&sessions(&a, &clinician).await).clone();
    assert_ne!(session, admin["session_id"]);
    let at = Utc::now().timestamp() - 60;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET last_active=? WHERE session_id=?",
            params![at, session.as_str().unwrap()],
        )
        .unwrap();
    assert_eq!(
        call(&a, &clinician, "dictation", Value::Null, 200).await,
        json!({"session_id":session})
    );
    let last: i64 = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT last_active FROM sessions WHERE session_id=?",
            [session.as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(last, at);
    call(
        &a,
        &t,
        "sign-out",
        json!({"session_ids":[session],"confirm":true}),
        200,
    )
    .await;
    call(&a, &clinician, "dictation", Value::Null, 401).await;
}
#[tokio::test]
async fn access_dictation_checks_custom_clinical_restrictions() {
    let (a, t, _) = demo_with_admin().await;
    let clinical = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &clinical, "dictation", Value::Null, 403).await;
}
