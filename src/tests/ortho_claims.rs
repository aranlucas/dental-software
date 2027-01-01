use super::*;
use super::{
    ortho::{call, date_at, start},
    ortho_billing as billing,
};
const QUEUE: &str = "/api/ortho-claims/queue";
const RULES: &str = "/api/ortho-claims/rules";
const PREVIEW: &str = "/api/ortho-claims/preview";
const CREATE: &str = "/api/ortho-claims/create";
async fn queue(a: &Router, t: &str) -> Value {
    call(a, t, QUEUE, Value::Null, 200).await
}
async fn state(a: &Router, t: &str) -> Value {
    call(a, t, "/api/state", Value::Null, 200).await
}
async fn setup(a: &Router, t: &str) -> (Value, Value, Value) {
    let c = start(a, t).await;
    let mut terms = billing::terms();
    terms["start"] = date_at(-60);
    terms["end"] = date_at(310);
    terms["first_due"] = date_at(-30);
    let s = billing::post(a, t, billing::action(&c, &Value::Null, "schedule", terms)).await;
    let linked = billing::post(a, t, billing::link(&c, &s)).await;
    let plan = call(
        a,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Example Dental","plan_name":"Test dental coverage"}),
        201,
    )
    .await;
    let e=call(a,t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"EX-1","relationship":"self","effective_date":"2020-01-01"}),201).await;
    let option = &queue(a, t).await["setups"][0]["payers"][0];
    let rule = json!({"patient_id":1,"case_id":c["case_id"],"enrollment_id":e["id"],"schedule_id":s["id"],"coverage_version":option["version"],"placement_date":date_at(-60),"interval":3,"months":18,"first_due":date_at(-14),"active":true,"reason":"Carrier test","request_id":"ortho-claim-rule-001","last_id":null,"confirm":true});
    (plan, rule, linked)
}
fn item(r: &Value) -> Value {
    json!({"rule_id":r["id"],"key":"visit-1","procedure_id":3,"claim_id":null,"remaining":16})
}
async fn request(a: &Router, t: &str, item: Value) -> Value {
    let p = call(a, t, PREVIEW, json!({"items":[item]}), 200).await;
    assert_eq!(p["total_cents"], 8500);
    assert_eq!(p["rows"][0]["service_date"], date_at(0));
    json!({"items":[item],"request_id":"ortho-claims-test-create-1","confirm":true,"digest":p["digest"]})
}
#[tokio::test]
async fn ortho_claims_an_eligible_stage_is_a_draft_once_and_test_file_uses_actual_service_and_placement()
 {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let (plan, rule, _) = setup(&a, &t).await;
    let r = call(&a, &bill, RULES, rule.clone(), 200).await;
    assert_eq!(call(&a, &bill, RULES, rule, 200).await, r);
    assert_eq!(
        queue(&a, &bill).await["rows"][0]["message"],
        "Service not completed"
    );
    let charge = billing::complete(&a, &t).await;
    let line = &queue(&a, &bill).await["rows"][0];
    assert_eq!(line["status"], "ready");
    assert_eq!(line["due"], date_at(-14));
    let before = state(&a, &t).await;
    let q = request(&a, &bill, item(&r)).await;
    assert_eq!(state(&a, &t).await, before);
    let saved = call(&a, &bill, CREATE, q.clone(), 200).await;
    assert_eq!(call(&a, &bill, CREATE, q, 200).await, saved);
    let now = state(&a, &t).await;
    assert_eq!(now["ledger"], json!([charge]));
    let claim = &now["claims"][0];
    assert_eq!(claim["status"], "draft");
    assert_eq!(claim["service_date"], date_at(0));
    assert_eq!(claim["orthodontics"]["remaining"], 16);
    assert_eq!(queue(&a, &bill).await["rows"][0]["status"], "claimed");
    call(&a, &bill, PREVIEW, json!({"items":[item(&r)]}), 409).await;
    let (s, o) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/claims/{}/status", claim["id"]),
        json!({"status":"ready"}),
    )
    .await;
    assert_eq!(s, 200, "{o}");
    call(
        &a,
        &t,
        "/api/exchange/profiles",
        super::exchange::profile(&plan),
        200,
    )
    .await;
    let candidates = super::exchange::ready(&a, &bill).await;
    let packet = call(&a, &bill, "/api/exchange/preview", candidates, 200).await;
    let edi = packet["data"].as_str().unwrap();
    let date = |n| date_at(n).as_str().unwrap().replace('-', "");
    assert!(
        edi.contains(&format!(
            "DTP*452*D8*{}~\r\nDTP*472*D8*{}~\r\nDN1*18*16**Y~",
            date(-60),
            date(0)
        )),
        "{edi}"
    );
    assert_eq!(&edi[102..106], "T*:~");
    assert!(!edi.contains("clinical"));
}
#[tokio::test]
async fn ortho_claims_can_tag_existing_single_service_drafts_and_reject_stale_review() {
    let (a, t, _) = demo_with_admin().await;
    let (_, rule, _) = setup(&a, &t).await;
    let r = call(&a, &t, RULES, rule, 200).await;
    billing::complete(&a, &t).await;
    let q = request(&a, &t, item(&r)).await;
    let existing = call(
        &a,
        &t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":r["enrollment_id"],"procedure_ids":[3]}),
        201,
    )
    .await;
    call(&a, &t, CREATE, q, 409).await;
    let mut choice = item(&r);
    choice["claim_id"] = existing["id"].clone();
    let req = request(&a, &t, choice).await;
    let saved = call(&a, &t, CREATE, req, 200).await;
    assert_eq!(saved["claim_ids"], json!([existing["id"]]));
    let s = state(&a, &t).await;
    assert_eq!(s["claims"].as_array().unwrap().len(), 1);
    assert_eq!(s["claims"][0]["lines"], existing["lines"]);
    assert_eq!(s["claims"][0]["orthodontics"]["months"], 18);
}
#[tokio::test]
async fn ortho_claims_frequency_pause_and_later_versions_guard_the_reviewed_batch() {
    let (a, t, _) = demo_with_admin().await;
    let (_, mut rule, _) = setup(&a, &t).await;
    billing::complete(&a, &t).await;
    rule["first_due"] = date_at(2);
    let first = call(&a, &t, RULES, rule.clone(), 200).await;
    assert_eq!(queue(&a, &t).await["rows"][0]["status"], "future");
    call(&a, &t, PREVIEW, json!({"items":[item(&first)]}), 409).await;
    rule["request_id"] = json!("ortho-claim-rule-test-2");
    rule["first_due"] = json!("");
    rule["interval"] = json!(0);
    call(&a, &t, RULES, rule.clone(), 409).await;
    rule["last_id"] = first["id"].clone();
    let second = call(&a, &t, RULES, rule.clone(), 200).await;
    let q = request(&a, &t, item(&second)).await;
    rule["request_id"] = json!("ortho-claim-rule-test-3");
    rule["last_id"] = second["id"].clone();
    rule["active"] = json!(false);
    call(&a, &t, RULES, rule, 200).await;
    call(&a, &t, CREATE, q, 409).await;
    let rows = queue(&a, &t).await["rows"].as_array().unwrap().clone();
    assert!(rows.iter().all(|r| r["status"] == "paused"));
    assert_eq!(state(&a, &t).await["claims"], json!([]));
}
#[tokio::test]
async fn ortho_claims_private_rule_draft_creation_and_audit_roll_back_together() {
    let (a, t, db) = demo_with_admin().await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["claims"])).await;
    let (_, rule, _) = setup(&a, &t).await;
    call(&a, &limited, RULES, rule.clone(), 403).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let token = demo_staff(&a, &t, role).await;
        call(
            &a,
            &token,
            QUEUE,
            Value::Null,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &token, RULES, rule.clone(), 403).await;
        call(&a, &token, PREVIEW, json!({}), 403).await;
        call(&a, &token, CREATE, json!({}), 403).await;
    }
    for (k, x) in [
        ("patient_id", json!(4)),
        ("months", json!(241)),
        ("interval", json!(5)),
        ("placement_date", date_at(1)),
        ("first_due", date_at(-61)),
    ] {
        let mut invalid = rule.clone();
        invalid[k] = x;
        call(&a, &t, RULES, invalid, 422).await;
    }
    let r = call(&a, &t, RULES, rule, 200).await;
    let charge = billing::complete(&a, &t).await;
    let x = item(&r);
    call(&a, &t, PREVIEW, json!({"items":[x,x]}), 422).await;
    let mut invalid = x.clone();
    invalid["remaining"] = json!(19);
    call(&a, &t, PREVIEW, json!({"items":[invalid]}), 422).await;
    let req = request(&a, &t, x).await;
    call(&a, &limited, CREATE, req.clone(), 403).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER deny_ortho_run BEFORE INSERT ON records WHEN NEW.kind='ortho_claim_runs' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, CREATE, req, 500).await;
    let s = state(&a, &t).await;
    assert_eq!(s["claims"], json!([]));
    assert_eq!(s["ledger"], json!([charge]));
}
