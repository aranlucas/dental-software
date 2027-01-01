use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const DIR: &str = "/api/sources/directory";
pub(super) const LINK: &str = "/api/sources/attribute";
const THANKS: &str = "/api/sources/acknowledge";
const REF: &str = "/api/care/referrals";
pub(super) fn doctor() -> Value {
    json!({"active":true,"details":{"kind":"doctor","name":"Dr. Sample","specialty":"Orthodontics","organization":"Fictional Care","phone":"555-0115","address":"1 Example Lane"},"confirm":true,"request_id":"physician-list-00001"})
}
pub(super) fn assigned(r: &Value) -> Value {
    json!({"patient_id":1,"patient_name":"Alex Rivera","source_version_id":r["id"],"referred_on":date_at(-2),"confirm":true,"request_id":"chart-1-assignment-00001"})
}
fn thank(g: &Value) -> Value {
    json!({"patient_id":1,"link_id":g["id"],"outcome":"card","note":"Fictional card already delivered","day":date_at(0),"confirm":true,"request_id":"thank-card-1-assignment-01"})
}
pub(super) fn referral(r: &Value) -> Value {
    json!({"patient_id":1,"contact":r["name"],"specialty":"Sample service","phone":r["phone"],"direction":"outgoing","source_version_id":r["id"],"reason":"Fictional clinical details","due_date":date_at(5)})
}
#[tokio::test]
async fn sources_retain_professional_referrals_without_changing_acquisition() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let r = call(&a, &desk, DIR, doctor(), 200).await;
    assert_eq!(call(&a, &desk, DIR, doctor(), 200).await, r);
    let mut q = doctor();
    q["details"]["name"] = json!("DR.   sample");
    q["request_id"] = json!("physician-list-duplicate");
    call(&a, &t, DIR, q.clone(), 409).await;
    let mut target = referral(&r);
    target["phone"] = json!("555-7777");
    call(&a, &doc, REF, target, 409).await;
    let clinical = call(&a, &doc, REF, referral(&r), 201).await;
    assert_eq!(clinical["directory"]["source_id"], r["id"]);
    assert_eq!(state(&a, &t).await["patient_sources"], json!([]));
    let pub_link = call(&a, &desk, LINK, assigned(&r), 200).await;
    q["last_id"] = r["id"].clone();
    q["details"]["name"] = json!("Dr. Revised");
    q["details"]["phone"] = json!("555-3333");
    q["reason"] = json!("Corrected directory");
    let second = call(&a, &desk, DIR, q.clone(), 200).await;
    assert_eq!(second["source_id"], r["id"]);
    assert_eq!(second["version"], 2);
    q["request_id"] = json!("physician-list-race-10");
    call(&a, &desk, DIR, q, 409).await;
    call(&a, &doc, REF, referral(&r), 409).await;
    let s = state(&a, &desk).await;
    assert!(!s.to_string().contains("Fictional clinical details"));
    assert_eq!(s["patient_sources"][0], pub_link);
    assert_eq!(state(&a, &t).await["referrals"][0], clinical);
    let pause = json!({"last_id":second["id"],"active":false,"reason":"Outside office closed","confirm":true,"request_id":"physician-list-close1"});
    let v3 = call(&a, &t, DIR, pause, 200).await;
    assert_eq!(v3["active"], false);
    assert_eq!(v3["source_id"], r["id"]);
    call(&a, &doc, REF, referral(&second), 409).await;
    call(&a, &doc, REF, referral(&v3), 409).await;
    let mut new = doctor();
    new["last_id"] = v3["id"].clone();
    new["reason"] = json!("Restored");
    new["request_id"] = json!("restore-directory-v0004");
    let resumed = call(&a, &t, DIR, new, 200).await;
    assert_eq!(resumed["version"], 4);
    assert_eq!(
        call(&a, &doc, REF, referral(&resumed), 201).await["directory"]["source_id"],
        r["id"]
    );
}
#[tokio::test]
async fn sources_self_referrals_stale_identity_and_other_charts_are_rejected() {
    let (a, t, _) = demo_with_admin().await;
    let mut q = doctor();
    q["details"] = json!({"kind":"patient","name":"Alex Rivera","referrer_id":1});
    let p = call(&a, &t, DIR, q.clone(), 200).await;
    call(&a, &t, LINK, assigned(&p), 422).await;
    call(&a, &t, REF, referral(&p), 422).await;
    q["details"] = json!({"kind":"patient","name":"Jamie Chen","referrer_id":4});
    q["request_id"] = json!("referring-patient-jamie1");
    q["details"]["address"] = json!("Referral info only");
    call(&a, &t, DIR, q.clone(), 422).await;
    q["details"]["address"] = json!("");
    let j = call(&a, &t, DIR, q, 200).await;
    let mut attr = assigned(&j);
    attr["referred_on"] = date_at(2);
    call(&a, &t, LINK, attr.clone(), 422).await;
    attr["referred_on"] = date_at(-5);
    attr["patient_name"] = json!("Sam Taylor");
    call(&a, &t, LINK, attr, 409).await;
    super::cycles::edit(&a, &t, 4, json!({"name":"Jamie Revised"})).await;
    call(&a, &t, LINK, assigned(&j), 409).await;
}
#[tokio::test]
async fn sources_record_one_acknowledgment_per_link_and_correct_without_rewriting_history() {
    let (a, t, _) = demo_with_admin().await;
    let r = call(&a, &t, DIR, doctor(), 200).await;
    let g = call(&a, &t, LINK, assigned(&r), 200).await;
    assert_eq!(g, call(&a, &t, LINK, assigned(&r), 200).await);
    let mut record = thank(&g);
    record["day"] = date_at(-8);
    call(&a, &t, THANKS, record.clone(), 422).await;
    record["day"] = date_at(0);
    let original = call(&a, &t, THANKS, record.clone(), 200).await;
    record["request_id"] = json!("acknowledge-again-00001");
    call(&a, &t, THANKS, record.clone(), 409).await;
    record["last_id"] = original["id"].clone();
    record["outcome"] = json!("reopen");
    let reopened = call(&a, &t, THANKS, record.clone(), 200).await;
    let mut remove = json!({"patient_id":1,"patient_name":"Alex Rivera","note":"Incorrect source","request_id":"change-chart-link-01","confirm":true});
    call(&a, &t, LINK, remove.clone(), 409).await;
    remove["last_id"] = g["id"].clone();
    let removed = call(&a, &t, LINK, remove, 200).await;
    assert_eq!(removed["status"], "removed");
    record["last_id"] = reopened["id"].clone();
    record["outcome"] = json!("email");
    record["request_id"] = json!("change-thank-again-01");
    call(&a, &t, THANKS, record, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["source_acknowledgments"][0], original);
    assert_eq!(s["patient_sources"][0], g);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn sources_apply_patient_and_outreach_rights_to_dedicated_writes() {
    let (a, t, _) = demo_with_admin().await;
    let limited =
        super::permissions::setup(&a, &t, "receptionist", json!(["patient", "outreach"])).await;
    call(&a, &limited, DIR, doctor(), 403).await;
    let d = call(&a, &t, DIR, doctor(), 200).await;
    call(&a, &limited, LINK, assigned(&d), 403).await;
    let assigned = call(&a, &t, LINK, assigned(&d), 200).await;
    call(&a, &limited, THANKS, thank(&assigned), 403).await;
    for role in ["read_only", "billing", "clinician"] {
        let u = demo_staff(&a, &t, role).await;
        for url in [DIR, LINK, THANKS] {
            call(&a, &u, url, json!({}), 403).await;
        }
    }
}
