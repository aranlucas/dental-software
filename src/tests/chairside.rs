use super::*;
const PREVIEW: &str = "/api/care/quick-chart/preview";
const SAVE: &str = "/api/care/quick-chart";
const BUTTON: &str = "/api/care/chart-buttons";
async fn post(app: &Router, t: &str, path: &str, body: Value, status: u16) -> Value {
    let (s, v) = authenticated_request(app, t, "POST", path, body).await;
    assert_eq!(s, status, "{path} {v}");
    v
}
async fn state(app: &Router, t: &str) -> Value {
    authenticated_request(app, t, "GET", "/api/state", Value::Null)
        .await
        .1
}
fn draft() -> Value {
    json!({"patient_id":1,"observed_date":Local::now().date_naive(),"provider":"Dr. Morgan","lines":[
        {"kind":"finding","tooth":"3","surfaces":"MO","finding":"fracture","note":"Demo observation"},
        {"kind":"procedure","tooth":"3","surfaces":"MO","status":"planned","priority":2,"fee_cents":12450,"code":"TEST","description":"Demo repair","finding_line":0},
        {"kind":"procedure","tooth":"B","status":"existing","priority":1,"fee_cents":0,"code":"OTHER","description":"Prior service"},
        {"kind":"finding","tooth":"AS","finding":"present"},
        {"kind":"procedure","status":"referred","priority":1,"fee_cents":0,"code":"EXTERNAL","description":"External service"}]})
}
async fn prepared(app: &Router, t: &str, v: Value, key: &str) -> Value {
    let expected = post(app, t, PREVIEW, v.clone(), 200).await;
    json!({"request_id":key,"confirm":true,"expected":expected,"draft":v})
}
#[tokio::test]
async fn session_produces_consistent_links_without_posting_and_replay_is_safe() {
    let (app, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    let q = prepared(&app, &clinician, draft(), "quick-chart-tx-100").await;
    assert_eq!(q["expected"]["total_cents"], 12450);
    let before = state(&app, &t).await;
    assert_eq!(before["procedures"].as_array().unwrap().len(), 4);
    let saved = post(&app, &clinician, SAVE, q.clone(), 201).await;
    assert_eq!(saved["entries"][1]["finding_id"], saved["entries"][0]["id"]);
    assert_eq!(post(&app, &clinician, SAVE, q, 200).await, saved);
    let after = state(&app, &t).await;
    assert_eq!(after["ledger"], json!([]));
    assert_eq!(after["procedures"].as_array().unwrap().len(), 7);
    assert_eq!(after["chart_sessions"].as_array().unwrap().len(), 1);
    let mut duplicate = draft();
    duplicate["lines"][1]["surfaces"] = json!("OM");
    let mut retry = prepared(&app, &t, duplicate, "quick-chart-tx-101").await;
    assert_eq!(retry["expected"]["duplicates"].as_array().unwrap().len(), 5);
    post(&app, &t, SAVE, retry.clone(), 409).await;
    retry["allow_duplicates"] = json!(true);
    post(&app, &t, SAVE, retry, 201).await;
}
#[tokio::test]
async fn a_stale_clinical_review_or_a_cross_patient_link_stops_the_whole_group() {
    let (app, t, _) = demo_with_admin().await;
    let body = prepared(&app, &t, draft(), "quick-chart-tx-200").await;
    let initial = json!({"patient_id":1,"allergies":"None reported","conditions":"Unknown","medications":"None reported","reviewed_on":Local::now().date_naive()});
    post(&app, &t, "/api/care/health", initial, 201).await;
    post(&app, &t, SAVE, body, 409).await;
    let s = state(&app, &t).await;
    assert_eq!(s["chart_sessions"], json!([]));
    assert_eq!(s["tooth_findings"], json!([]));
    let mut input = draft();
    input["lines"][1]["tooth"] = json!("4");
    post(&app, &t, PREVIEW, input, 422).await;
    let f=post(&app,&t,"/api/tooth_findings",json!({"patient_id":4,"tooth":"3","finding":"present","observed_date":Local::now().date_naive()}),201).await;
    let mut input = draft();
    input["lines"][1]["finding_id"] = f["id"].clone();
    input["lines"][1]["finding_line"] = Value::Null;
    post(&app, &t, PREVIEW, input, 422).await;
    for (field, value) in [
        ("code", json!("")),
        ("tooth", json!("00")),
        ("fee_cents", json!(-200)),
        ("surfaces", json!("MM")),
        ("status", json!("completed")),
        ("person", json!(42)),
    ] {
        let mut input = draft();
        input["lines"][1][field] = value;
        post(&app, &t, PREVIEW, input, 422).await;
    }
    assert_eq!(
        state(&app, &t).await["procedures"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}
#[tokio::test]
async fn a_storage_failure_rolls_back_every_finding_procedure_and_audit_row() {
    let (app, t, db) = demo_with_admin().await;
    let ready = prepared(&app, &t, draft(), "quick-chart-tx-300").await;
    let s = state(&app, &t).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER no_chart BEFORE INSERT ON records WHEN NEW.kind='chart_sessions' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    post(&app, &t, SAVE, ready, 500).await;
    let after = state(&app, &t).await;
    for key in [
        "tooth_findings",
        "procedures",
        "chart_sessions",
        "audit",
        "ledger",
    ] {
        assert_eq!(s[key], after[key]);
    }
}
#[tokio::test]
async fn buttons_use_catalog_provenance_and_never_share_notes_or_cross_roles() {
    let (app, t, _) = demo_with_admin().await;
    let catalog=post(&app,&t,"/api/procedure-catalog",json!({"code":"MODEL","description":"Chairside example","time_pattern":"XX///","active":true,"reason":"New exercise"}),200).await;
    let step = json!({"kind":"procedure","status":"planned","code":"MODEL","description":"Chairside example","fee_cents":8500,"priority":1,"catalog_version_id":catalog["id"]});
    let mut invalid = step.clone();
    invalid["note"] = json!("Patient specific");
    post(
        &app,
        &t,
        BUTTON,
        json!({"name":"Group","lines":[invalid]}),
        422,
    )
    .await;
    let b = post(
        &app,
        &t,
        BUTTON,
        json!({"name":"Group","lines":[step]}),
        201,
    )
    .await;
    for role in ["billing", "receptionist", "read_only"] {
        let token = demo_staff(&app, &t, role).await;
        for path in [BUTTON, PREVIEW, SAVE] {
            post(&app, &token, path, draft(), 403).await;
        }
        if role != "read_only" {
            assert_eq!(state(&app, &token).await["chart_buttons"], json!([]));
        }
    }
    let mut d = draft();
    d["lines"] = b["lines"].clone();
    let q = prepared(&app, &t, d.clone(), "quick-chart-tx-400").await;
    let saved = post(&app, &t, SAVE, q, 201).await;
    let s = state(&app, &t).await;
    let service = s["procedures"].as_array().unwrap().last().unwrap();
    assert_eq!(saved["entries"][0]["id"], service["id"]);
    assert_eq!(service["time_pattern"], "XX///");
    assert_eq!(service["catalog_source"]["version_id"], catalog["id"]);
    post(&app,&t,"/api/procedure-catalog",json!({"code":"MODEL","description":"Updated","active":true,"expected_version_id":catalog["id"],"reason":"Change example"}),200).await;
    post(&app, &t, PREVIEW, d, 409).await;
    post(
        &app,
        &t,
        &format!("{BUTTON}/{}/archive", b["id"]),
        json!({"revision":1,"reason":"New catalog"}),
        200,
    )
    .await;
}
#[tokio::test]
async fn mixed_button_defaults_are_versioned_patient_free_and_guarded_on_load() {
    let (a, t, db) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let input = json!({"name":"Office set","favorite":true,"category":"Courses","lines":[
    {"kind":"finding","finding":"fracture"},
    {"kind":"procedure","status":"planned","priority":2,"placement":"tooth","fee_cents":5500,"code":"DEMO","description":"Demo"},
    {"kind":"procedure","status":"planned","priority":1,"placement":"mouth","fee_cents":200,"code":"EXAM","description":"Visit"}
    ]});
    let first = post(&a, &clinician, BUTTON, input.clone(), 201).await;
    let id = integer(&first, "id").unwrap_or(0);
    let open = format!("{BUTTON}/{id}/use");
    let edit = format!("{BUTTON}/{id}/revise");
    for role in ["billing", "read_only", "receptionist"] {
        let staff = demo_staff(&a, &t, role).await;
        for url in [&open, &edit] {
            post(&a, &staff, url, input.clone(), 403).await;
        }
    }
    assert_eq!(
        post(&a, &clinician, &open, json!({"revision":1}), 200).await,
        input
    );
    let mut v = input.clone();
    v["revision"] = json!(1);
    v["name"] = json!("Revised");
    v["reason"] = json!("Review");
    for (key, val) in [
        ("placement", json!("patient")),
        ("patient_id", json!(1)),
        ("note", json!("Example")),
        ("tooth", json!("5")),
        ("surfaces", json!("D")),
    ] {
        let mut bad = v.clone();
        bad["lines"][1][key] = val;
        post(&a, &t, &edit, bad, 422).await;
    }
    let updated = post(&a, &clinician, &edit, v.clone(), 200).await;
    assert_eq!(updated["events"][0]["before"], input);
    assert_eq!(updated["revision"], 2);
    post(&a, &clinician, &edit, v.clone(), 409).await;
    post(&a, &t, &open, json!({"revision":1}), 409).await;
    post(
        &a,
        &t,
        &format!("{BUTTON}/{id}/archive"),
        json!({"revision":2,"reason":"Retired"}),
        200,
    )
    .await;
    post(&a, &t, &open, json!({"revision":3}), 409).await;
    v["revision"] = json!(3);
    v["name"] = json!("Another name");
    post(&a, &t, &edit, v.clone(), 409).await;
    v["restore"] = json!(true);
    let restored = post(&a, &t, &edit, v, 200).await;
    assert_eq!(restored["status"], "active");
    assert_eq!(restored["revision"], 4);
    let c = db.lock().unwrap();
    assert_eq!(list(&c, "procedures").unwrap_or_default().len(), 4);
    assert_eq!(list(&c, "chart_buttons").unwrap_or_default().len(), 1);
}
#[tokio::test]
async fn opening_and_revising_a_button_checks_its_catalog_source_and_audits_every_save() {
    let (a, t, db) = demo_with_admin().await;
    let mut product =
        json!({"code":"FIX","description":"Version one","active":true,"reason":"Catalog"});
    let first = post(&a, &t, "/api/procedure-catalog", product.clone(), 200).await;
    let mut v = json!({"name":"Repair","lines":[{"kind":"procedure","catalog_version_id":first["id"],"code":"FIX","description":"Version one","priority":2,"fee_cents":1410,"status":"planned"}]});
    let b = post(&a, &t, BUTTON, v.clone(), 201).await;
    let id = b["id"].as_i64().unwrap();
    let apply = format!("{BUTTON}/{id}/use");
    let edit = format!("{BUTTON}/{id}/revise");
    product["description"] = json!("Version two");
    product["expected_version_id"] = first["id"].clone();
    let next = post(&a, &t, "/api/procedure-catalog", product, 200).await;
    post(&a, &t, &apply, json!({"revision":1}), 409).await;
    v["revision"] = json!(1);
    v["reason"] = json!("Adopt revised code");
    post(&a, &t, &edit, v.clone(), 409).await;
    v["lines"][0]["catalog_version_id"] = next["id"].clone();
    v["lines"][0]["description"] = next["description"].clone();
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_audit BEFORE INSERT ON audit WHEN NEW.action='active' BEGIN SELECT RAISE(ABORT,'no audit'); END;").unwrap();
    post(&a, &t, &edit, v.clone(), 500).await;
    assert_eq!(state(&a, &t).await["chart_buttons"][0], b);
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_audit")
        .unwrap();
    post(&a, &t, &edit, v, 200).await;
    let latest = post(&a, &t, &apply, json!({"revision":2}), 200).await;
    assert_eq!(latest["lines"][0]["catalog_version_id"], next["id"]);
    assert_eq!(latest["lines"][0]["fee_cents"], 1410);
}
