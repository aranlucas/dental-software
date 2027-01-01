use super::implants::state;
use super::income::{allocate, post, reverse};
use super::ortho::{call, date_at};
use super::*;
const PROFILE: &str = "/api/income/compensation/profile";
const PREVIEW: &str = "/api/income/compensation/preview";
const RECORD: &str = "/api/income/compensation/record";
const CHECK: &str = "/api/income/compensation/check";
const DECIDE: &str = "/api/income/compensation/decision";
const PROVIDER: &str = "Dr. Example";
fn terms(basis: &str) -> Value {
    json!({"provider":PROVIDER,"status":"active","note":"Fictional training rate","previous_id":0,"terms":{"basis":basis,"tiers":[{"from_cents":0,"rate_bps":2500},{"from_cents":5000,"rate_bps":4000}],"exclude_codes":["ignore"],"daily_cents":0,"lab_bps":2000},"confirm":true,"request_id":"example-pay-profile-001"})
}
fn period(p: &Value) -> Value {
    json!({"profile_id":p["id"],"from":date_at(-14),"through":date_at(0),"adjustment_cents":0})
}
fn review(q: &Value, s: &Value) -> Value {
    json!({"request":q,"digest":s["digest"],"expected_cents":s["estimate_cents"],"confirm":true,"request_id":"example-pay-review-001"})
}
fn decision(run: &Value, status: &str) -> Value {
    json!({"review_id":run["id"],"revision":run["revision"],"digest":run["sheet"]["digest"],"status":status,"confirm":true,"note":"Sources reviewed"})
}
async fn doctor(a: &Router, t: &str) {
    let (code, item) = authenticated_request(
        a,
        t,
        "PUT",
        "/api/procedures/3",
        json!({"provider":PROVIDER}),
    )
    .await;
    assert_eq!(code, 200, "{item}");
}
async fn charge(a: &Router, t: &str) -> Value {
    doctor(a, t).await;
    call(a, t, "/api/procedures/3/complete", json!({}), 200).await;
    state(a, t).await["ledger"][0].clone()
}
async fn procedure(a: &Router, t: &str, provider: &str, code: &str, fee: i64) -> Value {
    let p=call(a,t,"/api/procedures",json!({"provider":provider,"code":code,"patient_id":1,"description":"Private chart detail","fee_cents":fee}),201).await;
    call(
        a,
        t,
        &format!("/api/procedures/{}/complete", p["id"]),
        json!({}),
        200,
    )
    .await
}
#[tokio::test]
async fn compensation_splits_gross_and_net_and_handles_exclusions_work_days_and_non_cash_releases()
{
    let (a, t, _) = demo_with_admin().await;
    let target = charge(&a, &t).await;
    procedure(&a, &t, PROVIDER, "IGNORE", 1234).await;
    procedure(&a, &t, PROVIDER, "FREE", 0).await;
    procedure(&a, &t, "Dr. Other", "ELSE", 9999).await;
    let payment = post(&a, &t, 1, -3100, "Office", -2).await;
    let credit=call(&a,&t,"/api/ledger",json!({"patient_id":1,"amount_cents":-1000,"kind":"adjustment","description":"Private note"}),201).await;
    let debit = post(&a, &t, 1, 3000, PROVIDER, -1).await;
    let off = allocate(&a, &t, &credit, &target, 1000).await;
    allocate(&a, &t, &payment, &target, 2000).await;
    allocate(&a, &t, &payment, &debit, 1100).await;
    let terms = terms("net");
    let p = call(&a, &t, PROFILE, terms.clone(), 200).await;
    assert_eq!(call(&a, &t, PROFILE, terms, 200).await, p);
    let mut q = period(&p);
    let s = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(s["suggested_days"], json!([date_at(0)]));
    assert_eq!(s["gross_cents"], 8500);
    assert_eq!(s["excluded_count"], 1);
    assert_eq!(s["offsets_cents"], -1000);
    assert_eq!(s["base_cents"], 7500);
    assert_eq!(s["applied_cents"], 2000);
    assert_eq!(s["estimate_cents"], 2250);
    assert_eq!(s["items"].as_array().unwrap().len(), 5);
    for private in [
        "Private",
        "Alex Rivera",
        "Dr. Other",
        "ELSE",
        "Office",
        "patient_id",
    ] {
        assert!(!s.to_string().contains(private));
    }
    reverse(&a, &t, &off).await;
    call(&a, &t, RECORD, review(&q, &s), 409).await;
    let changed = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(changed["offsets_cents"], 0);
    assert_eq!(changed["estimate_cents"], 2650);
    q["days"] = json!([date_at(-1), date_at(0)]);
    call(&a, &t, PREVIEW, q.clone(), 422).await;
    q["day_reason"] = json!("Reviewed additional day");
    q["adjustment_cents"] = json!(-501);
    call(&a, &t, PREVIEW, q.clone(), 422).await;
    q["adjustment_note"] = json!("Approved correction");
    let updated = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(updated["estimate_cents"], 2149);
    q["days"] = json!([date_at(0), date_at(0)]);
    call(&a, &t, PREVIEW, q.clone(), 422).await;
    q["days"] = json!([date_at(-15)]);
    call(&a, &t, PREVIEW, q, 422).await;
}

