use super::implants::{self, state};
use super::lab_tracking::{self, track};
use super::ortho::{call, date_at};
use super::*;
pub(super) const PATH: &str = "/api/prostheses/record";
pub(super) fn registration() -> Value {
    json!({"patient_id":1,"revision":0,"action":"register","provider":"Dr. Example","service_date":date_at(0),
        "details":{"kind":"bridge","arch":"upper","sites":["9"],"supports":["8","10"],"label":"Fictional training bridge","source":"office",
          "placement":"initial","placed_on":date_at(0),"shade":"Example shade","serial":"PT-01","material":"Demo material",
          "warranty_end":date_at(360),"implant_ids":[]},
        "notes":"Fictional placement","review_date":date_at(90),"procedure_ids":[3],"appointment_id":2,"request_id":"prosthesis-record-001","confirm":true})
}
pub(super) fn service(first: &Value, action: &str, revision: i64) -> Value {
    json!({"patient_id":1,"prosthesis_id":first["prosthesis_id"],"revision":revision,"service_date":date_at(0),
      "action":action,"notes":"Manual review","procedure_ids":[],"provider":"Dr. Example","confirm":true,
      "request_id":format!("prosthesis-service-{action}-{revision}-{}",first["prosthesis_id"])})
}
pub(super) fn correct(row: &Value, revision: i64, void: bool) -> Value {
    json!({"patient_id":1,"prosthesis_id":row["prosthesis_id"],"supersedes_id":row["id"],"revision":revision,"action":row["action"],
      "reason":"Correcting entry","void":void,"confirm":true,"request_id":format!("prosthesis-fix-{revision}-{}",row["id"])})
}
#[tokio::test]
async fn prostheses_registration_replay_search_print_and_patient_links() {
    let (a, t, _) = demo_with_admin().await;
    let dentist = demo_staff(&a, &t, "clinician").await;
    let mut entry = registration();
    let original = call(&a, &dentist, PATH, entry.clone(), 200).await;
    assert_eq!(original["coverage"], "Sites 9 · Supports 8, 10");
    assert_eq!(call(&a, &dentist, PATH, entry.clone(), 200).await, original);
    let search = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=prosthetic_events&q=pt-01",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(search["events"][0]["record"]["material"], "Demo material");
    assert!(!search.to_string().contains("fingerprint"));
    for (key, value) in [
        ("procedure_ids", json!([6])),
        ("appointment_id", json!(5)),
        ("procedure_ids", json!([3, 3])),
    ] {
        let mut bad = entry.clone();
        bad["request_id"] = json!("prostheses-bad-link1");
        bad[key] = value;
        call(&a, &dentist, PATH, bad, 422).await;
    }
    entry["request_id"] = json!("prostheses-duplicate-002");
    call(&a, &dentist, PATH, entry, 409).await;
    let records = state(&a, &t).await;
    assert_eq!(records["prostheses"].as_array().unwrap().len(), 1);
    assert_eq!(records["ledger"], json!([]));
}
#[tokio::test]
async fn prostheses_supports_arch_scope_and_follow_up_dates_are_checked() {
    let (a, t, _) = demo_with_admin().await;
    for (key, value) in [
        ("arch", json!("both")),
        ("sites", json!([])),
        ("sites", json!(["T"])),
        ("sites", json!(["10"])),
        ("supports", json!(["8", "8"])),
        ("supports", json!(["67"])),
        ("supports", json!(["010"])),
        ("placed_on", date_at(-1)),
        ("warranty_end", date_at(-8)),
        ("placement", json!("replacement")),
        ("prior_date", date_at(-300)),
    ] {
        let mut q = registration();
        q["details"][key] = value;
        call(&a, &t, PATH, q, 422).await;
    }
    let mut q = registration();
    q["details"]["sites"] = json!(["A"]);
    q["details"]["supports"] = json!(["B", "51", "JS"]);
    q["review_date"] = date_at(0);
    call(&a, &t, PATH, q.clone(), 422).await;
    q["review_date"] = date_at(30);
    call(&a, &t, PATH, q, 200).await;
}
#[tokio::test]
async fn prostheses_repairs_corrections_and_later_removal_replay_the_full_sequence() {
    let (a, t, _) = demo_with_admin().await;
    let first = call(&a, &t, PATH, registration(), 200).await;
    let sent = call(&a, &t, PATH, service(&first, "send", 1), 200).await;
    call(&a, &t, PATH, service(&first, "repair", 2), 409).await;
    let received = call(&a, &t, PATH, service(&first, "return", 2), 200).await;
    call(&a, &t, PATH, correct(&sent, 3, true), 409).await;
    let mut update = service(&first, "return", 3);
    update["supersedes_id"] = received["id"].clone();
    update["notes"] = json!("Replacement reference");
    update["reason"] = json!("Correction");
    call(&a, &t, PATH, update, 200).await;
    call(&a, &t, PATH, correct(&received, 4, true), 409).await;
    let mut wrong = service(&first, "review", 4);
    wrong["service_date"] = date_at(-1);
    call(&a, &t, PATH, wrong, 409).await;
    let last = call(&a, &t, PATH, service(&first, "remove", 4), 200).await;
    call(&a, &t, PATH, service(&first, "adjust", 5), 409).await;
    call(&a, &t, PATH, correct(&last, 5, true), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["prostheses"][0]["status"], "in_use");
    assert_eq!(s["prosthetic_events"][2], received);
    assert_eq!(s["prosthetic_events"].as_array().unwrap().len(), 6);
}
#[tokio::test]
async fn prostheses_links_a_delivery_and_fixture_snapshot_without_modifying_either_record() {
    let (a, t, _) = demo_with_admin().await;
    let mut c = lab_tracking::fixture(&a, &t).await;
    let implanted = implants::register(&a, &t, implants::entry()).await;
    let mut q = registration();
    q["lab_case_id"] = c["id"].clone();
    q["details"]["implant_ids"] = json!([implanted["device_id"]]);
    call(&a, &t, PATH, q.clone(), 422).await;
    for op in ["dispatch", "receive", "approve", "deliver"] {
        c = track(&a, &t, &c, op).await;
    }
    let first = call(&a, &t, PATH, q, 200).await;
    assert_eq!(first["order_id"], c["slip_id"]);
    assert_eq!(first["fixture_details"][0]["tooth"], "8");
    call(
        &a,
        &t,
        lab_tracking::TRACK,
        lab_tracking::payload(&c, "correct"),
        409,
    )
    .await;
    call(&a, &t, PATH, correct(&first, 1, true), 200).await;
    let restored = track(&a, &t, &c, "correct").await;
    assert_eq!(restored["quality"], "approved");
}
#[tokio::test]
async fn prostheses_replacement_requires_one_valid_prior_and_protects_placement_chronology() {
    let (a, t, _) = demo_with_admin().await;
    let mut outside = registration();
    outside["details"]["placed_on"] = date_at(-300);
    outside["details"]["source"] = json!("outside");
    outside["details"]["placement"] = json!("unknown");
    outside["procedure_ids"] = json!([]);
    let first = call(&a, &t, PATH, outside, 200).await;
    let mut new = registration();
    new["request_id"] = json!("replacement-register1");
    let d = &mut new["details"];
    d["placement"] = json!("replacement");
    d["replacement_reason"] = json!("Fictional change");
    d["previous_id"] = first["prosthesis_id"].clone();
    d["previous_revision"] = json!(1);
    d["prior_date"] = date_at(-299);
    call(&a, &t, PATH, new.clone(), 409).await;
    new["details"]["prior_date"] = date_at(-300);
    let replacement = call(&a, &t, PATH, new.clone(), 200).await;
    new["request_id"] = json!("replacement-register2");
    new["procedure_ids"] = json!([]);
    call(&a, &t, PATH, new, 409).await;
    call(&a, &t, PATH, service(&first, "review", 1), 409).await;
    call(&a, &t, PATH, correct(&first, 1, true), 409).await;
    call(&a, &t, PATH, correct(&replacement, 1, true), 200).await;
    call(&a, &t, PATH, service(&first, "review", 1), 200).await;
}
#[tokio::test]
async fn prostheses_rejects_nonclinical_writers_and_cleans_up_after_failed_event() {
    let (a, t, db) = demo_with_admin().await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &restricted, PATH, registration(), 403).await;
    for role in ["billing", "read_only", "receptionist"] {
        let person = demo_staff(&a, &t, role).await;
        call(&a, &person, PATH, registration(), 403).await;
    }
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER abort_prosth BEFORE INSERT ON records WHEN NEW.kind='prosthetic_events' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, PATH, registration(), 500).await;
    let s = state(&a, &t).await;
    for k in ["prostheses", "prosthetic_events", "ledger"] {
        assert_eq!(s[k], json!([]));
    }
}
