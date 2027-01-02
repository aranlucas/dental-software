use super::canals::visit;
use super::consult_packet::{CHECK, PREPARE, PREVIEW, approval, key, plan, release};
use super::endo::{RECORD, exam};
use super::endo_review::review;
use super::ortho::{call, date_at};
use super::specialist::{ACT, session};
use super::*;

async fn referral(a: &Router, t: &str, contact: &str) -> Value {
    call(a,t,"/api/care/referrals",json!({"patient_id":1,"direction":"incoming","contact":contact,"specialty":"General care","tooth":"14","reason":"Review with specialist","due_date":date_at(5)}),201).await
}
async fn prepare(a: &Router, t: &str) -> (Value, Value, Value, Value) {
    let r = referral(a, t, "Dr. Demo").await;
    let mut q = exam();
    q["referral_id"] = r["id"].clone();
    let e = call(a, t, RECORD, q, 200).await;
    let mut treatment = visit(&e, 1);
    treatment["treatment"]["canals"][0]["notes"] = json!("Internal canal history");
    let first = call(a, t, RECORD, treatment, 200).await;
    let mut v = review(&e, 2);
    v["referral_id"] = r["id"].clone();
    let outcome = call(a, t, RECORD, v, 200).await;
    let mut p = plan(&r, json!([]));
    p["endodontics"] =
        json!({"case_id":e["case_id"],"revision":3,"sections":["canals","report_note"]});
    (r, p, first, outcome)
}
#[tokio::test]
async fn endo_handoff_shares_only_selected_fields_and_invalidates_access_when_a_source_changes() {
    let (a, t, _) = demo_with_admin().await;
    let (_, p, _, outcome) = prepare(&a, &t).await;
    let letter = release(&a, &t, &p).await;
    let (_, token, view) = session(&a, &t, &letter).await;
    let message = view["letter"]["message"].as_str().unwrap();
    for text in [
        "20.25 mm",
        "Example cusp",
        "Brief office update",
        "Tooth #14",
    ] {
        assert!(message.contains(text), "{text}");
    }
    for extra in [
        "Anesthesia entry",
        "Internal canal history",
        "Recorded by clinician",
        "plan",
        "patient_id",
        "case_id",
        "Recorded pulp impression",
        "Recorded barrier",
        "Review response",
        "Fictional endodontic assessment",
        "appointment_id",
        "referral_id",
        "request_id",
        "fingerprint",
    ] {
        assert!(!view.to_string().contains(extra), "shared {extra}");
    }
    let mut change = review(&outcome, 3);
    change["supersedes_id"] = outcome["id"].clone();
    change["review"]["report_note"] = json!("Changed office note");
    change["reason"] = json!("Corrected wording");
    call(&a, &t, RECORD, change, 200).await;
    call(&a, &t, CHECK, key(&letter), 409).await;
    call(&a, &token, ACT, json!({"action":"refresh"}), 401).await;
    call(&a, &t, PREVIEW, p, 409).await;
}
#[tokio::test]
async fn endo_handoff_checks_referral_recipient_and_current_sections_at_preview_and_release() {
    let (a, t, _) = demo_with_admin().await;
    let (r, mut p, _, outcome) = prepare(&a, &t).await;
    let unrelated = referral(&a, &t, "Dr. Other").await;
    let mut wrong = plan(&unrelated, json!([]));
    wrong["endodontics"] = p["endodontics"].clone();
    call(&a, &t, PREVIEW, wrong.clone(), 409).await;
    for bad in [
        json!([]),
        json!(["canals", "canals"]),
        json!(["notes"]),
        json!(["priority"]),
    ] {
        p["endodontics"]["sections"] = bad;
        call(&a, &t, PREVIEW, p.clone(), 422).await;
    }
    p["endodontics"]["sections"] = json!(["assessment", "treatment", "outcome", "plan"]);
    let preview = call(&a, &t, PREVIEW, p.clone(), 200).await;
    let msg = preview["letter"]["message"].as_str().unwrap();
    for text in [
        "Recorded apical impression",
        "Example clinical narrative",
        "Recorded by clinician",
        "Review with the patient",
    ] {
        assert!(msg.contains(text), "{text}");
    }
    assert!(!msg.contains("Brief office update"));
    let mut update = review(&outcome, 3);
    update["referral_id"] = unrelated["id"].clone();
    update["review"]["report_note"] = json!("For the other recipient");
    call(&a, &t, RECORD, update, 200).await;
    call(&a, &t, PREPARE, approval(&p, &preview), 409).await;
    p["endodontics"] =
        json!({"case_id":outcome["case_id"],"revision":4,"sections":["report_note"]});
    call(&a, &t, PREVIEW, p.clone(), 422).await;
    wrong["endodontics"] = p["endodontics"].clone();
    let ok = call(&a, &t, PREVIEW, wrong, 200).await;
    assert!(
        ok["letter"]["message"]
            .as_str()
            .unwrap()
            .contains("For the other recipient")
    );
    let basic = plan(&r, json!([]));
    let plain = call(&a, &t, PREVIEW, basic.clone(), 200).await;
    assert_eq!(plain["letter"]["message"], basic["message"]);
}
