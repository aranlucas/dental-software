use super::implants::state;
use super::ortho::{call, date_at};
use super::prospects::{REGISTER, go, review};
use super::sources::{DIR, doctor};
use super::welcome::{ACT, enter, issue, plan, submit};
use super::*;
pub(super) const WORK: &str = "/api/consults/incoming";
pub(super) const CLASSIFY: &str = "/api/consults/classify";

pub(super) async fn pass(a: &Router, t: &str) -> String {
    grant(a, t, false).await
}
pub(super) async fn grant(a: &Router, t: &str, files: bool) -> String {
    let source = call(a, t, DIR, doctor(), 200).await;
    let mut p = plan();
    p["source_version_id"] = source["id"].clone();
    p["professional"] = json!(true);
    p["allow_files"] = json!(files);
    let r = issue(a, t, p).await;
    let (u, v) = enter(a, &r).await;
    assert_eq!(v["professional"], true);
    assert!(!v.to_string().contains("Sample"));
    u
}
pub(super) fn request_form() -> Value {
    let mut q = submit();
    q["start"] = Value::Null;
    q["referral"] = json!({"author":"Sam, referring office","specialty":"Restorative","request":"Consultation only","teeth":["14","15"],"reason":"Private test detail","priority":"urgent","confirmed":true});
    q
}
pub(super) async fn register(a: &Router, t: &str) -> Value {
    let r = &state(a, t).await["prospect_inquiries"][0];
    let pre = review(a, t, r).await;
    call(a, t, REGISTER, go(&pre), 200).await
}
pub(super) async fn item(a: &Router, t: &str) -> Value {
    call(a, t, WORK, Value::Null, 200).await["items"][0].clone()
}
pub(super) fn decision(r: &Value) -> Value {
    let p = &r["registration"];
    json!({"form_id":r["form"]["id"],"digest":r["digest"],"patient_id":p["patient_id"],"patient_name":p["name"],"dob":p["dob"],"due_date":date_at(2),"outcome":"record","note":"Confirmed source and registration","request_id":"professional-intake-01","confirm":true})
}
#[tokio::test]
async fn incoming_registration_is_separate_from_clinical_review() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let u = pass(&a, &desk).await;
    let q = request_form();
    assert_eq!(
        call(&a, &u, ACT, q.clone(), 200).await,
        json!({"received":true})
    );
    call(&a, &u, ACT, q, 401).await;
    let d = state(&a, &desk).await;
    assert!(!d.to_string().contains("Private test detail"));
    assert_eq!(d["prospect_inquiries"][0]["channel"], "referral");
    assert_eq!(d["patients"].as_array().unwrap().len(), 4);
    call(&a, &desk, WORK, Value::Null, 403).await;
    call(&a, &desk, CLASSIFY, json!({}), 403).await;
    for role in ["billing", "read_only"] {
        let s = demo_staff(&a, &t, role).await;
        call(&a, &s, WORK, Value::Null, 403).await;
        call(&a, &s, CLASSIFY, json!({}), 403).await;
    }
    let initial = item(&a, &doc).await;
    assert_eq!(initial["form"]["reason"], "Private test detail");
    call(&a, &doc, CLASSIFY, decision(&initial), 409).await;
    let m = register(&a, &desk).await;
    call(&a, &doc, CLASSIFY, decision(&initial), 409).await;
    let row = item(&a, &doc).await;
    assert_eq!(m["patient_id"], row["registration"]["patient_id"]);
    for (k, v) in [
        ("patient_id", json!(1)),
        ("dob", date_at(-99)),
        ("patient_name", json!("Alex Rivera")),
    ] {
        let mut wrong = decision(&row);
        wrong[k] = v;
        call(&a, &doc, CLASSIFY, wrong, 422).await;
    }
    let v = decision(&row);
    let signed = call(&a, &doc, CLASSIFY, v.clone(), 200).await;
    assert_eq!(signed, call(&a, &doc, CLASSIFY, v, 200).await);
    let s = state(&a, &doc).await;
    let r = &s["referrals"][0];
    assert_eq!(r["id"], signed["referral_id"]);
    assert_eq!(r["direction"], "incoming");
    assert_eq!(r["patient_id"], m["patient_id"]);
    assert_eq!(r["origin"]["teeth"], json!(["14", "15"]));
    assert_eq!(r["followup"]["priority"], "urgent");
    assert_eq!(r["contact"], "Dr. Sample");
    assert!(s["ledger"].as_array().unwrap().is_empty());
}
#[tokio::test]
async fn incoming_only_authorized_professional_passes_accept_clinical_details() {
    let (a, t, _) = demo_with_admin().await;
    let mut p = plan();
    p["professional"] = json!(true);
    call(&a, &t, "/api/prospects/prepare", p, 422).await;
    let (u, _) = enter(&a, &issue(&a, &t, plan()).await).await;
    call(&a, &u, ACT, request_form(), 422).await;
    let u = pass(&a, &t).await;
    call(&a, &u, ACT, submit(), 422).await;
    for (k, value) in [
        ("teeth", json!(["14", "14"])),
        ("teeth", json!(["14", "ZZ"])),
        ("confirmed", json!(false)),
        ("patient_id", json!(1)),
        ("author", json!("")),
    ] {
        let mut q = request_form();
        q["referral"][k] = value;
        call(&a, &u, ACT, q, 422).await;
    }
    assert_eq!(state(&a, &t).await["prospect_inquiries"], json!([]));
    let mut body = request_form();
    body["start"] = submit()["start"].clone();
    call(&a, &u, ACT, body, 200).await;
    let f = item(&a, &t).await;
    let m = json!({"outcome":"dismiss","form_id":f["form"]["id"],"digest":f["digest"],"note":"Duplicate form","request_id":"incoming-dismiss-token","confirm":true});
    call(&a, &t, CLASSIFY, m, 200).await;
    call(&a, &t, CLASSIFY, decision(&f), 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["referrals"], json!([]));
    assert_eq!(s["first_visit_holds"].as_array().unwrap().len(), 1);
    assert_eq!(s["patients"].as_array().unwrap().len(), 4);
}
