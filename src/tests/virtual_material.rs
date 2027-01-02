use super::implants::state;
use super::ortho::{call, date_at};
use super::virtual_visits::*;
use super::*;
use crate::virtual_visits::{EVENT, PASSIVE};
async fn offer(a: &Router, t: &str) -> Value {
    call(a,t,"/api/care/cases",json!({"name":"Exam options","patient_id":1,"follow_up":date_at(5),"options":[
 {"name":"Routine choice","notes":"Internal review only","insurance_cents":3600,"lines":[{"procedure_id":3,"phase":1,"fee_cents":8500}]}
 ]}),201).await
}
fn preview(id: &Value, r: Value) -> Value {
    let mut v = host(id, "figure");
    v["operation"] = json!("preview");
    v["reference"] = r;
    v
}
async fn show(a: &Router, t: &str, id: &Value, r: Value) -> Value {
    let mut v = preview(id, r);
    let check = call(a, t, HOST, v.clone(), 200).await;
    v["operation"] = json!("show");
    v["confirm"] = json!(true);
    v["digest"] = check["image"]["digest"].clone();
    let live = call(a, t, HOST, v, 200).await;
    json!({"action":"figure","operation":"open","receipt":live["display"]["receipt"]})
}
#[tokio::test]
async fn virtual_material_plan_presents_only_estimates_and_withdraws_after_the_decision() {
    let (a, t, _) = demo_with_admin().await;
    let case = offer(&a, &t).await;
    let (id, visitor) = connect(&a, &t).await;
    let reference = json!({"kind":"plan","id":case["id"]});
    admit(&a, &t, &id).await;
    let open = show(&a, &t, &id, reference.clone()).await;
    let res = call(&a, &visitor, GUEST, open.clone(), 200).await;
    let doc = &res["image"]["plan"];
    assert_eq!(doc["options"][0]["patient_cents"], 4900);
    assert_eq!(doc["options"][0]["total_cents"], 8500);
    assert_eq!(doc["options"][0]["insurance_cents"], 3600);
    assert_eq!(res["display"]["format"], "plan");
    for word in [
        "Alex",
        "1990",
        "Internal review",
        "procedure_id",
        "patient_id",
        "reference",
        "digest",
        "recorded_by",
        "notes",
        "display_id",
        "appointment_id",
        "case_id",
        "signer",
    ] {
        assert!(!doc.to_string().contains(word), "{word}");
    }
    let before = state(&a, &t).await;
    assert_eq!(before["treatment_cases"][0]["status"], "presented");
    call(&a,&t,&format!("/api/care/cases/{}/decision",case["id"]),json!({"patient_id":1,"revision":1,
    "status":"accepted","option_index":0,"signer":"Alex Rivera","attest":true,"note":"Review was separate."}),200).await;
    call(&a, &visitor, GUEST, open.clone(), 422).await;
    let cleared = call(&a, &visitor, GUEST, json!({"action":"poll"}), 200).await;
    assert!(cleared["display"].is_null());
    let staff = call(&a, &t, PASSIVE, host(&id, "poll"), 200).await;
    assert!(staff["display"].is_null());
    assert_eq!(staff["revision"], cleared["revision"]);
    call(&a, &t, HOST, preview(&id, reference), 422).await;
    let after = state(&a, &t).await;
    assert_eq!(
        after[EVENT].as_array().unwrap().last().unwrap()["event"],
        "withdrawn"
    );
    assert_eq!(after["ledger"], before["ledger"]);
}
#[tokio::test]
async fn virtual_material_staff_only_chart_cannot_be_queried_by_the_patient_or_another_session() {
    let (a, t, _) = demo_with_admin().await;
    let c = demo_staff(&a, &t, "clinician").await;
    let (id, visitor) = connect(&a, &t).await;
    let req = host(&id, "chart");
    call(&a, &c, HOST, req.clone(), 409).await;
    let summary = call(&a, &t, HOST, req.clone(), 200).await;
    assert_eq!(summary["chart"]["patient_id"], 1);
    assert_eq!(summary["chart"]["name"], "Alex Rivera");
    assert_eq!(summary["chart"]["procedures"].as_array().unwrap().len(), 1);
    assert!(!summary["chart"].to_string().contains("Jamie"));
    for _ in 0..2 {
        call(&a, &visitor, GUEST, json!({"action":"chart"}), 422).await;
        let room = call(&a, &visitor, GUEST, json!({"action":"poll"}), 200).await;
        assert!(room.get("chart").is_none());
        assert!(!room.to_string().contains("1990-04-12"));
        if room["phase"] == "waiting" {
            admit(&a, &t, &id).await;
        }
    }
    let poll = call(&a, &t, PASSIVE, host(&id, "poll"), 200).await;
    assert!(poll.get("chart").is_none());
}
#[tokio::test]
async fn virtual_material_radiograph_shares_only_the_rendered_display_and_rejects_unrelated_documents()
 {
    let (a, t, _) = demo_with_admin().await;
    let image = super::dicom::Sample::new(true).signed(&a, &t).await;
    let original = call(&a, &t, "/api/dicom/import", image, 200).await;
    let (id, visitor) = connect(&a, &t).await;
    admit(&a, &t, &id).await;
    for reference in [
        json!({"kind":"radiograph","id":original["original_id"]}),
        json!({"kind":"chart","id":original["display_id"]}),
        json!({"kind":"file","id":original["original_id"]}),
        json!({"kind":"photo","id":original["id"],"slot":0}),
    ] {
        call(&a, &t, HOST, preview(&id, reference), 422).await;
    }
    let r = json!({"kind":"radiograph","id":original["id"]});
    let open = show(&a, &t, &id, r).await;
    let display = call(&a, &visitor, GUEST, open, 200).await;
    let bytes = STANDARD
        .decode(display["image"]["bytes"].as_str().unwrap())
        .unwrap();
    assert!(bytes.starts_with(b"\x89PNG"));
    assert_eq!(sha256_bytes(&bytes), original["display_sha256"]);
    assert_eq!(display["display"]["format"], "radiograph");
}
#[tokio::test]
async fn virtual_material_treatment_permission_blocks_plan_preview_without_blocking_private_review()
{
    let (a, t, _) = demo_with_admin().await;
    let case = offer(&a, &t).await;
    let clinician = super::permissions::setup(&a, &t, "clinician", json!(["treatment"])).await;
    let (id, _) = connect(&a, &clinician).await;
    admit(&a, &clinician, &id).await;
    call(&a, &clinician, HOST, host(&id, "chart"), 200).await;
    call(
        &a,
        &clinician,
        HOST,
        preview(&id, json!({"kind":"plan","id":case["id"]})),
        403,
    )
    .await;
}
