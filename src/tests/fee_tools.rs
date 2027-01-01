use super::*;

const CHECK: &str = "/api/insurance/fee-schedules/preview";
const APPLY: &str = "/api/insurance/fee-schedules/publish";
async fn call(a: &Router, t: &str, path: &str, v: Value, code: u16) -> Value {
    let (s, o) =
        authenticated_request(a, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, code, "{path}: {o}");
    o
}
fn data() -> Value {
    json!({"name":"Sample prices","purpose":"allowed","is_global":true,"expected_version_id":null,"policy":"merge","source":{"kind":"import","rows":[
 {"code":" x-9 ","cents":7500,"effective_from":"2024-01-01","effective_through":""},
 {"code":"DEMO-2","cents":0,"effective_from":"2024-02-01","effective_through":"2030-04-30"}]},
 "adjustment":{"basis_points":0,"cents":0,"round_to":1,"change_zero":false},"reason":"Fee sheet"})
}
async fn review(a: &Router, t: &str, v: &Value, key: &str) -> Value {
    let r = call(a, t, CHECK, json!({"draft":v}), 200).await;
    json!({"draft":v,"review":r["review"],"confirm":true,"request_id":format!("fee-test-request-{key}")})
}
async fn initial(a: &Router, t: &str) -> Value {
    call(a, t, APPLY, review(a, t, &data(), "first").await, 200).await
}
fn state(db: &Db, k: &str) -> Vec<Value> {
    list(&db.lock().unwrap(), k).unwrap_or_else(|e| panic!("{}", e.1))
}

#[tokio::test]
async fn fee_tools_preview_leaves_no_rows_replay_is_idempotent_and_only_financial_writers_publish()
{
    let (a, t, db) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    for role in ["clinician", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        for path in [CHECK, APPLY] {
            call(&a, &u, path, json!({"draft":data()}), 403).await;
        }
    }
    let v = review(&a, &billing, &data(), "initial").await;
    assert!(state(&db, "fee_schedules").is_empty());
    assert!(state(&db, "fee_schedule_versions").is_empty());
    call(&a, &t, APPLY, v.clone(), 409).await;
    let mut changed = v.clone();
    changed["draft"]["source"]["rows"][0]["cents"] = json!(6000);
    call(&a, &billing, APPLY, changed.clone(), 409).await;
    let result = call(&a, &billing, APPLY, v.clone(), 200).await;
    assert_eq!(result["fees"][1]["code"], "X-9");
    assert_eq!(result["bulk"]["rows"], 2);
    assert_eq!(call(&a, &billing, APPLY, v, 200).await, result);
    call(&a, &billing, APPLY, changed, 409).await;
    assert_eq!(state(&db, "fee_schedules").len(), 1);
    assert_eq!(state(&db, "fee_schedule_versions").len(), 1);
    assert!(state(&db, "ledger").is_empty());
}

#[tokio::test]
async fn fee_tools_split_both_tails_allow_disjoint_ranges_and_protect_the_prior_version() {
    let (a, t, db) = demo_with_admin().await;
    let original = initial(&a, &t).await;
    let mut d = data();
    d["expected_version_id"] = original["id"].clone();
    d["source"]["rows"] = json!([
 {"code":"X-9","cents":9100,"effective_from":"2028-01-01","effective_through":"2028-01-31"},
 {"code":"X-9","cents":8100,"effective_from":"2024-02-29","effective_through":"2024-02-29"}]);
    let mut no_change = d.clone();
    no_change["source"]["rows"][0]["cents"] = json!(7500);
    no_change["source"]["rows"][1]["cents"] = json!(7500);
    call(&a, &t, CHECK, json!({"draft":no_change}), 409).await;
    let v = review(&a, &t, &d, "update").await;
    let mut stale = review(&a, &t, &d, "old").await;
    let new = call(&a, &t, APPLY, v, 200).await;
    assert_eq!(new["revision"], 2);
    assert_eq!(new["fees"][0], original["fees"][0]);
    assert_eq!(new["fees"][1]["effective_through"], "2024-02-28");
    assert_eq!(new["fees"][2]["cents"], 8100);
    assert_eq!(new["fees"][3]["effective_from"], "2024-03-01");
    assert_eq!(new["fees"][3]["effective_through"], "2027-12-31");
    assert_eq!(new["fees"][4]["cents"], 9100);
    assert_eq!(new["fees"][5]["effective_from"], "2028-02-01");
    assert_eq!(new["fees"][5]["effective_through"], "");
    stale["confirm"] = json!(false);
    call(&a, &t, APPLY, stale.clone(), 422).await;
    stale["confirm"] = json!(true);
    call(&a, &t, APPLY, stale, 409).await;
    assert_eq!(state(&db, "fee_schedule_versions")[0], original);
    assert!(state(&db, "fee_schedule_assignments").is_empty());
    assert!(state(&db, "billed_fee_assignments").is_empty());
}
#[tokio::test]
async fn fee_tools_copy_uses_exact_rounding_fixed_adjustments_and_explicit_replace() {
    let (a, t, db) = demo_with_admin().await;
    let original = initial(&a, &t).await;
    let mut d = data();
    d["source"] = json!({"kind":"version","version_id":original["id"],"as_of":"2026-01-01","effective_from":"2027-01-01","effective_through":"","defaults_only":true});
    d["adjustment"]["basis_points"] = json!(250);
    d["name"] = json!("New prices");
    d["purpose"] = json!("billed");
    let r = call(&a, &t, APPLY, review(&a, &t, &d, "copy").await, 200).await;
    assert_eq!(r["fees"][0]["cents"], 0);
    assert_eq!(r["fees"][1]["cents"], 7688);
    assert_eq!(r["fees"][1]["effective_from"], "2027-01-01");
    assert_ne!(r["schedule_id"], original["schedule_id"]);
    d["adjustment"] = json!({"basis_points":0,"cents":150,"round_to":100,"change_zero":true});
    let result = call(&a, &t, CHECK, json!({"draft":d}), 200).await;
    assert_eq!(result["fees"][0]["cents"], 200);
    assert_eq!(result["fees"][1]["cents"], 7700);
    d["expected_version_id"] = r["id"].clone();
    d["source"]["codes"] = json!(["x-9"]);
    d["policy"] = json!("replace");
    let mut save = review(&a, &t, &d, "replace").await;
    call(&a, &t, APPLY, save.clone(), 422).await;
    save["confirm_replace"] = json!(true);
    let v = call(&a, &t, APPLY, save, 200).await;
    assert_eq!(v["fees"].as_array().unwrap().len(), 1);
    assert_eq!(state(&db, "fee_schedule_versions").len(), 3);
}

