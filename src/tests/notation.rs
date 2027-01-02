use super::implants::state;
use super::ortho::call;
use super::*;
const PATH: &str = "/api/tooth-numbering";
fn selection(system: &str) -> Value {
    json!({"system":system,"last_id":null,"request_id":format!("numbering-pref-{system}-1"),"confirm":true})
}
#[tokio::test]
async fn numbering_is_a_staff_preference_separate_from_all_patient_records() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let earlier = state(&a, &t).await;
    let v = selection("fdi");
    let pref = call(&a, &clinician, PATH, v.clone(), 200).await;
    assert_eq!(call(&a, &clinician, PATH, v, 200).await, pref);
    let after = state(&a, &clinician).await;
    assert_eq!(
        after["my_tooth_numbering"],
        json!({"id":pref["id"],"system":"fdi"})
    );
    assert!(after["tooth_label_preferences"].is_null());
    let admin = state(&a, &t).await;
    assert_eq!(admin["my_tooth_numbering"]["system"], "universal");
    assert!(admin["tooth_label_preferences"].is_null());
    for key in [
        "patients",
        "tooth_findings",
        "tooth_positions",
        "procedures",
        "ledger",
        "perio_exams",
    ] {
        assert_eq!(earlier[key], admin[key]);
    }
    let mut next = selection("palmer");
    call(&a, &clinician, PATH, next.clone(), 409).await;
    next["last_id"] = pref["id"].clone();
    let item = call(&a, &clinician, PATH, next, 200).await;
    assert_eq!(item["previous_id"], pref["id"]);
    let mut reset = selection("universal");
    reset["last_id"] = item["id"].clone();
    let saved = call(&a, &clinician, PATH, reset, 200).await;
    assert_eq!(saved["system"], "universal");
    assert_eq!(
        state(&a, &clinician).await["my_tooth_numbering"]["id"],
        saved["id"]
    );
}
#[tokio::test]
async fn numbering_disallows_other_actors_arbitrary_mapping_and_patient_scope() {
    let (a, t, _) = demo_with_admin().await;
    for role in ["receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, PATH, selection("haderup"), 403).await;
        assert!(state(&a, &u).await["my_tooth_numbering"].is_null());
    }
    for (k, v) in [
        ("system", json!("custom")),
        ("staff_id", json!(2)),
        ("patient_id", json!(1)),
        ("confirm", json!(false)),
        ("mapping", json!({})),
    ] {
        let mut d = selection("haderup");
        d[k] = v;
        call(&a, &t, PATH, d, 422).await;
    }
    call(&a, &t, PATH, selection("haderup"), 200).await;
}
