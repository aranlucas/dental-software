use super::ortho::{call, date_at};
use super::*;
const SIGN: &str = "/api/recovery/record";
const STATE: &str = "/api/state";
const HISTORY: &str = "/api/recovery/history";
fn policy() -> Value {
    json!({"action":"policy","previous_id":null,"mode":"protected","copy_days":1,"drill_days":40,"separate":true,"request_id":"backup-settings-original","confirm":true})
}
fn check(r: &Value) -> Value {
    json!({"action":"saved","request_id":"saved-example-001","confirm":true,"sha256":r["sha256"],"bytes":r["bytes"],"storage":"offsite"})
}
fn drill(c: &Value, r: &Value) -> Value {
    json!({"action":"drill","request_id":"exercise-example-001","confirm":true,"check_id":c["id"],"report":r,"signin":true,"chart":true,"schedule":true,"files":true,"account":true})
}
fn retire(c: &Value) -> Value {
    json!({"action":"retire","request_id":"retire-example-001","confirm":true,"check_id":c["id"],"reason":"failed"})
}
async fn export(a: &Router, t: &str) -> (Vec<u8>, Value) {
    let bytes = download(a, t, "/api/backup").await;
    let report = call(a, t, HISTORY, Value::Null, 200).await[0].clone();
    assert_eq!(sha256_bytes(&bytes), report["sha256"]);
    (bytes, report)
}
fn restore(bytes: &[u8]) -> Value {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("saved.sqlite3");
    std::fs::write(&file, bytes).unwrap();
    crate::recovery::restore_backup(&file, &d.path().join("destination.sqlite3")).unwrap()
}
#[tokio::test]
async fn recovery_planning_is_private_versioned_and_rejects_stale_writers() {
    let (a, t, _) = demo_with_admin().await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let mut invalid = policy();
    for (key, value) in [
        ("mode", json!("skip")),
        ("copy_days", json!(0)),
        ("drill_days", json!(367)),
        ("separate", json!("true")),
        ("confirm", json!(false)),
    ] {
        invalid[key] = value;
        call(&a, &t, SIGN, invalid, 422).await;
        invalid = policy();
    }
    let original = call(&a, &t, SIGN, policy(), 200).await;
    assert_eq!(original["recorded_by"]["role"], "admin");
    let mut change = policy();
    change["mode"] = json!("off");
    change["request_id"] = json!("backup-settings-revised");
    call(&a, &t, SIGN, change.clone(), 409).await;
    change["previous_id"] = original["id"].clone();
    let revised = call(&a, &t, SIGN, change.clone(), 200).await;
    assert_eq!(revised["mode"], "off");
    assert_eq!(call(&a, &t, SIGN, change, 200).await, revised);
    let (bytes, report) = export(&a, &t).await;
    let checked = call(&a, &t, SIGN, check(&report), 200).await;
    let rehearsal = drill(&checked, &restore(&bytes));
    call(&a, &t, SIGN, rehearsal.clone(), 200).await;
    call(&a, &t, SIGN, retire(&checked), 200).await;
    for v in [policy(), check(&report), rehearsal, retire(&checked)] {
        call(&a, &reader, SIGN, v, 403).await;
    }
    let admin = call(&a, &t, STATE, Value::Null, 200).await;
    let hidden = call(&a, &reader, STATE, Value::Null, 200).await;
    assert_eq!(admin["backup_plans"], json!([original, revised]));
    assert_eq!(admin["recovery_epoch"], 0);
    assert!(hidden.get("recovery_epoch").is_none());
    for kind in crate::recovery::planning::RECORDS {
        assert_ne!(admin[*kind], json!([]));
        assert_eq!(hidden[*kind], json!([]));
    }
    assert!(
        !hidden
            .to_string()
            .contains(report["sha256"].as_str().unwrap())
    );
}
#[tokio::test]
async fn recovery_planning_accepts_only_a_current_download_and_saves_no_paths() {
    let (a, t, _) = demo_with_admin().await;
    let trial = call(&a, &t, "/api/recovery/trial", json!({}), 200).await;
    call(&a, &t, SIGN, check(&trial), 409).await;
    let (_, report) = export(&a, &t).await;
    for (key, v, status) in [
        ("sha256", json!("unmatched"), 409),
        ("bytes", json!(500), 409),
        ("storage", json!("folder"), 422),
        ("path", json!("private_folder"), 422),
    ] {
        let mut bad = check(&report);
        bad[key] = v;
        call(&a, &t, SIGN, bad, status).await;
    }
    let saved = call(&a, &t, SIGN, check(&report), 200).await;
    assert_eq!(saved["snapshot_day"], date_at(0));
    assert_eq!(saved["report"], report);
    let mut duplicate = check(&report);
    duplicate["request_id"] = json!("second-attempt-on-one-report");
    call(&a, &t, SIGN, duplicate, 409).await;
    let (_, stale) = export(&a, &t).await;
    for _ in 0..12 {
        call(&a, &t, "/api/recovery/trial", json!({}), 200).await;
    }
    let mut stale_check = check(&stale);
    stale_check["request_id"] = json!("expired-during-signing");
    call(&a, &t, SIGN, stale_check, 409).await;
    assert_eq!(call(&a, &t, SIGN, check(&report), 200).await, saved);
    let state = call(&a, &t, STATE, Value::Null, 200).await;
    assert_eq!(state["backup_checks"], json!([saved]));
}
#[tokio::test]
async fn recovery_planning_checks_the_separate_rehearsal_and_keeps_a_retired_history() {
    let (a, t, _) = demo_with_admin().await;
    let (bytes, report) = export(&a, &t).await;
    let checked = call(&a, &t, SIGN, check(&report), 200).await;
    let restored = restore(&bytes);
    let mut mismatched = restored.clone();
    mismatched["source_sha256"] = json!("other");
    call(&a, &t, SIGN, drill(&checked, &mismatched), 422).await;
    for bad_date in ["2000-01-01T12:00:00Z", "2127-01-01T12:00:00Z", "2026-01-01"] {
        let mut changed = restored.clone();
        changed["restored_at"] = json!(bad_date);
        call(&a, &t, SIGN, drill(&checked, &changed), 422).await;
    }
    for (key, n, status) in [
        ("account_cents", 987, 409),
        ("patient_pictures", 11, 409),
        ("audit", 0, 422),
        ("sessions", 5, 422),
        ("appointments", 63, 409),
    ] {
        let mut changed = restored.clone();
        changed["restored"][key] = json!(n);
        call(&a, &t, SIGN, drill(&checked, &changed), status).await;
    }
    for key in ["signin", "chart", "schedule", "files", "account", "confirm"] {
        let mut missing = drill(&checked, &restored);
        missing[key] = json!(false);
        call(&a, &t, SIGN, missing, 422).await;
    }
    let logged = call(&a, &t, SIGN, drill(&checked, &restored), 200).await;
    assert_eq!(logged["restored_sha256"], restored["restored"]["sha256"]);
    assert_eq!(logged["drill_day"], date_at(0));
    assert!(logged.get("report").is_none());
    let mut later = drill(&checked, &restored);
    later["request_id"] = json!("attempt-to-reuse-one-restore");
    call(&a, &t, SIGN, later.clone(), 409).await;
    let retired = call(&a, &t, SIGN, retire(&checked), 200).await;
    later["report"] = restore(&bytes);
    call(&a, &t, SIGN, later, 409).await;
    let state = call(&a, &t, STATE, Value::Null, 200).await;
    assert_eq!(state["backup_checks"], json!([checked]));
    assert_eq!(state["backup_retirements"], json!([retired]));
    assert_eq!(state["recovery_drills"], json!([logged]));
}
#[tokio::test]
async fn recovery_planning_inherited_file_checks_do_not_validate_a_restored_database() {
    let (a, t, _) = demo_with_admin().await;
    let (_, report) = export(&a, &t).await;
    let checked = call(&a, &t, SIGN, check(&report), 200).await;
    let (later, _) = export(&a, &t).await;
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("saved.sqlite3");
    let dest = d.path().join("fresh.sqlite3");
    std::fs::write(&file, &later).unwrap();
    crate::recovery::restore_backup(&file, &dest).unwrap();
    let new = open_app(&dest, false).unwrap();
    let (_, signed) = request(
        &new,
        "POST",
        "/api/auth/login",
        json!({"username":"admin","password":"Fictional-only-passphrase-901!"}),
    )
    .await;
    let key = signed["token"].as_str().unwrap();
    let state = call(&new, key, STATE, Value::Null, 200).await;
    assert_ne!(state["recovery_epoch"], checked["epoch"]);
    assert_eq!(state["backup_checks"], json!([checked]));
    call(&new, key, SIGN, retire(&checked), 409).await;
    let (_, fresh) = export(&new, key).await;
    let mut entry = check(&fresh);
    entry["request_id"] = json!("newly-restored-first-export");
    assert_eq!(
        call(&new, key, SIGN, entry, 200).await["epoch"],
        state["recovery_epoch"]
    );
}