#[tokio::test]
async fn fee_tools_skip_conflicts_without_hiding_malformed_input_and_rollback_on_audit_failure() {
    let (a, t, db) = demo_with_admin().await;
    let original = initial(&a, &t).await;
    let mut d = data();
    d["expected_version_id"] = original["id"].clone();
    d["policy"] = json!("skip");
    d["source"]["rows"][1]["code"] = json!("NEW");
    let r = call(&a, &t, CHECK, json!({"draft":d}), 200).await;
    assert_eq!(r["skipped"][0]["code"], "X-9");
    assert_eq!(r["fees"].as_array().unwrap().len(), 3);
    for (path, invalid) in [
        ("/adjustment/basis_points", json!(-10001)),
        ("/adjustment/cents", json!(-8000)),
        ("/adjustment/round_to", json!(0)),
        ("/source/rows/0/cents", json!(100000001)),
        ("/source/rows/1/code", json!("X-9")),
        ("/source/rows/0/effective_from", json!("2028-02-30")),
    ] {
        let mut wrong = d.clone();
        *wrong.pointer_mut(path).unwrap() = invalid;
        call(
            &a,
            &t,
            CHECK,
            json!({"draft":wrong}),
            if path.ends_with("/code") { 409 } else { 422 },
        )
        .await;
    }
    let v = review(&a, &t, &d, "failure").await;
    db.lock().unwrap().execute_batch("CREATE TRIGGER fee_failure BEFORE INSERT ON audit WHEN NEW.action='fee_schedule_version_saved' BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
    call(&a, &t, APPLY, v, 500).await;
    assert_eq!(state(&db, "fee_schedule_versions"), [original]);
}
#[tokio::test]
async fn fee_tools_changes_are_scoped_to_a_provider_and_may_be_restricted_per_biller() {
    let (a, t, db) = demo_with_admin().await;
    let staff = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    call(&a, &staff, CHECK, json!({"draft":data()}), 403).await;
    assert!(state(&db, "fee_schedules").is_empty());
    call(
        &a,
        &t,
        "/api/office/catalog",
        json!({"providers":["Dr. Morgan"],"rooms":["Room 1","Room 2"],"confirm":true}),
        201,
    )
    .await;
    let provider = state(&db, "providers")[0]["id"].clone();
    let mut d = data();
    d["purpose"] = json!("billed");
    d["is_global"] = json!(false);
    let mut scoped = d["source"]["rows"][0].clone();
    scoped["provider_id"] = provider;
    scoped["cents"] = json!(8300);
    d["source"]["rows"] = json!([d["source"]["rows"][0], scoped]);
    let version = call(&a, &t, APPLY, review(&a, &t, &d, "provider").await, 200).await;
    d["expected_version_id"] = version["id"].clone();
    scoped["effective_from"] = json!("2027-01-01");
    scoped["cents"] = json!(9400);
    d["source"]["rows"] = json!([scoped]);
    let r = call(&a, &t, CHECK, json!({"draft":d}), 200).await;
    assert_eq!(r["fees"][0], version["fees"][0]);
    assert_eq!(r["fees"][1]["effective_through"], "2026-12-31");
    assert_eq!(r["fees"][2]["cents"], 9400);
    d["is_global"] = json!(true);
    call(&a, &t, CHECK, json!({"draft":d}), 422).await;
}
