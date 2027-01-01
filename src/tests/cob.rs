use super::*;
const QUEUE: &str = "/api/cob/queue";
const NEXT: &str = "/api/cob/next";
const EXTERNAL: &str = "/api/cob/external";
const REVIEW: &str = "/api/cob/review";
async fn post(app: &Router, t: &str, path: &str, data: Value, expected: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, data).await;
    assert_eq!(s, expected, "{path} {out}");
    out
}
async fn get(app: &Router, t: &str, path: &str) -> Value {
    let (s, out) = authenticated_request(app, t, "GET", path, Value::Null).await;
    assert_eq!(s, 200, "{path} {out}");
    out
}
async fn item(app: &Router, t: &str, id: &Value) -> Value {
    let queue = get(app, t, QUEUE).await;
    queue["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| &e["claim_id"] == id)
        .unwrap_or_else(|| panic!("Missing claim {id} {queue}"))
        .clone()
}
async fn enroll(app: &Router, t: &str, priority: i64) -> Value {
    let plan = post(
        app,
        t,
        "/api/insurance_plans",
        json!({"carrier":format!("Fictional {priority}"),"plan_name":"Example"}),
        201,
    )
    .await;
    post(app,t,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":format!("MEMBER-{priority}"),"priority":priority,"effective_date":"2020-01-01"}),201).await
}
async fn claim(app: &Router, t: &str, e: &Value) -> Value {
    post(app, t, "/api/procedures/3/complete", json!({}), 200).await;
    post(
        app,
        t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":[3]}),
        201,
    )
    .await
}
async fn update(app: &Router, t: &str, id: &Value, status: &str, expected: u16) -> Value {
    let (s, v) = authenticated_request(
        app,
        t,
        "PUT",
        &format!("/api/claims/{id}/status"),
        json!({"status":status}),
    )
    .await;
    assert_eq!(s, expected, "{v}");
    v
}
fn line(amount: i64) -> Value {
    json!({"procedure_id":3,"payment_cents":amount,"writeoff_cents":0,"deductible_cents":0})
}
async fn respond(app: &Router, t: &str, claim: &Value, amount: i64) -> Value {
    let id = &claim["id"];
    if claim["status"] == "draft" {
        update(app, t, id, "ready", 200).await;
    }
    let mut c = update(app, t, id, "submitted", 200).await;
    if amount > 0 {
        c = post(
            app,
            t,
            &format!("/api/claims/{id}/receive"),
            json!({"amount_cents":amount}),
            200,
        )
        .await;
    }
    post(
        app,
        t,
        &format!("/api/claims/{id}/outcomes"),
        json!({"expected":c,"revision":0,"lines":[line(amount)],"note":"Test payer advice"}),
        200,
    )
    .await
}
fn following(c: &Value) -> Value {
    json!({"patient_id":1,"claim_id":c["claim_id"],"expected":c["next"],"procedure_ids":[3],"request_id":format!("followup-draft-claim-{}",c["claim_id"]),"confirm":true})
}
fn review(c: &Value) -> Value {
    json!({"patient_id":1,"claim_id":c["claim_id"],"expected":c["assessment"],"prior_id":c["review_id"],"note":"Checked fictional outcomes","confirm":true,"request_id":format!("review-approval-{}-{}",c["claim_id"],c["review_id"])})
}
fn external(c: &Value, payer: &Value) -> Value {
    json!({"patient_id":1,"claim_id":c["claim_id"],"enrollment_id":payer["id"],"response_date":Local::now().date_naive(),"reference":"EOB-OUT-1","note":"Fictional account history","lines":[line(1700)],"confirm":true,"request_id":"external-outcome-0001","expected":c["assessment"]})
}
fn batch(id: &Value, status: &str) -> Value {
    json!({"target":status,"acknowledged":true,"reference":format!("DEMO-{status}"),"items":[{"id":id,"patient_id":1,"total_cents":8500,"last_activity_id":null}]})
}
#[tokio::test]
async fn next_payer_uses_service_date_order_and_pending_claims_wait_for_prior_results() {
    let (app, t, _) = demo_with_admin().await;
    let primary = enroll(&app, &t, 2).await;
    let secondary = enroll(&app, &t, 8).await;
    let p = claim(&app, &t, &primary).await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let bill = demo_staff(&app, &t, "billing").await;
    let viewer = demo_staff(&app, &t, "read_only").await;
    assert_eq!(
        authenticated_request(&app, &desk, "GET", QUEUE, Value::Null)
            .await
            .0,
        403
    );
    let suggestion = item(&app, &viewer, &p["id"]).await;
    assert_eq!(suggestion["next"]["ordinal"], 2);
    assert_eq!(suggestion["next"]["payer"]["priority"], 8);
    let payload = following(&suggestion);
    post(&app, &desk, NEXT, payload.clone(), 403).await;
    post(&app, &viewer, NEXT, payload.clone(), 403).await;
    let mut forged = payload.clone();
    forged["procedure_ids"] = json!([6]);
    post(&app, &bill, NEXT, forged, 422).await;
    let link = post(&app, &bill, NEXT, payload.clone(), 200).await;
    assert_eq!(post(&app, &bill, NEXT, payload, 200).await, link);
    let id = &link["claim_id"];
    let q = item(&app, &bill, id).await;
    assert_eq!(q["status"], "waiting");
    assert_eq!(q["assessment"]["lines"][0]["prior"][0]["status"], "waiting");
    post(&app, &bill, REVIEW, review(&q), 409).await;
    post(&app, &bill, EXTERNAL, external(&q, &primary), 409).await;
    update(&app, &bill, id, "ready", 409).await;
    post(&app, &bill, "/api/revenue/batches", batch(id, "ready"), 409).await;
    let before = get(&app, &t, "/api/state").await;
    assert_eq!(before["claims"][1]["enrollment_id"], secondary["id"]);
    assert_eq!(before["claim_batches"], json!([]));
    assert_eq!(before["ledger"].as_array().unwrap().len(), 1);
    respond(&app, &bill, &p, 3500).await;
    post(&app, &bill, REVIEW, review(&q), 409).await;
    let now = item(&app, &bill, id).await;
    assert_eq!(now["status"], "review");
    assert_eq!(now["assessment"]["remaining_cents"], 5000);
    let record = post(&app, &bill, REVIEW, review(&now), 200).await;
    assert_eq!(post(&app, &bill, REVIEW, review(&now), 200).await, record);
    let released = post(
        &app,
        &bill,
        "/api/revenue/batches",
        batch(id, "submitted"),
        201,
    )
    .await;
    assert_eq!(
        released["claims"][0]["coordination"]["review_id"],
        record["id"]
    );
    assert_eq!(
        released["claims"][0]["coordination"]["assessment"]["prior_paid_cents"],
        3500
    );
    assert!(!released.to_string().contains("Checked fictional outcomes"));
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 2);
    assert_eq!(s["claims"][1]["total_cents"], 8500);
    assert_eq!(s["claims"][1]["status"], "submitted");
    assert_eq!(
        get(&app, &desk, "/api/state").await["coordination_reviews"],
        json!([])
    );
}
#[tokio::test]
async fn zero_response_then_a_new_payment_invalidates_approval_until_reconciled() {
    let (app, t, _) = demo_with_admin().await;
    let primary = enroll(&app, &t, 1).await;
    let secondary = enroll(&app, &t, 2).await;
    let p = claim(&app, &t, &primary).await;
    let s = claim(&app, &t, &secondary).await;
    let id = &s["id"];
    respond(&app, &t, &p, 0).await;
    let row = item(&app, &t, id).await;
    assert_eq!(row["assessment"]["complete"], true);
    let original = post(&app, &t, REVIEW, review(&row), 200).await;
    let paid = post(
        &app,
        &t,
        &format!("/api/claims/{}/receive", p["id"]),
        json!({"amount_cents":4250}),
        200,
    )
    .await;
    update(&app, &t, id, "submitted", 409).await;
    assert_eq!(item(&app, &t, id).await["status"], "waiting");
    post(
        &app,
        &t,
        &format!("/api/claims/{}/outcomes", p["id"]),
        json!({"expected":paid,"revision":1,"lines":[line(4250)],"note":"Payer correction"}),
        200,
    )
    .await;
    let after = item(&app, &t, id).await;
    assert_eq!(after["status"], "changed");
    assert_eq!(after["assessment"]["remaining_cents"], 4250);
    update(&app, &t, id, "submitted", 409).await;
    let corrected = post(&app, &t, REVIEW, review(&after), 200).await;
    assert_eq!(corrected["prior_id"], original["id"]);
    update(&app, &t, id, "submitted", 200).await;
    let state = get(&app, &t, "/api/state").await;
    assert_eq!(state["coordination_reviews"][0], original);
    assert_eq!(state["ledger"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn outside_eob_is_only_evidence_and_may_be_corrected_until_a_matching_claim_is_recorded() {
    let (app, t, _) = demo_with_admin().await;
    let primary = enroll(&app, &t, 1).await;
    let secondary = enroll(&app, &t, 4).await;
    let s = claim(&app, &t, &secondary).await;
    let row = item(&app, &t, &s["id"]).await;
    let payload = external(&row, &primary);
    for (k, value) in [
        ("enrollment_id", secondary["id"].clone()),
        ("patient_id", json!(4)),
        ("lines", json!([line(9000)])),
        ("lines", json!([line(1), line(1)])),
    ] {
        let mut v = payload.clone();
        v[k] = value;
        post(&app, &t, EXTERNAL, v, 422).await;
    }
    let old = post(&app, &t, EXTERNAL, payload.clone(), 200).await;
    assert_eq!(post(&app, &t, EXTERNAL, payload, 200).await, old);
    let revised = item(&app, &t, &s["id"]).await;
    assert_eq!(revised["assessment"]["remaining_cents"], 6800);
    let mut v = external(&revised, &primary);
    v["lines"] = json!([line(3000)]);
    v["request_id"] = json!("external-correction-12345");
    let corrected = post(&app, &t, EXTERNAL, v, 200).await;
    assert_eq!(corrected["supersedes"], json!([old["id"]]));
    post(&app, &t, REVIEW, review(&revised), 409).await;
    let row = item(&app, &t, &s["id"]).await;
    post(&app, &t, REVIEW, review(&row), 200).await;
    let frozen = get(&app, &t, "/api/state").await;
    assert_eq!(frozen["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(frozen["external_eobs"][0], old);
    claim(&app, &t, &primary).await;
    update(&app, &t, &s["id"], "submitted", 409).await;
}
#[tokio::test]
async fn adding_coverage_after_a_receipt_keeps_the_earlier_service_and_supports_a_third_payer() {
    let (app, t, _) = demo_with_admin().await;
    let primary = enroll(&app, &t, 1).await;
    let p = claim(&app, &t, &primary).await;
    respond(&app, &t, &p, 5000).await;
    let secondary = enroll(&app, &t, 3).await;
    let tertiary = enroll(&app, &t, 7).await;
    let q = item(&app, &t, &p["id"]).await;
    let link = post(&app, &t, NEXT, following(&q), 200).await;
    let s = item(&app, &t, &link["claim_id"]).await;
    assert_eq!(
        s["assessment"]["coverage"][1]["enrollment_id"],
        secondary["id"]
    );
    let third = post(&app, &t, NEXT, following(&s), 200).await;
    let current = item(&app, &t, &third["claim_id"]).await;
    assert_eq!(current["status"], "waiting");
    post(&app, &t, REVIEW, review(&s), 200).await;
    let claim = get(&app, &t, "/api/state").await["claims"][1].clone();
    respond(&app, &t, &claim, 1500).await;
    let ready = item(&app, &t, &third["claim_id"]).await;
    assert_eq!(ready["assessment"]["ordinal"], 3);
    assert_eq!(ready["assessment"]["remaining_cents"], 2000);
    assert_eq!(
        ready["assessment"]["coverage"][2]["enrollment_id"],
        tertiary["id"]
    );
    post(&app, &t, REVIEW, review(&ready), 200).await;
}
