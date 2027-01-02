use super::implants::state;
use super::ortho::call;
use super::*;
const UPDATE: &str = "/api/perio-exams/paths";
fn settings() -> Value {
    json!({"last_id":null, "paths":[{"name":"Full chart","passes":["lb+","ll-","ub+","ul-"],"keys":["probing_depth_mm","gingival_margin_mm","mgj_mm","bleeding"],"sites":"all","group":"site","skip_filled":true,"exclude_implants":false}],"request_id":"periodontal-save-001","confirm":true})
}
#[tokio::test]
async fn perio_paths_are_personal_versioned_and_independent_of_exams() {
    let (a, admin, _) = demo_with_admin().await;
    let t = demo_staff(&a, &admin, "clinician").await;
    let initial = state(&a, &t).await;
    let s = settings();
    let first = call(&a, &t, UPDATE, s.clone(), 201).await;
    assert_eq!(call(&a, &t, UPDATE, s.clone(), 200).await, first);
    call(&a, &admin, UPDATE, s.clone(), 409).await;
    let mine = state(&a, &t).await;
    assert_eq!(mine["my_perio_paths"]["paths"], s["paths"]);
    assert_eq!(mine["my_perio_paths"]["id"], first["id"]);
    assert!(mine.get(crate::perio_paths::KIND).is_none());
    for k in [
        "patients",
        "perio_exams",
        "tooth_findings",
        "procedures",
        "ledger",
    ] {
        assert_eq!(initial[k], mine[k]);
    }
    assert_eq!(
        state(&a, &admin).await["my_perio_paths"]["paths"],
        json!([])
    );
    let mut remove =
        json!({"last_id":null,"paths":[],"confirm":true,"request_id":"periodontal-save-002"});
    call(&a, &t, UPDATE, remove.clone(), 409).await;
    remove["last_id"] = first["id"].clone();
    let next = call(&a, &t, UPDATE, remove, 201).await;
    assert_eq!(next["previous_id"], first["id"]);
    assert_eq!(state(&a, &t).await["my_perio_paths"]["paths"], json!([]));
}
#[tokio::test]
async fn perio_paths_reject_content_and_unavailable_measurements_and_require_write_access() {
    let (a, admin, _) = demo_with_admin().await;
    let s = settings();
    let restricted = super::permissions::setup(&a, &admin, "clinician", json!(["clinical"])).await;
    call(&a, &restricted, UPDATE, s.clone(), 403).await;
    for role in ["billing", "receptionist", "read_only"] {
        let t = demo_staff(&a, &admin, role).await;
        call(&a, &t, UPDATE, s.clone(), 403).await;
        assert!(state(&a, &t).await.get("my_perio_paths").is_none());
    }
    for (key, value) in [
        ("name", json!(" ")),
        ("name", json!("Label\nLine")),
        ("name", json!("A".repeat(61))),
        ("passes", json!(["ub+", "ub-"])),
        ("passes", json!(["ub"])),
        ("passes", json!([])),
        ("passes", json!(["xa+"])),
        ("keys", json!(["probing_depth_mm", "probing_depth_mm"])),
        ("keys", json!(["cal"])),
        ("keys", json!([])),
        ("sites", json!("maybe")),
        ("group", json!(" site")),
        ("skip_filled", json!(null)),
        ("exclude_implants", json!(1)),
        ("patient_id", json!(1)),
        ("commands", json!(["save"])),
    ] {
        let mut v = s.clone();
        v["paths"][0][key] = value;
        call(&a, &admin, UPDATE, v, 422).await;
    }
    let mut v = s.clone();
    v["paths"][0]["keys"] = json!(["mgj_mm"]);
    v["paths"][0]["passes"] = json!(["ul-"]);
    call(&a, &admin, UPDATE, v, 422).await;
    let mut v = s.clone();
    v["paths"]
        .as_array_mut()
        .unwrap()
        .push(s["paths"][0].clone());
    v["paths"][1]["name"] = json!("FULL CHART");
    call(&a, &admin, UPDATE, v, 422).await;
    call(&a, &admin, "/api/perio_navigation", s.clone(), 404).await;
    call(&a, &admin, UPDATE, s, 201).await;
}
