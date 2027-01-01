use super::*;

const CHECK: &str = "/api/procedure-catalog/preview";
const APPLY: &str = "/api/procedure-catalog/publish";
async fn call(a: &Router, t: &str, path: &str, v: Value, code: u16) -> Value {
    let (s, o) = authenticated_request(a, t, "POST", path, v).await;
    assert_eq!(s, code, "{path} {o}");
    o
}
fn records(db: &Db, k: &str) -> Vec<Value> {
    list(&db.lock().unwrap(), k).unwrap_or_else(|e| panic!("{}", e.1))
}
fn draft() -> Value {
    json!({"mode":"import","reason":"Fictional price book","rows":[{"code":" fx-1 ","description":"Exam","medical_code":"map-1","category":"Exams","time_pattern":"//XX/","is_hygiene":true},{"code":"FX-2","description":"Images","active":false}]})
}
async fn review(a: &Router, t: &str, d: &Value, key: &str) -> Value {
    let r = call(a, t, CHECK, json!({"draft":d}), 200).await;
    json!({"draft":d,"request_id":format!("code-batch-review-{key}"),"review":r["review"],"confirm":true})
}
async fn initial(a: &Router, t: &str) {
    let v = review(a, t, &draft(), "initial").await;
    call(a, t, APPLY, v, 200).await;
}
#[tokio::test]
async fn catalog_review_is_admin_only_duplicate_safe_and_does_not_apply_until_approved() {
    let (a, t, db) = demo_with_admin().await;
    for r in ["billing", "read_only", "receptionist", "clinician"] {
        let staff = demo_staff(&a, &t, r).await;
        for path in [CHECK, APPLY] {
            call(&a, &staff, path, json!({"draft":draft()}), 403).await;
        }
    }
    let v = review(&a, &t, &draft(), "first").await;
    assert!(records(&db, "procedure_catalog_versions").is_empty());
    let mut changed = v.clone();
    changed["draft"]["rows"][0]["description"] = json!("Another exam");
    call(&a, &t, APPLY, changed.clone(), 409).await;
    let first = call(&a, &t, APPLY, v.clone(), 200).await;
    assert_eq!(first["changes"], 2);
    assert_eq!(call(&a, &t, APPLY, v, 200).await, first);
    call(&a, &t, APPLY, changed, 409).await;
    let saved = records(&db, "procedure_catalog_versions");
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0]["code"], "FX-1");
    assert_eq!(saved[0]["medical_code"], "MAP-1");
    assert_eq!(saved[1]["active"], false);
    assert_eq!(saved[1]["batch"]["action"], "add");
    let same = review(&a, &t, &draft(), "ignored").await;
    call(&a, &t, APPLY, same, 409).await;
}
#[tokio::test]
async fn catalog_partial_columns_preserve_timing_and_hygiene_and_reject_a_stale_reactivation() {
    let (a, t, db) = demo_with_admin().await;
    initial(&a, &t).await;
    let saved = records(&db, "procedure_catalog_versions");
    let d = json!({"mode":"selection","reason":"Review","rows":[{"code":"FX-1","expected_version_id":saved[0]["id"],"category":"Routine","medical_code":""},{"code":"FX-2","expected_version_id":saved[1]["id"],"active":true}]});
    let plan = call(&a, &t, CHECK, json!({"draft":d}), 200).await;
    assert_eq!(plan["lines"][1]["action"], "reactivate");
    assert_eq!(plan["lines"][0]["before"]["category"], "Exams");
    let stale = review(&a, &t, &d, "older").await;
    call(&a, &t, APPLY, review(&a, &t, &d, "newer").await, 200).await;
    call(&a, &t, APPLY, stale, 409).await;
    let latest = records(&db, "procedure_catalog_versions");
    assert_eq!(latest[2]["revision"], 2);
    assert_eq!(latest[2]["previous_id"], saved[0]["id"]);
    for key in ["description", "time_pattern", "is_hygiene"] {
        assert_eq!(latest[2][key], saved[0][key]);
    }
    assert_eq!(latest[2]["medical_code"], "");
    assert_eq!(latest[2]["category"], "Routine");
    assert_eq!(latest[3]["active"], true);
    let d = json!({"mode":"new_only","reason":"Only missing","rows":[{"code":"FX-1","description":"Ignored"},{"code":"FX-3","description":"Added"}]});
    let v = call(&a, &t, APPLY, review(&a, &t, &d, "missing").await, 200).await;
    assert_eq!(v["changes"], 1);
    assert_eq!(records(&db, "procedure_catalog_versions").len(), 5);
}
#[tokio::test]
async fn catalog_deactivation_requires_confirmation_and_retains_the_original_procedure_snapshot() {
    let (a, t, db) = demo_with_admin().await;
    initial(&a, &t).await;
    let saved = records(&db, "procedure_catalog_versions");
    let item = json!({"catalog_version_id":saved[0]["id"],"patient_id":1,"fee_cents":8400,"code":"FX-1","description":"Exam"});
    let old = call(&a, &t, "/api/procedures", item.clone(), 201).await;
    let d = json!({"mode":"import","reason":"Outdated","rows":[{"code":"fx-1","active":false}]});
    let mut v = review(&a, &t, &d, "archive").await;
    call(&a, &t, APPLY, v.clone(), 422).await;
    v["deactivate"] = json!(true);
    call(&a, &t, APPLY, v, 200).await;
    call(&a, &t, "/api/procedures", item, 409).await;
    let old_now = records(&db, "procedures")
        .into_iter()
        .find(|r| r["id"] == old["id"])
        .unwrap();
    assert_eq!(old_now, old);
    assert_eq!(old_now["time_pattern"], "//XX/");
    assert_eq!(old_now["catalog_source"]["medical_code"], "MAP-1");
    assert!(records(&db, "ledger").is_empty());
}
#[tokio::test]
async fn catalog_invalid_and_duplicate_rows_and_failed_audit_do_not_write_a_partial_batch() {
    let (a, t, db) = demo_with_admin().await;
    for (k, value) in [
        ("code", json!(" FX-1")),
        ("code", json!("TEST!")),
        ("is_hygiene", json!(1)),
        ("time_pattern", json!("0")),
        ("description", json!("   ")),
        ("extra", json!(true)),
        ("category", Value::Null),
        ("active", json!("false")),
    ] {
        let mut d = draft();
        d["rows"][1][k] = value;
        call(&a, &t, CHECK, json!({"draft":d}), 422).await;
    }
    let v = review(&a, &t, &draft(), "failure").await;
    db.lock().unwrap().execute_batch("CREATE TRIGGER abort_second BEFORE INSERT ON audit WHEN NEW.action='procedure_catalog_published' AND (SELECT count(*) FROM records WHERE kind='procedure_catalog_versions')>=2 BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
    call(&a, &t, APPLY, v, 500).await;
    assert!(records(&db, "procedure_catalog_versions").is_empty());
}
