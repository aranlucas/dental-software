use super::*;

async fn post_ok(app: &Router, path: &str, data: Value) -> Value {
    let (s, v) = request(app, "POST", path, data).await;
    assert!(s.is_success(), "{path}: {s} {v}");
    v
}
async fn state(app: &Router) -> Value {
    request(app, "GET", "/api/state", json!(null)).await.1
}
async fn enroll(app: &Router, name: &str) -> (i64, i64, Value) {
    let p = patient(app, name).await;
    let plan = post_ok(
        app,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Dental","plan_name":"Blue"}),
    )
    .await;
    let e=post_ok(app,"/api/enrollments",json!({"patient_id":p,"plan_id":plan["id"],"subscriber_name":name,"subscriber_id":name,"effective_date":"2020-01-01"})).await;
    let procedure = post_ok(
        app,
        "/api/procedures",
        json!({"patient_id":p,"code":"DEMO","description":"Demo exam","fee_cents":10000}),
    )
    .await;
    (p, e["id"].as_i64().unwrap(), procedure)
}
async fn claim(app: &Router, p: i64, e: i64, procedure: &Value) -> Value {
    post_ok(
        app,
        &format!("/api/procedures/{}/complete", procedure["id"]),
        json!(null),
    )
    .await;
    post_ok(
        app,
        "/api/claims/create",
        json!({"patient_id":p,"enrollment_id":e,"procedure_ids":[procedure["id"]]}),
    )
    .await
}
async fn draft(app: &Router, name: &str) -> Value {
    let (p, e, item) = enroll(app, name).await;
    claim(app, p, e, &item).await
}
async fn submit(app: &Router, name: &str) -> Value {
    let item = draft(app, name).await;
    let uri = format!("/api/claims/{}/status", item["id"]);
    for target in ["ready", "submitted"] {
        let (s, v) = request(app, "PUT", &uri, json!({"status":target})).await;
        assert_eq!(s, 200, "{v}");
    }
    item
}
fn input(claim: &Value) -> Value {
    json!({"id":claim["id"],"patient_id":claim["patient_id"],"total_cents":claim["total_cents"],"last_activity_id":null})
}
fn response(claim: &Value, amount: i64) -> Value {
    json!({"claim_id":claim["id"],"lines":[{"procedure_id":claim["lines"][0]["procedure_id"],"payment_cents":amount,"writeoff_cents":1000,"deductible_cents":500}]})
}
fn remit(claims: Value, amount: i64) -> Value {
    json!({"claims":claims,"reference":"Test-102","received_on":Local::now().date_naive(),"method":"eft","deposit_cents":amount,"post_writeoffs":true})
}
const PREVIEW: &str = "/api/revenue/remittances/preview";
const POST: &str = "/api/revenue/remittances";

#[tokio::test]
async fn prior_authorization_is_scoped_and_snapshotted_on_a_matching_claim() {
    let app = test_app();
    let (p, e, service) = enroll(&app, "Recipient").await;
    let today = Local::now().date_naive();
    let new = json!({"patient_id":p,"enrollment_id":e,"service_date":today,"follow_up":today,"narrative":"Request for example care","procedure_ids":[service["id"]],
        "expected_lines":[{"procedure_id":service["id"],"fee_cents":10000,"code":"DEMO","description":"Demo exam","tooth":"","surfaces":""}]});
    let path = "/api/revenue/preauthorizations";
    let auth = post_ok(&app, path, new.clone()).await;
    assert_eq!(request(&app, "POST", path, new.clone()).await.0, 409);
    let uri = format!("{path}/{}/status", auth["id"]);
    let mut decision = json!({"patient_id":p,"revision":1,"status":"partial","approved_cents":10001,"reference":"PN-1","note":"Example response","effective":today,"expires":today});
    assert_eq!(request(&app, "POST", &uri, decision.clone()).await.0, 422);
    decision["approved_cents"] = json!(7000);
    let approved = post_ok(&app, &uri, decision.clone()).await;
    assert_eq!(approved["revision"], 2);
    assert_eq!(request(&app, "POST", &uri, decision).await.0, 409);
    assert_eq!(state(&app).await["ledger"], json!([]));
    let claim = claim(&app, p, e, &service).await;
    assert_eq!(claim["authorizations"][0]["reference"], "PN-1");
    post_ok(
        &app,
        &uri,
        json!({"patient_id":p,"revision":2,"status":"withdrawn","note":"Payer correction"}),
    )
    .await;
    let s = state(&app).await;
    assert_eq!(s["claims"][0]["authorizations"], claim["authorizations"]);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert!(
        request(&app, "POST", "/api/preauthorizations", new)
            .await
            .0
            .is_client_error()
    );
}

