use super::consult_packet::{CHECK, PREPARE, PREVIEW, approval, key, plan, release};
use super::implants::state;
use super::ortho::{call, date_at};
use super::pathology::{UPDATE, step};
use super::pathology_results::{report, reviewed};
use super::specialist::{ACT, session};
use super::surgery_time::at;
use super::*;
async fn referral(a: &Router, t: &str, name: &str) -> Value {
    call(a,t,"/api/care/referrals",json!({"patient_id":1,"direction":"incoming","contact":name,"specialty":"General care","tooth":"14","reason":"Original referral note","due_date":date_at(5)}),201).await
}
async fn prepare(a: &Router, t: &str) -> (Value, Value, Value) {
    let linked = referral(a, t, "Dr. North").await;
    let (o, result, ack) = reviewed(a, t).await;
    let mut link = step(&o, 5, "link", "12:30");
    link["data"] = json!({"result_id":result["id"],"review_id":ack["id"],"referral":{"id":linked["id"],"revision":linked["revision"],"contact":linked["contact"],"direction":"incoming","specialty":"General care"},"checked":true});
    let mut p = plan(&linked, json!([]));
    p["pathology"] = json!({"case_id":o["case_id"],"revision":5,"result_id":result["id"],"review_id":ack["id"],"labels":["A"]});
    call(a, t, PREVIEW, p.clone(), 409).await;
    call(a, t, UPDATE, link.clone(), 200).await;
    p["pathology"]["revision"] = json!(6);
    (o, p, link)
}
#[tokio::test]
async fn pathology_handoff_only_shares_reviewed_selected_labels_and_amendment_invalidates_access() {
    let (a, t, _) = demo_with_admin().await;
    let (o, p, _) = prepare(&a, &t).await;
    let letter = release(&a, &t, &p).await;
    let (_, token, view) = session(&a, &t, &letter).await;
    let output = view.to_string();
    for text in [
        "Fictional left site",
        "Reported A",
        "Tooth #14",
        "Dr. Example",
    ] {
        assert!(output.contains(text), "{text}");
    }
    for text in [
        "Reported B",
        "Right side",
        "First label",
        "Original referral note",
        "Arrange contact",
        "Documented outside action",
        "reference",
        "LAB-27",
        "owner_id",
    ] {
        assert!(!output.contains(text), "{text}");
    }
    let mut replacement = report(&o, 6, &state(&a, &t).await["pathology_cases"][0]);
    replacement["at"] = at("13:00");
    call(&a, &t, UPDATE, replacement, 200).await;
    assert!(state(&a, &t).await["pathology_cases"][0]["handoff"].is_null());
    call(&a, &t, CHECK, key(&letter), 409).await;
    call(&a, &token, ACT, json!({"action":"refresh"}), 401).await;
}
#[tokio::test]
async fn pathology_handoff_requires_exact_recipient_and_review_both_at_preview_and_approval() {
    let (a, t, _) = demo_with_admin().await;
    let (_, p, mut link) = prepare(&a, &t).await;
    let r = referral(&a, &t, "Dr. South").await;
    let mut other = plan(&r, json!([]));
    other["pathology"] = p["pathology"].clone();
    call(&a, &t, PREVIEW, other, 409).await;
    for (key, val, status) in [
        ("labels", json!([]), 422),
        ("labels", json!(["A", "A"]), 422),
        ("labels", json!(["unknown"]), 409),
        ("review_id", json!(0), 409),
        ("notes", json!(true), 422),
    ] {
        let mut q = p.clone();
        q["pathology"][key] = val;
        call(&a, &t, PREVIEW, q, status).await;
    }
    let data = call(&a, &t, PREVIEW, p.clone(), 200).await;
    link["data"]["referral"] = Value::Null;
    link["revision"] = json!(6);
    link["request_id"] = json!("remove-referral-office-1");
    call(&a, &t, UPDATE, link, 200).await;
    call(&a, &t, PREPARE, approval(&p, &data), 409).await;
}
