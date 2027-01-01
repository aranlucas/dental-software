use super::*;
use std::fs;
use totp_rs::{Builder, Secret};
const ADMIN: &str = "Fictional-only-passphrase-901!";
const STAFF: &str = "Example-only-passphrase-111!";
const NEXT: &str = "New fictional password 7777";
async fn call(a: &Router, t: &str, path: &str, v: Value, expected: u16) -> Value {
    let (s, out) = authenticated_request(
        a,
        t,
        if v.is_null() { "GET" } else { "POST" },
        &format!("/api/{path}"),
        v,
    )
    .await;
    assert_eq!(s, expected, "{path} {}", out["error"]);
    out
}
async fn login(a: &Router, name: &str, pw: &str, code: &str, expected: u16) -> Value {
    let (s, out) = request(
        a,
        "POST",
        "/api/auth/login",
        json!({"username":name,"password":pw,"factor_code":code}),
    )
    .await;
    assert_eq!(s, expected, "{}", out["error"]);
    out
}
async fn start(a: &Router, t: &str, pw: &str) -> Value {
    call(a, t, "factor/begin", json!({"current_password":pw}), 200).await
}
fn otp(setup: &Value, offset: i64) -> String {
    let s = Secret::try_from_base32(setup["manual"].as_str().unwrap()).unwrap();
    let clock = Builder::new().with_secret(s).build().unwrap();
    clock
        .generate((Utc::now().timestamp() + offset) as u64)
        .to_string()
}
fn proof(setup: &Value, pw: &str) -> Value {
    json!({"current_password":pw,"reference":setup["reference"],"confirm":true,"factor_code":otp(setup,0)})
}
async fn enable(a: &Router, t: &str, pw: &str) -> (Value, Value) {
    let setup = start(a, t, pw).await;
    let response = call(a, t, "factor/enable", proof(&setup, pw), 200).await;
    assert_eq!(response["codes"].as_array().unwrap().len(), 8);
    (setup, response["codes"].clone())
}
async fn status(a: &Router, t: &str) -> Value {
    call(a, t, "access/sessions", Value::Null, 200).await["factor"].clone()
}
fn strval(v: &Value) -> &str {
    v.as_str().unwrap()
}
#[tokio::test]
async fn factor_enrollment_bound_to_same_session_latest_setup_password_and_expiry() {
    let (a, t, db) = demo_with_admin().await;
    let o = login(&a, "admin", ADMIN, "", 200).await;
    let other = strval(&o["token"]);
    call(
        &a,
        &t,
        "factor/begin",
        json!({"current_password":"no"}),
        422,
    )
    .await;
    let earlier = start(&a, &t, ADMIN).await;
    let setup = start(&a, &t, ADMIN).await;
    assert_ne!(earlier["manual"], setup["manual"]);
    let qr = STANDARD.decode(strval(&setup["qr"])).unwrap();
    assert!(String::from_utf8(qr).unwrap().contains("<svg"));
    call(&a, &t, "factor/enable", proof(&earlier, ADMIN), 409).await;
    call(&a, other, "factor/enable", proof(&setup, ADMIN), 409).await;
    call(&a, &t, "factor/enable", proof(&setup, "bad"), 422).await;
    db.lock()
        .unwrap()
        .execute("UPDATE temp.factor_setup SET expires=0", [])
        .unwrap();
    call(&a, &t, "factor/enable", proof(&setup, ADMIN), 409).await;
    assert_eq!(status(&a, &t).await["enabled"], false);
    let current = start(&a, &t, ADMIN).await;
    let mut v = proof(&current, ADMIN);
    v["factor_code"] = json!("wrong");
    call(&a, &t, "factor/enable", v, 422).await;
    let good = proof(&current, ADMIN);
    call(&a, &t, "factor/enable", good.clone(), 200).await;
    call(&a, other, "auth/me", Value::Null, 401).await;
    assert_eq!(status(&a, &t).await["enabled"], true);
    let challenge = login(&a, "admin", ADMIN, "", 200).await;
    assert_eq!(challenge, json!({"factor_required":true}));
    login(&a, "admin", "bad", "", 401).await;
    login(&a, "admin", ADMIN, strval(&good["factor_code"]), 401).await;
    login(&a, "admin", ADMIN, &otp(&current, -300), 401).await;
    assert!(login(&a, "admin", ADMIN, &otp(&current, 30), 200).await["token"].is_string());
}
#[tokio::test]
async fn factor_single_use_recovery_replacement_and_password_change_preserve_enrollment() {
    let (a, t, _) = demo_with_admin().await;
    let (current, codes) = enable(&a, &t, ADMIN).await;
    let r = login(&a, "admin", ADMIN, strval(&codes[0]), 200).await;
    assert_eq!(r["used_recovery_code"], true);
    assert_eq!(status(&a, &t).await["remaining"], 7);
    login(&a, "admin", ADMIN, strval(&codes[0]), 401).await;
    let new=call(&a,&t,"factor/change",json!({"operation":"replace","current_password":ADMIN,"factor_code":codes[1],"confirm":true}),200).await;
    call(&a, strval(&r["token"]), "auth/me", Value::Null, 401).await;
    assert_eq!(status(&a, &t).await["remaining"], 8);
    login(&a, "admin", ADMIN, strval(&codes[2]), 401).await;
    call(
        &a,
        &t,
        "access/password",
        json!({"current_password":ADMIN,"password":NEXT}),
        422,
    )
    .await;
    call(
        &a,
        &t,
        "access/password",
        json!({"current_password":ADMIN,"password":NEXT,"factor_code":new["codes"][1]}),
        200,
    )
    .await;
    call(&a, &t, "auth/me", Value::Null, 401).await;
    login(&a, "admin", ADMIN, strval(&new["codes"][2]), 401).await;
    login(&a, "admin", NEXT, strval(&new["codes"][1]), 401).await;
    let second = login(&a, "admin", NEXT, &otp(&current, 30), 200).await;
    let fresh = strval(&second["token"]);
    call(&a,fresh,"factor/change",json!({"operation":"disable","current_password":NEXT,"factor_code":new["codes"][2],"confirm":false}),422).await;
    call(&a,fresh,"factor/change",json!({"operation":"disable","current_password":NEXT,"factor_code":new["codes"][2],"confirm":true}),200).await;
    assert_eq!(status(&a, fresh).await["enabled"], false);
    assert!(login(&a, "admin", NEXT, "", 200).await["token"].is_string());
}
#[tokio::test]
async fn factor_failed_codes_share_one_throttle_even_with_correct_password() {
    let (a, t, db) = demo_with_admin().await;
    let (_, codes) = enable(&a, &t, ADMIN).await;
    for _ in 0..4 {
        login(&a, "admin", ADMIN, "invalid", 401).await;
        assert_eq!(
            login(&a, "admin", ADMIN, "", 200).await["factor_required"],
            true
        )
    }
    call(
        &a,
        &t,
        "access/password",
        json!({"current_password":ADMIN,"password":NEXT,"factor_code":"wrong"}),
        422,
    )
    .await;
    login(&a, "admin", ADMIN, strval(&codes[0]), 401).await;
    assert_eq!(status(&a, &t).await["remaining"], 8);
    db.lock()
        .unwrap()
        .execute("UPDATE auth_attempts SET locked_until=1", [])
        .unwrap();
    login(&a, "admin", ADMIN, strval(&codes[0]), 200).await;
}
#[tokio::test]
async fn factor_admin_recovery_checks_both_staff_identities_and_resets_password() {
    let (a, t, _) = demo_with_admin().await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let (_, admin_codes) = enable(&a, &t, ADMIN).await;
    let (_, codes) = enable(&a, &reader, STAFF).await;
    let p = status(&a, &t).await;
    let target = &p["others"][0];
    assert!(
        status(&a, &reader).await["others"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let (s, _) =
        authenticated_request(&a, &t, "PUT", "/api/staff/2", json!({"password":NEXT})).await;
    assert_eq!(s, 409);
    let mut reset = json!({"staff_id":2,"current_password":ADMIN,"username":"read_only","enabled_at":target["enabled_at"],"password":NEXT,"confirm":true});
    call(&a, &reader, "factor/reset", reset.clone(), 403).await;
    call(&a, &t, "factor/reset", reset.clone(), 422).await;
    reset["factor_code"] = codes[0].clone();
    call(&a, &t, "factor/reset", reset.clone(), 422).await;
    reset["factor_code"] = admin_codes[0].clone();
    reset["username"] = json!("mistake");
    call(&a, &t, "factor/reset", reset.clone(), 409).await;
    reset["username"] = json!("read_only");
    call(&a, &t, "factor/reset", reset.clone(), 200).await;
    call(&a, &t, "factor/reset", reset, 409).await;
    call(&a, &reader, "auth/me", Value::Null, 401).await;
    login(&a, "read_only", STAFF, strval(&codes[1]), 401).await;
    assert!(login(&a, "read_only", NEXT, "", 200).await["token"].is_string());
    assert_eq!(status(&a, &t).await["remaining"], 7);
}
#[tokio::test]
async fn factor_backup_and_state_keep_secrets_private_and_restore_requires_factor() {
    let (a, t, _) = demo_with_admin().await;
    let (setup, codes) = enable(&a, &t, ADMIN).await;
    login(&a, "admin", ADMIN, strval(&codes[0]), 200).await;
    let state = call(&a, &t, "state", Value::Null, 200).await.to_string();
    let bytes = download(&a, &t, "/api/backup").await;
    let manual = Secret::try_from_base32(strval(&setup["manual"])).unwrap();
    let key = manual.as_bytes();
    assert!(!bytes.windows(key.len()).any(|b| b == key));
    for secret in [
        ADMIN,
        strval(&setup["manual"]),
        strval(&codes[0]),
        strval(&codes[1]),
        strval(&setup["reference"]),
    ] {
        assert!(!state.contains(secret));
        assert!(!bytes.windows(secret.len()).any(|b| b == secret.as_bytes()));
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("snapshot.sqlite3");
    fs::write(&file, bytes).unwrap();
    let target = dir.path().join("new.sqlite3");
    crate::recovery::restore_backup(&file, &target).unwrap();
    let other = open_app(&target, false).unwrap();
    call(&other, &t, "auth/me", Value::Null, 401).await;
    assert_eq!(
        login(&other, "admin", ADMIN, "", 200).await["factor_required"],
        true
    );
    login(&other, "admin", ADMIN, strval(&codes[0]), 401).await;
    assert!(login(&other, "admin", ADMIN, &otp(&setup, 30), 200).await["token"].is_string());
}
#[tokio::test]
async fn factor_last_recovery_code_preserves_access_and_invalidates_earlier_sessions() {
    let (a, t, _) = demo_with_admin().await;
    let (_, codes) = enable(&a, &t, ADMIN).await;
    for i in 0..7 {
        let r = login(&a, "admin", ADMIN, strval(&codes[i]), 200).await;
        assert!(r.get("new_recovery_codes").is_none());
    }
    call(
        &a,
        &t,
        "access/password",
        json!({"current_password":ADMIN,"password":NEXT,"factor_code":codes[7]}),
        422,
    )
    .await;
    assert_eq!(status(&a, &t).await["remaining"], 1);
    let r = login(&a, "admin", ADMIN, strval(&codes[7]), 200).await;
    assert_eq!(r["new_recovery_codes"].as_array().unwrap().len(), 8);
    call(&a, &t, "auth/me", Value::Null, 401).await;
    login(&a, "admin", ADMIN, strval(&codes[7]), 401).await;
    login(&a, "admin", ADMIN, strval(&r["new_recovery_codes"][0]), 200).await;
}