#[tokio::test]
async fn compensation_sources_income_from_actual_claim_applications_and_checks_late_releases_before_approval()
 {
    let (a, t, _) = demo_with_admin().await;
    doctor(&a, &t).await;
    let plan = super::exchange::plan(&a, &t).await;
    let cl = super::exchange::create(&a, &t, &plan, 1, "self").await;
    super::evidence::submit(&a, &t, &cl, 200).await;
    call(
        &a,
        &t,
        &format!("/api/claims/{}/receive", cl["id"]),
        json!({"amount_cents":4000}),
        200,
    )
    .await;
    let s = state(&a, &t).await;
    let posted = &s["ledger"][0];
    let a1 = allocate(&a, &t, &s["ledger"][1], posted, 3500).await;
    let cash = post(&a, &t, 1, -4000, "Unassigned", -4).await;
    allocate(&a, &t, &cash, posted, 2500).await;
    let p = call(&a, &t, PROFILE, terms("applied"), 200).await;
    let q = period(&p);
    let pre = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(pre["patient_cents"], 2500);
    assert_eq!(pre["insurance_cents"], 3500);
    assert_eq!(pre["estimate_cents"], 1650);
    let mut request = review(&q, &pre);
    request["expected_cents"] = json!(0);
    call(&a, &t, RECORD, request, 409).await;
    let before = state(&a, &t).await;
    let run = call(&a, &t, RECORD, review(&q, &pre), 200).await;
    assert_eq!(run, call(&a, &t, RECORD, review(&q, &pre), 200).await);
    let check = json!({"review_id":run["id"]});
    assert_eq!(
        call(&a, &t, CHECK, check.clone(), 200).await["source_matches"],
        true
    );
    call(&a, &t, PREVIEW, q.clone(), 409).await;
    reverse(&a, &t, &a1).await;
    let now = call(&a, &t, CHECK, check, 200).await;
    assert_eq!(now["source_matches"], false);
    assert_eq!(now["updated"]["base_cents"], 2500);
    call(&a, &t, DECIDE, decision(&run, "approved"), 409).await;
    let void = call(&a, &t, DECIDE, decision(&run, "void"), 200).await;
    assert_eq!(void["sheet"], pre);
    assert_eq!(void["events"][0]["status"], "void");
    call(&a, &t, DECIDE, decision(&run, "void"), 409).await;
    let fresh = call(&a, &t, PREVIEW, q.clone(), 200).await;
    let mut r = review(&q, &fresh);
    call(&a, &t, RECORD, r.clone(), 409).await;
    r["request_id"] = json!("example-replacement-002");
    let replacement = call(&a, &t, RECORD, r, 200).await;
    let approved = call(&a, &t, DECIDE, decision(&replacement, "approved"), 200).await;
    assert_eq!(approved["status"], "approved");
    call(&a, &t, DECIDE, decision(&approved, "approved"), 409).await;
    let mut new_period = q.clone();
    new_period["from"] = date_at(-15);
    new_period["through"] = date_at(-14);
    call(&a, &t, PREVIEW, new_period.clone(), 409).await;
    new_period["through"] = date_at(-15);
    call(&a, &t, PREVIEW, new_period, 200).await;
    let after = state(&a, &t).await;
    assert_eq!(after["ledger"], before["ledger"]);
    assert_eq!(after["journal_entries"], before["journal_entries"]);
    assert_eq!(after["provider_pay_reviews"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn compensation_lab_deductions_use_the_billed_slip_once_and_offset_on_void() {
    let (a, t, _) = demo_with_admin().await;
    let case = super::lab_bills::receipt(&a, &t).await;
    let input = super::lab_bills::invoice(&case);
    let commit = super::lab_bills::verify(&a, &t, &input).await;
    let saved = call(&a, &t, "/api/supplies/lab-invoice", commit, 201).await;
    let mut settings = terms("gross");
    settings["terms"]["daily_cents"] = json!(10000);
    let p = call(&a, &t, PROFILE, settings, 200).await;
    let mut q = period(&p);
    q["days"] = json!([date_at(-2), date_at(-1)]);
    q["day_reason"] = json!("Confirmed training and service dates");
    let s = call(&a, &t, PREVIEW, q.clone(), 200).await;
    assert_eq!(s["guarantee_cents"], 20000);
    assert_eq!(s["lab_cents"], 20800);
    assert_eq!(s["lab_deduction_cents"], 4160);
    assert_eq!(s["estimate_cents"], 15840);
    let recorded = call(&a, &t, RECORD, review(&q, &s), 200).await;
    let approved = call(&a, &t, DECIDE, decision(&recorded, "approved"), 200).await;
    call(
        &a,
        &t,
        &format!("/api/supplies/invoices/{}/settle", saved["id"]),
        super::lab_bills::payment("void", 1, 21000),
        201,
    )
    .await;
    let check = call(&a, &t, CHECK, json!({"review_id":recorded["id"]}), 200).await;
    assert_eq!(check["source_matches"], false);
    assert_eq!(check["updated"]["lab_cents"], 0);
    assert_eq!(check["updated"]["estimate_cents"], 20000);
    let original = call(&a, &t, DECIDE, decision(&approved, "void"), 200).await;
    assert_eq!(original["sheet"]["lab_cents"], 20800);
    assert_eq!(original["events"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn compensation_profiles_are_admin_only_versioned_and_cannot_approve_after_rules_change() {
    let (a, t, _) = demo_with_admin().await;
    let config = terms("gross");
    call(&a, &t, PROFILE, config.clone(), 422).await;
    charge(&a, &t).await;
    for (k, v) in [
        ("tiers", json!([])),
        ("tiers", json!([{"from_cents":1,"rate_bps":5000}])),
        ("lab_bps", json!(10001)),
        ("exclude_codes", json!(["test", "TEST"])),
    ] {
        let mut invalid = config.clone();
        invalid["terms"][k] = v;
        call(&a, &t, PROFILE, invalid, 422).await;
    }
    let p = call(&a, &t, PROFILE, config.clone(), 200).await;
    let q = period(&p);
    let pre = call(&a, &t, PREVIEW, q.clone(), 200).await;
    let r = call(&a, &t, RECORD, review(&q, &pre), 200).await;
    for role in ["read_only", "billing", "clinician", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        let s = state(&a, &u).await;
        assert!(
            s.get("provider_pay_profiles")
                .is_none_or(|v| v == &json!([]))
        );
        assert!(
            s.get("provider_pay_reviews")
                .is_none_or(|v| v == &json!([]))
        );
        for path in [PROFILE, PREVIEW, RECORD, CHECK, DECIDE] {
            call(&a, &u, path, json!({}), 403).await;
        }
    }
    let mut next = terms("applied");
    next["request_id"] = json!("example-pay-profile-002");
    call(&a, &t, PROFILE, next.clone(), 409).await;
    next["previous_id"] = p["id"].clone();
    let new = call(&a, &t, PROFILE, next.clone(), 200).await;
    assert_eq!(new["version"], 2);
    call(&a, &t, DECIDE, decision(&r, "approved"), 409).await;
    call(&a, &t, DECIDE, decision(&r, "void"), 200).await;
    call(&a, &t, PREVIEW, q, 409).await;
    call(&a, &t, PREVIEW, period(&new), 200).await;
    next["previous_id"] = new["id"].clone();
    next["status"] = json!("retired");
    next["terms"] = Value::Null;
    next["request_id"] = json!("retire-pay-profile-0003");
    let old = call(&a, &t, PROFILE, next, 200).await;
    call(&a, &t, PREVIEW, period(&old), 409).await;
    call(&a, &t, PREVIEW, period(&new), 409).await;
}