#[tokio::test]
async fn batching_checks_patient_documents_claim_activity_coverage_and_all_or_none() {
    let app = test_app();
    let a = draft(&app, "Patient one").await;
    let b = draft(&app, "Patient two").await;
    let attach=post_ok(&app,"/api/documents",json!({"patient_id":a["patient_id"],"name":"X-ray.pdf","note":"Private file note","media_type":"application/pdf","content_base64":STANDARD.encode(b"%PDF-1.5 Fictional")})).await;
    let uri = |c: &Value| format!("/api/revenue/claims/{}/activities", c["id"]);
    let mut payload = json!({"patient_id":b["patient_id"],"kind":"attachment","expected_status":"draft","note":"Include chart extract","document_ids":[attach["id"]]});
    assert_eq!(
        request(&app, "POST", &uri(&b), payload.clone()).await.0,
        422
    );
    payload["patient_id"] = a["patient_id"].clone();
    let m = post_ok(&app, &uri(&a), payload.clone()).await;
    assert_eq!(request(&app, "POST", &uri(&a), payload).await.0, 409);
    let mut batch = json!({"items":[input(&b),input(&a)],"reference":"Book 1","target":"ready","acknowledged":true});
    let path = "/api/revenue/batches";
    let before = state(&app).await;
    assert_eq!(request(&app, "POST", path, batch.clone()).await.0, 409);
    assert_eq!(state(&app).await, before);
    batch["items"][1]["last_activity_id"] = m["id"].clone();
    let saved = post_ok(&app, path, batch.clone()).await;
    assert_eq!(saved["total_cents"], 20000);
    assert_eq!(saved["claims"][1]["attachments"][0]["name"], "X-ray.pdf");
    assert!(!saved.to_string().contains("Private file note"));
    batch["target"] = json!("submitted");
    assert_eq!(request(&app, "POST", path, batch.clone()).await.0, 409);
    batch["reference"] = json!("Book 2");
    post_ok(&app, path, batch).await;
    let mut note = json!({"patient_id":b["patient_id"],"kind":"appeal","reference":"Ref 1","expected_status":"submitted","note":"Appeal receipt","follow_up":Local::now().date_naive()});
    assert_eq!(request(&app, "POST", &uri(&b), note.clone()).await.0, 409);
    note["kind"] = json!("denial");
    let denial = post_ok(&app, &uri(&b), note.clone()).await;
    note["kind"] = json!("appeal");
    note["last_activity_id"] = denial["id"].clone();
    let appeal = post_ok(&app, &uri(&b), note).await;
    assert_eq!(appeal["open_issue"], "appeal");
    assert_eq!(state(&app).await["ledger"], before["ledger"]);
}

