use super::eligibility::{body, decision, get, open, path, post, reply, setup, today};
use super::*;
const CHECK: &str = "/api/benefits/271/check";
const PREVIEW: &str = "/api/benefits/271/preview";
const SAVE: &str = "/api/benefits/271/record";
const EB: &str = concat!(
    "EB*1**35~",
    "EB*F*IND*35*GP*PPO*23*1800*****Y~",
    "EB*F*IND*35*GP*PPO*29*1425*****Y~",
    "EB*C*IND*35*GP*PPO*23*75*****Y~",
    "EB*C*IND*35*GP*PPO*29*20*****Y~",
    "EB*F*FAM*35*GP*PPO*23*3600*****Y~",
    "EB*C*FAM*35*GP*PPO*23*175*****Y~",
    "EB*F*IND*35*GP*PPO*23*900*****N~",
    "EB*F*IND*35*GP*PPO*29*500*****N~"
);
async fn verified(a: &Router, t: &str, segments: &str) -> Value {
    let q = open(a, t, today(), 1).await;
    let r = post(a, t, &path(&q, "import"), body(&reply(&q, segments)), 200).await;
    post(a, t, &path(&q, "review"), decision(&r, "verified"), 200).await;
    json!({"inquiry_id":q["id"],"patient_id":1})
}
fn group<'a>(check: &'a Value, network: &str) -> &'a Value {
    check["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["network"] == network)
        .unwrap()
}
fn draft(check: &Value, fields: Value) -> Value {
    json!({"inquiry_id":check["inquiry_id"],"patient_id":1,"stamp":check["stamp"],"group_id":group(check,"Y")["id"],"fields":fields,"reason":"Reviewed PPO – individual member note"})
}
fn approved(d: &Value, p: &Value) -> Value {
    json!({"draft":d,"stamp":p["stamp"],"confirm":true,"shared_checked":true,"usage_checked":true,"network_checked":true,"decrease_checked":true,"request_id":"publish-benefits-response-001"})
}
async fn usage(a: &Router, t: &str, e: &Value) -> Value {
    post(
        a,
        t,
        "/api/benefits/balance",
        json!({"patient_id":1,"enrollment_id":e["id"],"service_date":today()}),
        200,
    )
    .await
}
#[tokio::test]
async fn payer_benefits_sign_selected_plan_and_patient_amounts_once_as_a_single_review() {
    let (a, t, _) = demo_with_admin().await;
    let e = setup(&a, &t, 1).await;
    let other=post(&a,&t,"/api/enrollments",json!({"patient_id":4,"plan_id":e["plan_id"],"relationship":"child","subscriber_name":"Alex Rivera","subscriber_id":"FAMILY1","effective_date":"2021-01-01"}),201).await;
    let billing = demo_staff(&a, &t, "billing").await;
    let query = verified(&a, &t, EB).await;
    let c = post(&a, &billing, CHECK, query.clone(), 200).await;
    assert_eq!(c["impact"]["patients"], 2);
    assert_eq!(group(&c, "N")["fields"][0]["after_cents"], 90000);
    assert_eq!(group(&c, "Y")["fields"][1]["after_cents"], 37500);
    post(
        &a,
        &billing,
        PREVIEW,
        draft(&c, json!(["outside_used"])),
        422,
    )
    .await;
    post(
        &a,
        &billing,
        PREVIEW,
        draft(&c, json!(["maximum", "maximum"])),
        422,
    )
    .await;
    let d = draft(
        &c,
        json!([
            "maximum",
            "outside_used",
            "deductible",
            "outside_met",
            "family_maximum",
            "family_deductible"
        ]),
    );
    let preview = post(&a, &billing, PREVIEW, d.clone(), 200).await;
    assert_eq!(preview["changes"].as_array().unwrap().len(), 6);
    let sign = approved(&d, &preview);
    for key in [
        "shared_checked",
        "usage_checked",
        "network_checked",
        "confirm",
    ] {
        let mut bad = sign.clone();
        bad[key] = json!(false);
        post(&a, &billing, SAVE, bad, 422).await;
    }
    assert_eq!(usage(&a, &t, &e).await["individual"]["annual_max_cents"], 0);
    let r = post(&a, &billing, SAVE, sign.clone(), 200).await;
    assert_eq!(post(&a, &billing, SAVE, sign.clone(), 200).await, r);
    let mut repeated = sign;
    repeated["request_id"] = json!("duplicate-response-replay");
    post(&a, &billing, SAVE, repeated, 409).await;
    post(&a, &billing, CHECK, query, 409).await;
    let state = get(&a, &t, "/api/state").await;
    assert_eq!(state["payer_benefit_reviews"], json!([r]));
    for k in ["plan_term_changes", "benefit_calendars", "benefit_usage"] {
        assert_eq!(state[k].as_array().unwrap().len(), 1, "{k}");
    }
    for k in ["plan_term_changes", "benefit_calendars"] {
        assert!(!state[k].to_string().contains("individual member note"));
    }
    assert_eq!(state["ledger"], json!([]));
    let s = usage(&a, &t, &e).await;
    assert_eq!(s["individual"]["annual_max_cents"], 180000);
    assert_eq!(s["individual"]["used_cents"], 37500);
    assert_eq!(s["individual"]["remaining_cents"], 142500);
    assert_eq!(s["individual"]["unmet_cents"], 2000);
    assert_eq!(s["family"]["remaining_cents"], 322500);
    assert_eq!(s["family"]["unmet_cents"], 12000);
    let family = post(
        &a,
        &t,
        "/api/benefits/balance",
        json!({"patient_id":4,"enrollment_id":other["id"],"service_date":today()}),
        200,
    )
    .await;
    assert_eq!(family["individual"]["used_cents"], 0);
    assert_eq!(family["family"]["used_cents"], 37500);
    let reviewed = get(
        &a,
        &t,
        &format!(
            "/api/eligibility/queue?date_from={}&date_to={}&patient_id=1",
            today(),
            today()
        ),
    )
    .await;
    assert_eq!(reviewed[0]["status"], "changed");
}
#[tokio::test]
async fn payer_benefits_ambiguous_and_qualified_rows_are_manual_only() {
    let (a, t, _) = demo_with_admin().await;
    setup(&a, &t, 1).await;
    let eb = concat!(
        "EB*1**35~",
        "EB*F*IND*35***23*800*****Y~EB*F*IND*35***23*1000*****Y~",
        "EB*C*IND*35***23*50*****Y*AD:D1234~",
        "EB*F*FAM*35***23*4000*****Y~MSG*Some services excluded~",
        "EB*C*FAM*35***23*100*****Y~III*ZZ*P~",
        "EB*C*IND*35***23*50~EB*F*IND*30^35***23*800*****Y~"
    );
    let q = verified(&a, &t, eb).await;
    let view = post(&a, &t, CHECK, q, 200).await;
    let group = group(&view, "Y");
    assert_eq!(view["manual"].as_array().unwrap().len(), 2);
    assert_eq!(group["fields"].as_array().unwrap().len(), 4);
    for field in group["fields"].as_array().unwrap() {
        assert_eq!(field["changed"], false);
        assert!(field["issue"].is_string());
        post(&a, &t, PREVIEW, draft(&view, json!([field["key"]])), 422).await;
    }
}
#[tokio::test]
async fn payer_benefits_check_both_permissions_patient_and_every_affected_record_before_writes() {
    let (a, t, _) = demo_with_admin().await;
    let e = setup(&a, &t, 1).await;
    let q = verified(&a, &t, EB).await;
    let c = post(&a, &t, CHECK, q.clone(), 200).await;
    let d = draft(&c, json!(["maximum", "outside_used"]));
    let p = post(&a, &t, PREVIEW, d.clone(), 200).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let other = demo_staff(&a, &t, role).await;
        post(&a, &other, CHECK, q.clone(), 403).await;
        post(&a, &other, SAVE, approved(&d, &p), 403).await;
    }
    let limited = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    post(&a, &limited, CHECK, q.clone(), 403).await;
    post(&a, &limited, SAVE, approved(&d, &p), 403).await;
    let mut mismatch = q.clone();
    mismatch["patient_id"] = json!(4);
    let (status, _) = authenticated_request(&a, &t, "POST", CHECK, mismatch).await;
    assert_eq!(status, 422);
    post(&a,&t,"/api/enrollments",json!({"patient_id":4,"plan_id":e["plan_id"],"subscriber_name":"Jamie Chen","subscriber_id":"B23","effective_date":"2021-01-01"}),201).await;
    post(&a, &t, SAVE, approved(&d, &p), 409).await;
    let c = post(&a, &t, CHECK, q, 200).await;
    let d = draft(&c, json!(["maximum", "outside_used"]));
    let p = post(&a, &t, PREVIEW, d.clone(), 200).await;
    let balance = usage(&a, &t, &e).await;
    post(&a,&t,"/api/benefits/record",json!({"patient_id":1,"enrollment_id":e["id"],"service_date":today(),"used_cents":3200,"deductible_cents":1100,"source":"Reviewed outside care","digest":balance["digest"],"confirm":true,"request_id":"outside-update-after-preview"}),200).await;
    post(&a, &t, SAVE, approved(&d, &p), 409).await;
    let s = get(&a, &t, "/api/state").await;
    assert_eq!(s["insurance_plans"][0]["annual_max_cents"], 0);
    assert_eq!(s["payer_benefit_reviews"], json!([]));
    assert_eq!(s["benefit_usage"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn payer_benefits_usage_only_preserves_unselected_amount_and_the_service_date_verification() {
    let (a, t, _) = demo_with_admin().await;
    let e = setup(&a, &t, 1).await;
    let prior = usage(&a, &t, &e).await;
    post(&a,&t,"/api/benefits/record",json!({"patient_id":1,"enrollment_id":e["id"],"service_date":today(),"used_cents":3200,"deductible_cents":1100,"source":"Earlier outside care","digest":prior["digest"],"confirm":true,"request_id":"outside-before-payer-271"}),200).await;
    let q = verified(
        &a,
        &t,
        "EB*1**35~EB*F*IND*35***23*0*****Y~EB*F*IND*35***29*0*****Y~",
    )
    .await;
    let c = post(&a, &t, CHECK, q, 200).await;
    let d = draft(&c, json!(["outside_used"]));
    let p = post(&a, &t, PREVIEW, d.clone(), 200).await;
    assert_eq!(p["shared"], false);
    assert_eq!(p["decrease"], true);
    let mut v = approved(&d, &p);
    v["shared_checked"] = json!(false);
    v["decrease_checked"] = json!(false);
    post(&a, &t, SAVE, v.clone(), 422).await;
    v["decrease_checked"] = json!(true);
    let signed = post(&a, &t, SAVE, v, 200).await;
    let now = usage(&a, &t, &e).await;
    assert_eq!(now["outside"]["used_cents"], 0);
    assert_eq!(now["outside"]["deductible_cents"], 1100);
    assert_eq!(now["history"].as_array().unwrap().len(), 2);
    assert_eq!(now["outside"]["id"], signed["published"]["usage_id"]);
    let state = get(&a, &t, "/api/state").await;
    assert_eq!(state["plan_term_changes"], json!([]));
    assert_eq!(state["benefit_calendars"], json!([]));
    let visits = get(
        &a,
        &t,
        &format!(
            "/api/eligibility/queue?date_from={}&date_to={}&patient_id=1",
            today(),
            today()
        ),
    )
    .await;
    assert_eq!(visits[0]["status"], "verified");
}
#[tokio::test]
async fn payer_benefits_unavailable_usage_store_rolls_back_the_earlier_shared_publication() {
    let (a, t, db) = demo_with_admin().await;
    setup(&a, &t, 1).await;
    let query = verified(&a, &t, EB).await;
    let c = post(&a, &t, CHECK, query.clone(), 200).await;
    let d = draft(&c, json!(["maximum", "outside_used", "family_maximum"]));
    let p = post(&a, &t, PREVIEW, d.clone(), 200).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER hold_usage BEFORE INSERT ON records WHEN new.kind='benefit_usage' BEGIN SELECT RAISE(ABORT,'test usage failure'); END;").unwrap();
    let (status, _) = authenticated_request(&a, &t, "POST", SAVE, approved(&d, &p)).await;
    assert!(!status.is_success());
    let s = get(&a, &t, "/api/state").await;
    assert_eq!(s["insurance_plans"][0]["annual_max_cents"], 0);
    for k in [
        "benefit_calendars",
        "plan_term_changes",
        "benefit_usage",
        "payer_benefit_reviews",
    ] {
        assert_eq!(s[k], json!([]), "{k}");
    }
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER hold_usage;")
        .unwrap();
    assert_eq!(post(&a, &t, CHECK, query, 200).await["stamp"], c["stamp"]);
    post(&a, &t, SAVE, approved(&d, &p), 200).await;
}
