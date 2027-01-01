use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const STATEMENT: &str = "/api/benefits/balance";
pub(super) const RECORD: &str = "/api/benefits/record";
pub(super) const CALENDAR: &str = "/api/benefits/calendar";
pub(super) async fn enroll(a: &Router, t: &str, p: &Value, pid: i64, sub: &str) -> Value {
    call(a,t,"/api/enrollments",json!({"patient_id":pid,"plan_id":p["id"],"subscriber_name":"Alex Rivera","subscriber_id":sub,"relationship":if pid==1{"self"}else{"child"},"effective_date":"2020-01-01"}),201).await
}
pub(super) async fn plan(a: &Router, t: &str) -> (Value, Value) {
    let p=call(a,t,"/api/insurance_plans",json!({"carrier":"Example","plan_name":"Test contract","annual_max_cents":100000,"deductible_cents":10000,"coverage_percent":80}),201).await;
    let e = enroll(a, t, &p, 1, "DEMO-123").await;
    (p, e)
}
pub(super) fn terms(p: &Value) -> Value {
    json!({"plan_id":p["id"],"expected_plan":p,"previous_id":null,"family_max_cents":140000,"family_deductible_cents":12000,"renewal_month":3,"source":"Practice verification notes","confirm":true,"request_id":"calendar-creation-01"})
}
pub(super) fn context(e: &Value, day: Value) -> Value {
    json!({"patient_id":e["patient_id"],"enrollment_id":e["id"],"service_date":day})
}
pub(super) async fn balance(a: &Router, t: &str, e: &Value) -> Value {
    call(a, t, STATEMENT, context(e, date_at(0)), 200).await
}
pub(super) fn usage(b: &Value, n: i64, m: i64) -> Value {
    json!({"patient_id":b["patient_id"],"enrollment_id":b["enrollment_id"],"service_date":b["service_date"],"used_cents":n,
   "deductible_cents":m,"source":"Private outside reference","digest":b["digest"],"confirm":true,"request_id":format!("benefit-{}-{}-{}-usage",b["enrollment_id"],n,m)})
}
#[tokio::test]
async fn benefits_service_year_uses_leap_boundaries_and_invalidates_verification_and_obsolete_figures()
 {
    let (a, t, db) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let before = call(&a, &t, STATEMENT, context(&e, json!("2028-02-28")), 200).await;
    assert_eq!(before["from"], "2028-01-01");
    let used = usage(&before, 2000, 100);
    call(&a, &t, RECORD, used, 200).await;
    let v = terms(&p);
    for (k, x, expected) in [
        ("renewal_month", json!(13), 422),
        ("family_max_cents", json!(-1), 422),
        ("family_deductible_cents", json!(""), 422),
        ("previous_id", json!(33), 409),
        ("confirm", json!(false), 422),
        ("source", json!(""), 422),
        ("expected_plan", json!({}), 409),
    ] {
        let mut wrong = v.clone();
        wrong[k] = x;
        call(&a, &t, CALENDAR, wrong, expected).await;
    }
    let r = call(&a, &t, CALENDAR, v.clone(), 200).await;
    assert_eq!(call(&a, &t, CALENDAR, v, 200).await, r);
    let b = call(&a, &t, STATEMENT, context(&e, json!("2028-02-29")), 200).await;
    assert_eq!(b["from"], "2027-03-01");
    assert_eq!(b["through"], "2028-02-29");
    assert_eq!(b["earlier_period_entries"], 1);
    assert_eq!(b["available_cents"], 100000);
    let next = call(&a, &t, STATEMENT, context(&e, json!("2028-03-01")), 200).await;
    assert_eq!(next["from"], "2028-03-01");
    assert_eq!(next["through"], "2029-02-28");
    call(&a, &t, RECORD, usage(&b, 1900, 100), 200).await;
    let revised = call(&a, &t, STATEMENT, context(&e, json!("2028-02-29")), 200).await;
    assert_eq!(revised["earlier_period_entries"], 0);
    assert_eq!(revised["available_cents"], 98100);
    let conn = db.lock().unwrap();
    let verification =
        insurance_verification::snapshot(&conn, "eligibility", e["id"].as_i64().unwrap())
            .ok()
            .unwrap();
    assert_eq!(verification["plan"]["benefit_calendar_id"], r["id"]);
    assert_eq!(
        insurance_verification::snapshot(&conn, "benefits", p["id"].as_i64().unwrap())
            .ok()
            .unwrap()["benefit_calendar_id"],
        r["id"]
    );
}
#[tokio::test]
async fn benefits_family_shared_only_by_matching_subscription_and_one_current_entry_per_enrollment()
{
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let family = enroll(&a, &t, &p, 4, "demo-123").await;
    let separate = enroll(&a, &t, &p, 7, "DEMO-321").await;
    call(&a, &t, CALENDAR, terms(&p), 200).await;
    let before = balance(&a, &t, &e).await;
    let q = usage(&balance(&a, &t, &family).await, 85000, 9500);
    let first = call(&a, &t, RECORD, q.clone(), 200).await;
    assert_eq!(call(&a, &t, RECORD, q, 200).await, first);
    call(&a, &t, RECORD, usage(&before, 14000, 600), 409).await;
    let b = balance(&a, &t, &e).await;
    assert_eq!(b["member_count"], 2);
    assert_eq!(b["available_cents"], 55000);
    assert_eq!(b["unmet_cents"], 2500);
    assert_eq!(b["individual"]["met_cents"], 0);
    for private in ["Private outside", "Jamie Chen", "DEMO-123", "DEMO-321"] {
        assert!(!b.to_string().contains(private));
    }
    let s = balance(&a, &t, &separate).await;
    assert_eq!(s["available_cents"], 100000);
    assert_eq!(s["unmet_cents"], 10000);
    let own = usage(&b, 27000, 900);
    let prev = call(&a, &t, RECORD, own, 200).await;
    let now = balance(&a, &t, &e).await;
    assert_eq!(now["available_cents"], 28000);
    assert_eq!(now["unmet_cents"], 1600);
    let edit = call(&a, &t, RECORD, usage(&now, 21000, 2500), 200).await;
    assert_eq!(edit["previous_id"], prev["id"]);
    let after = balance(&a, &t, &e).await;
    assert_eq!(after["history"].as_array().unwrap().len(), 2);
    assert_eq!(after["available_cents"], 34000);
    assert_eq!(after["unmet_cents"], 0);
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
pub(super) async fn draft(a: &Router, t: &str, e: &Value) -> Value {
    call(a, t, "/api/procedures/3/complete", json!({}), 200).await;
    call(
        a,
        t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":[3]}),
        201,
    )
    .await
}
pub(super) async fn submit(a: &Router, t: &str, r: &Value) {
    for target in ["ready", "submitted"] {
        let (s, v) = authenticated_request(
            a,
            t,
            "PUT",
            &format!("/api/claims/{}/status", r["id"]),
            json!({"status":target}),
        )
        .await;
        assert_eq!(s, 200, "{v}");
    }
}
#[tokio::test]
async fn benefits_pending_payment_and_met_deductible_yield_to_the_reconciled_outcome_once() {
    let (a, t, _) = demo_with_admin().await;
    let (_, e) = plan(&a, &t).await;
    let r = draft(&a, &t, &e).await;
    let b = balance(&a, &t, &e).await;
    assert_eq!(b["unpriced_claims"], 1);
    assert_eq!(b["remaining_cents"], 100000);
    let reserve = |s: &Value, n: i64, m: i64| {
        let mut x = usage(s, n, m);
        x["claim_id"] = r["id"].clone();
        x
    };
    call(&a, &t, RECORD, reserve(&b, 8500, 1), 422).await;
    let q = reserve(&b, 5200, 900);
    call(&a, &t, RECORD, q, 200).await;
    let current = balance(&a, &t, &e).await;
    assert_eq!(current["available_cents"], 94800);
    assert_eq!(current["remaining_cents"], 100000);
    assert_eq!(current["projected_unmet_cents"], 9100);
    assert_eq!(current["unmet_cents"], 10000);
    submit(&a, &t, &r).await;
    let stale = reserve(&current, 5000, 500);
    call(&a, &t, RECORD, stale, 409).await;
    let path = format!("/api/claims/{}", r["id"]);
    let payment = call(
        &a,
        &t,
        &format!("{path}/receive"),
        json!({"amount_cents":4900}),
        200,
    )
    .await;
    let paid = balance(&a, &t, &e).await;
    assert_eq!(paid["individual"]["paid_cents"], 4900);
    assert_eq!(paid["available_cents"], 95100);
    assert_eq!(paid["unknown_deductibles"], 1);
    call(&a, &t, RECORD, reserve(&paid, 1, 0), 409).await;
    call(&a,&t,&format!("{path}/outcomes"),json!({"expected":payment,"revision":0,"lines":[{"procedure_id":3,"payment_cents":4900,"writeoff_cents":1100,"deductible_cents":600}],"note":"Sample EOB"}),200).await;
    let after = balance(&a, &t, &e).await;
    assert_eq!(after["unknown_deductibles"], 0);
    assert_eq!(after["projected_unmet_cents"], 9400);
    assert_eq!(after["available_cents"], 95100);
    assert_eq!(after["individual"]["pending_cents"], 0);
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn benefits_permissions_deny_private_financial_data_and_reject_foreign_enrollment_edits() {
    let (a, t, _) = demo_with_admin().await;
    let (p, e) = plan(&a, &t).await;
    let req = context(&e, date_at(0));
    let b = balance(&a, &t, &e).await;
    let mut bad = req.clone();
    bad["patient_id"] = json!(4);
    call(&a, &t, STATEMENT, bad, 422).await;
    let q = usage(&b, 3200, 1700);
    let mut bad = q.clone();
    bad["patient_id"] = json!(4);
    call(&a, &t, RECORD, bad, 422).await;
    let staff = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    for role in ["clinician", "receptionist", "read_only", "limited"] {
        let u = if role == "limited" {
            staff.clone()
        } else {
            demo_staff(&a, &t, role).await
        };
        call(
            &a,
            &u,
            STATEMENT,
            req.clone(),
            if matches!(role, "limited" | "read_only") {
                200
            } else {
                403
            },
        )
        .await;
        call(&a, &u, CALENDAR, terms(&p), 403).await;
        call(&a, &u, RECORD, q.clone(), 403).await;
    }
    assert_eq!(balance(&a, &t, &e).await, b);
}