#[tokio::test]
async fn a_single_bad_line_or_total_rolls_back_the_entire_remittance_including_the_audit() {
    let app = test_app();
    let a = submit(&app, "A").await;
    let b = submit(&app, "B").await;
    let original = state(&app).await;
    for data in [
        remit(json!([response(&a, 2000), response(&b, 9000)]), 11000),
        remit(json!([response(&a, 2000), response(&b, 3000)]), 4999),
        remit(json!([response(&a, 2000), response(&a, 2000)]), 4000),
    ] {
        for (path, v) in [
            (PREVIEW, data.clone()),
            (POST, json!({"request":data,"confirm":true,"review":{}})),
        ] {
            let (status, err) = request(&app, "POST", path, v).await;
            assert!(status.is_client_error(), "{err}");
            assert_eq!(original, state(&app).await);
        }
    }
}
#[tokio::test]
async fn remittance_preview_is_reversible_and_atomic_with_adjustments_and_zero_responses() {
    let app = test_app();
    let a = submit(&app, "A").await;
    let b = submit(&app, "B").await;
    let original = state(&app).await;
    let data = remit(json!([response(&a, 5000), response(&b, 0)]), 5000);
    let preview = post_ok(&app, PREVIEW, data.clone()).await;
    assert_eq!(preview["adjustment_cents"], 2000);
    assert_eq!(preview["allocated_cents"], 5000);
    assert_eq!(state(&app).await, original);
    let input = json!({"request":data,"review":preview,"confirm":true});
    let receipt = post_ok(&app, POST, input.clone()).await;
    assert_eq!(post_ok(&app, POST, input).await, receipt);
    assert_eq!(request(&app, "POST", PREVIEW, data).await.0, 409);
    let s = state(&app).await;
    assert_eq!(s["claims"][0]["paid_cents"], 5000);
    assert_eq!(s["claims"][1]["paid_cents"], 0);
    assert!(s["claims"][1]["payment_id"].is_null());
    assert_eq!(s["claim_outcomes"].as_array().unwrap().len(), 2);
    assert_eq!(s["claim_outcomes"][0]["writeoffs_posted"], true);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 5);
    assert_eq!(s["allocations"].as_array().unwrap().len(), 3);
    for (idx, expected) in [(0, 4000), (1, 9000)] {
        let (_, summary) = request(
            &app,
            "GET",
            &format!("/api/patients/{}/account", s["claims"][idx]["patient_id"]),
            json!(null),
        )
        .await;
        assert_eq!(summary["balance_cents"], expected);
    }
}
#[tokio::test]
async fn stale_remittance_requires_fresh_review_after_an_intervening_credit() {
    let app = test_app();
    let a = submit(&app, "A").await;
    let mut data = remit(json!([response(&a, 7500)]), 7500);
    data["post_writeoffs"] = json!(false);
    let preview = post_ok(&app, PREVIEW, data.clone()).await;
    let payment=post_ok(&app,"/api/ledger",json!({"patient_id":a["patient_id"],"kind":"payment","description":"Patient","amount_cents":8000})).await;
    let charge = state(&app).await["ledger"][0]["id"].clone();
    post_ok(&app,"/api/allocations/create",json!({"patient_id":a["patient_id"],"charge_id":charge,"credit_id":payment["id"],"amount_cents":8000})).await;
    let before = state(&app).await;
    assert_eq!(
        request(
            &app,
            "POST",
            POST,
            json!({"request":data,"review":preview,"confirm":true})
        )
        .await
        .0,
        409
    );
    assert_eq!(state(&app).await, before);
    let recalculated = post_ok(&app, PREVIEW, data.clone()).await;
    assert_eq!(recalculated["unallocated_cents"], 5500);
    post_ok(
        &app,
        POST,
        json!({"request":data,"review":recalculated,"confirm":true}),
    )
    .await;
    let s = state(&app).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 3);
    assert_eq!(s["claim_outcomes"][0]["writeoffs_posted"], false);
}
#[tokio::test]
async fn revenue_worklists_are_protected_and_billing_receives_only_service_fields() {
    let (app, admin, _) = demo_with_admin().await;
    let (_, plan) = authenticated_request(
        &app,
        &admin,
        "POST",
        "/api/insurance_plans",
        json!({"carrier":"Example carrier","plan_name":"A"}),
    )
    .await;
    let (_,e)=authenticated_request(&app,&admin,"POST","/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"effective_date":"2020-01-01","subscriber_name":"Alex","subscriber_id":"A1"})).await;
    let (_,document)=authenticated_request(&app,&admin,"POST","/api/documents",json!({"patient_id":1,"name":"Private.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(b"%PDF-1.5 Sample")})).await;
    for role in ["clinician", "billing", "receptionist", "read_only"] {
        let token = demo_staff(&app, &admin, role).await;
        let (_, s) = authenticated_request(&app, &token, "GET", "/api/state", json!(null)).await;
        let today = Local::now().date_naive();
        let mut input = json!({"patient_id":1,"enrollment_id":e["id"],"narrative":"Test","service_date":today,"follow_up":today,"procedure_ids":[3],"document_ids":[document["id"]],"expected_lines":[{"procedure_id":3,"tooth":"","surfaces":"","fee_cents":8500,"description":"Demonstration examination","code":"DEMO-EXAM"}]});
        let path = "/api/revenue/preauthorizations";
        assert_eq!(
            authenticated_request(&app, &token, "POST", path, input.clone())
                .await
                .0,
            403
        );
        if role == "billing" {
            assert_eq!(s["procedures"], json!([]));
            assert_eq!(s["documents"], json!([]));
            assert_eq!(s["billable_services"][0]["code"], "DEMO-EXAM");
            assert!(s["billable_services"][0].get("notes").is_none());
            input["document_ids"] = json!([]);
            let (status, out) = authenticated_request(&app, &token, "POST", path, input).await;
            assert_eq!(status, 201, "{out}");
        } else {
            assert!(s.get("billable_services").is_none());
            if role == "read_only" {
                assert_eq!(s["preauthorizations"].as_array().unwrap().len(), 1);
            } else {
                assert_eq!(s["preauthorizations"], json!([]));
            }
        }
    }
}
#[tokio::test]
async fn all_payments_on_one_remittance_share_a_deposit() {
    let app = test_app();
    let a = submit(&app, "First").await;
    let b = submit(&app, "Second").await;
    let data = remit(json!([response(&a, 2000), response(&b, 3000)]), 5000);
    let preview = post_ok(&app, PREVIEW, data.clone()).await;
    let receipt = post_ok(
        &app,
        POST,
        json!({"request":data,"review":preview,"confirm":true}),
    )
    .await;
    let mut slip = json!({"request_id":"remittance-00001","reference":"EFT transfer","bank":"1000","day":Local::now().date_naive(),
        "ledger_ids":[receipt["links"][0]["payment_id"]],"expected_cents":2000,"confirm":true});
    let path = "/api/books/deposits";
    assert_eq!(request(&app, "POST", path, slip.clone()).await.0, 422);
    slip["ledger_ids"] = json!([
        receipt["links"][0]["payment_id"],
        receipt["links"][1]["payment_id"]
    ]);
    slip["expected_cents"] = json!(5000);
    assert_eq!(post_ok(&app, path, slip).await["methods"]["eft"], 5000);
}
