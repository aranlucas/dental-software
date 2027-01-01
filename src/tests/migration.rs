use super::*;
pub(super) async fn api(app: &Router, t: &str, op: &str, input: Value, status: u16) -> Value {
    let (code, v) =
        authenticated_request(app, t, "POST", &format!("/api/migration/{op}"), input).await;
    assert_eq!(code, status, "{op}: {v}");
    v
}
pub(super) async fn state(app: &Router, t: &str) -> Value {
    let (code, v) = authenticated_request(app, t, "GET", "/api/state", Value::Null).await;
    assert_eq!(code, 200);
    v
}
pub(super) async fn prepare(app: &Router, t: &str, rows: Value, decisions: Value) -> Value {
    let mut input = json!({"source":"Demo system","rows":rows});
    let scan = api(app, t, "scan", input.clone(), 200).await;
    input["digest"] = scan["digest"].clone();
    input["decisions"] = decisions;
    input
}
pub(super) async fn review(app: &Router, t: &str, plan: Value, request_id: &str) -> Value {
    let preview = api(app, t, "preview", plan.clone(), 200).await;
    json!({"plan":plan,"request_id":request_id,"digest":preview["digest"],"confirm":true})
}
fn family() -> Value {
    json!([
     {"external_id":"kid01","guarantor_id":"p01","first_name":"Flora","last_name":"Gardener","dob":"2017-11-22","mobile_phone":"555-555-0145"},
     {"external_id":"P01","guarantor_id":"P01","name":"Poppy Gardener","dob":"1991-01-05","phone":"(555) 555-0145","address":"22 Demo St","postal_code":"00123","status":"Active"}
    ])
}
fn decide() -> Value {
    json!([{"action":"create","reason":"Confirmed child"},{"action":"create","reason":"Confirmed parent"}])
}
pub(super) async fn import_family(app: &Router, t: &str) -> Value {
    let p = prepare(app, t, family(), decide()).await;
    let body = review(app, t, p, "import-demo-family-0001").await;
    api(app, t, "apply", body, 200).await
}
#[tokio::test]
async fn migration_family_creates_head_first_and_replays_without_touching_ledger() {
    let (app, t, _) = demo_with_admin().await;
    let start = state(&app, &t).await;
    let plan = prepare(&app, &t, family(), decide()).await;
    let payload = review(&app, &t, plan, "import-demo-family-0001").await;
    let snapshot = state(&app, &t).await;
    assert_eq!(snapshot["patients"], start["patients"]);
    assert_eq!(snapshot["audit"], start["audit"]);
    let run = api(&app, &t, "apply", payload.clone(), 200).await;
    assert_eq!(
        run["counts"],
        json!({"create":2,"skip":0,"reuse":0,"link":0,"dependents":1})
    );
    assert_eq!(run, api(&app, &t, "apply", payload.clone(), 200).await);
    let mut again = payload.clone();
    again["plan"]["rows"][0]["first_name"] = json!("Changed");
    api(&app, &t, "apply", again, 409).await;
    let after = state(&app, &t).await;
    let id = run["items"][0]["patient_id"].clone();
    let patients = after["patients"].as_array().unwrap();
    let head = patients.iter().find(|p| p["id"] == id).unwrap();
    assert_eq!(head["postal_code"], "00123");
    assert_eq!(head["status"], "active");
    assert_eq!(head["consent_text"], "unknown");
    let child = patients
        .iter()
        .find(|p| p["name"] == "Flora Gardener")
        .unwrap();
    assert_eq!(child["guarantor_id"], id);
    assert_eq!(after["ledger"], start["ledger"]);
    assert_eq!(after["procedures"], start["procedures"]);
    assert_eq!(after["patient_source_ids"].as_array().unwrap().len(), 2);
    let matched = api(
        &app,
        &t,
        "scan",
        json!({"source":"DEMO SYSTEM","rows":family()}),
        200,
    )
    .await;
    assert_eq!(matched["rows"][0]["default"], "reuse");
    let plan = prepare(
        &app,
        &t,
        family(),
        json!([{"action":"reuse"},{"action":"reuse"}]),
    )
    .await;
    api(&app, &t, "preview", plan, 422).await;
}
#[tokio::test]
async fn migration_candidates_require_an_identity_reason_and_matching_birthday() {
    let (app, t, _) = demo_with_admin().await;
    let rows = json!([{"external_id":"P-1","name":"Alex Rivera","dob":"1990-04-12","phone":"123"},{"external_id":"P-2","name":"Alex Rivera","dob":"1990-06-15"}]);
    let scan = api(&app, &t, "scan", json!({"source":"other","rows":rows}), 200).await;
    assert_eq!(scan["rows"][0]["candidates"][0]["patient_id"], 1);
    assert_eq!(scan["rows"][0]["candidates"][0]["can_link"], true);
    assert_eq!(scan["rows"][1]["candidates"][0]["can_link"], false);
    assert_eq!(scan["rows"][1]["peers"][0]["same_name"], true);
    let mut plan = prepare(
        &app,
        &t,
        rows,
        json!([{"action":"link","patient_id":1},{"action":"skip"}]),
    )
    .await;
    api(&app, &t, "preview", plan.clone(), 422).await;
    plan["decisions"][0]["reason"] = json!("Matched source chart");
    plan["decisions"][1] = json!({"action":"link","patient_id":1,"reason":"Attempt duplicate"});
    api(&app, &t, "preview", plan.clone(), 422).await;
    plan["decisions"][1] = json!({"action":"skip"});
    let before = state(&app, &t).await;
    let body = review(&app, &t, plan, "import-demo-existing-01").await;
    let saved = api(&app, &t, "apply", body, 200).await;
    assert_eq!(saved["counts"]["link"], 1);
    assert_eq!(saved["counts"]["skip"], 1);
    assert_eq!(state(&app, &t).await["patients"], before["patients"]);
    let repeat=api(&app,&t,"scan",json!({"source":"demo system","rows":[{"external_id":"p-1","name":"Alex Rivera","dob":"1990-04-12","email":"different@example.test"}]}),200).await;
    assert_eq!(repeat["rows"][0]["default"], "review");
}
#[tokio::test]
async fn migration_invalid_rows_skip_conflicts_and_guard_readers() {
    let (app, t, _) = demo_with_admin().await;
    for rows in [
        json!([{"external_id":"p","name":"One"},{"external_id":"P","name":"Two"}]),
        json!([{"external_id":"a","name":"Bad","consent_text":"yes"}]),
        json!([{"external_id":"a","medical_alerts":"Do not import"}]),
        json!([]),
    ] {
        api(&app, &t, "scan", json!({"source":"demo","rows":rows}), 422).await;
    }
    let rows = json!([{"external_id":"H","name":"Bad Day","dob":"2025-02-29"},{"external_id":"C","name":"Kid Two","guarantor_id":"H"},{"external_id":"V","name":"Valid One"},{"external_id":"G","name":"Grand Child","guarantor_id":"C"}]);
    let report = api(&app, &t, "scan", json!({"source":"demo","rows":rows}), 200).await;
    assert_eq!(report["rows"][0]["default"], "skip");
    assert_eq!(report["rows"][3]["default"], "skip");
    let mut input = prepare(
        &app,
        &t,
        rows,
        json!([{"action":"skip"},{"action":"create"},{"action":"create"},{"action":"skip"}]),
    )
    .await;
    api(&app, &t, "preview", input.clone(), 422).await;
    assert_eq!(
        state(&app, &t).await["patients"].as_array().unwrap().len(),
        4
    );
    input["decisions"][1] = json!({"action":"skip"});
    let body = review(&app, &t, input, "import-demo-skips-0001").await;
    api(&app, &t, "apply", body, 200).await;
    for role in ["billing", "read_only", "receptionist", "clinician"] {
        let user = demo_staff(&app, &t, role).await;
        for op in ["scan", "preview", "apply"] {
            api(&app, &user, op, json!({}), 403).await;
        }
        let restricted = state(&app, &user).await;
        assert_eq!(restricted["patient_source_ids"], json!([]));
        assert_eq!(restricted["patient_imports"], json!([]));
    }
}
#[tokio::test]
async fn migration_rechecks_candidates_and_rolls_back_if_proposed_actions_change() {
    let (app, t, _) = demo_with_admin().await;
    let before = state(&app, &t).await;
    let mut input = prepare(&app, &t, family(), decide()).await;
    input["decisions"][0] = json!({"action":"create"});
    api(&app, &t, "preview", input.clone(), 422).await;
    input["decisions"] = decide();
    let body = review(&app, &t, input.clone(), "import-demo-changes-0001").await;
    let mut stale = body.clone();
    stale["plan"]["decisions"][0]["action"] = json!("skip");
    api(&app, &t, "apply", stale, 409).await;
    assert_eq!(state(&app, &t).await["patients"], before["patients"]);
    let (s, _) = authenticated_request(
        &app,
        &t,
        "POST",
        "/api/patients",
        json!({"name":"Poppy Gardener"}),
    )
    .await;
    assert_eq!(s, 201);
    api(&app, &t, "apply", body, 409).await;
    let after = state(&app, &t).await;
    assert_eq!(after["patient_imports"], json!([]));
    assert_eq!(after["patient_source_ids"], json!([]));
    assert_eq!(after["patients"].as_array().unwrap().len(), 5);
}
#[tokio::test]
async fn migration_appends_family_members_under_existing_source_and_checks_the_head() {
    let (app, t, _) = demo_with_admin().await;
    let run = import_family(&app, &t).await;
    let skipped=prepare(&app,&t,json!([{"external_id":"p01","name":"Disputed chart"},{"external_id":"kid02","name":"Fern Gardener","guarantor_id":"p01"}]),json!([{"action":"skip"},{"action":"create"}])).await;
    api(&app, &t, "preview", skipped, 422).await;
    let plan=prepare(&app,&t,json!([{"external_id":"kid02","guarantor_id":"P01","name":"Fern Gardener","dob":"2020-12-03"}]),json!([{"action":"create"}])).await;
    let body = review(&app, &t, plan, "import-second-child-001").await;
    let next = api(&app, &t, "apply", body, 200).await;
    assert_eq!(
        next["items"][0]["guarantor_id"],
        run["items"][0]["patient_id"]
    );
    let child = next["items"][0]["patient_id"].clone();
    let report=api(&app,&t,"scan",json!({"source":"demo system","rows":[{"external_id":"kid03","name":"New Kid","guarantor_id":"kid02"}]}),200).await;
    assert_eq!(report["rows"][0]["default"], "skip");
    assert_eq!(report["rows"][0]["parent_chart"]["id"], child);
}
