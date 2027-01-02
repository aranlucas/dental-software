use super::implants::state;
use super::ortho::call;
use super::*;
const PREVIEW: &str = "/api/payers/preview";
const COMMIT: &str = "/api/payers/save";
pub(super) fn org(name: &str, id: &str) -> Value {
    json!({"operation":"organization","status":"active","revision":0,"values":{"kind":"payer","name":name,"payer_id":id,"phone":"202-555-0100","contact":"Pat Lane"},"reason":"Carrier provided contact sheet"})
}
fn employer(name: &str) -> Value {
    let mut v = org(name, "");
    v["values"]["kind"] = json!("employer");
    v
}
pub(super) fn plan(id: &Value) -> Value {
    json!({"operation":"group","revision":0,"status":"active","reason":"New employer plan","definition":{"carrier":"River","plan_name":"North Plus","annual_max_cents":124500,"coverage_percent":80},"values":{"payer_ref":id,"number":"G-44","name":"Management","class":"ppo"}})
}
async fn prepare(a: &Router, t: &str, d: Value, req: &str) -> Value {
    let r = call(a, t, PREVIEW, d.clone(), 200).await;
    json!({"change":d,"expected":r["stamp"],"confirm":true,"request_id":format!("review-plan-action-{req}"),"accept_warnings":true})
}
pub(super) async fn publish(a: &Router, t: &str, d: Value, req: &str) -> Value {
    let v = prepare(a, t, d, req).await;
    call(a, t, COMMIT, v, 201).await
}
fn add_member(plan: &Value) -> Value {
    json!({"patient_id":1,"plan_id":plan,"subscriber_name":"Alex Rivera","subscriber_id":"SUB-18","effective_date":"2021-02-01"})
}
#[tokio::test]
async fn payers_register_edit_and_combine_organizations_without_moving_enrollments_or_rewriting_the_plan()
 {
    let (a, admin, _) = demo_with_admin().await;
    let t = demo_staff(&a, &admin, "billing").await;
    let first = prepare(&a, &t, org("River", "RV88"), "first").await;
    let added = call(&a, &t, COMMIT, first.clone(), 201).await;
    assert_eq!(call(&a, &t, COMMIT, first.clone(), 200).await, added);
    let payer = &added["entity_id"];
    let mut forged = first;
    forged["change"]["reason"] = json!("Something else");
    call(&a, &t, COMMIT, forged, 409).await;
    call(&a, &t, PREVIEW, org("R-IVER", "rv88"), 409).await;
    let before = state(&a, &t).await;
    assert_eq!(before["payer_organizations"][0]["revision"], 1);
    let mut edit = org("River", "RV88");
    edit["id"] = payer.clone();
    edit["revision"] = json!(1);
    edit["values"]["phone"] = json!("202-555-0101");
    publish(&a, &t, edit.clone(), "edit").await;
    call(&a, &t, PREVIEW, edit.clone(), 409).await;
    let company = publish(&a, &t, employer("Example firm"), "team").await;
    let mut define = plan(payer);
    define["values"]["employer_ref"] = company["entity_id"].clone();
    let evt = publish(&a, &t, define, "policy").await;
    let id = &evt["plan_ids"][0];
    let original = state(&a, &t).await;
    edit["revision"] = json!(2);
    edit["status"] = json!("retired");
    call(&a, &t, PREVIEW, edit, 409).await;
    let keep = publish(&a, &t, org("River Health", "RV88"), "other").await;
    assert!(keep["warnings"][0].as_str().unwrap().contains("duplicate"));
    let change = json!({"operation":"combine","id":payer,"revision":2,"keep_id":keep["entity_id"],"keep_revision":1,"reason":"Matched carrier numbers"});
    let stale = prepare(&a, &t, change.clone(), "stale").await;
    let member = call(&a, &t, "/api/enrollments", add_member(id), 201).await;
    call(&a, &t, COMMIT, stale, 409).await;
    let report = call(&a, &t, PREVIEW, change.clone(), 200).await;
    assert_eq!(report["patients"], 1);
    assert_eq!(report["plans"][0]["enrollments"], 1);
    let mut req = prepare(&a, &t, change.clone(), "merge").await;
    req["accept_warnings"] = json!(false);
    call(&a, &t, COMMIT, req.clone(), 422).await;
    req["accept_warnings"] = json!(true);
    let event = call(&a, &t, COMMIT, req.clone(), 201).await;
    assert_eq!(call(&a, &t, COMMIT, req, 200).await, event);
    let result = state(&a, &t).await;
    assert_eq!(result["insurance_plans"], original["insurance_plans"]);
    assert_eq!(result["enrollments"][0], member);
    assert_eq!(
        result["payer_groups"][0]["values"]["employer_ref"],
        company["entity_id"]
    );
    assert_eq!(
        result["payer_groups"][0]["values"]["payer_ref"],
        keep["entity_id"]
    );
    assert_eq!(
        result["payer_groups"][0]["events"][0]["values"]["payer_ref"],
        *payer
    );
    assert_eq!(
        result["payer_organizations"][0]["combined_into"],
        keep["entity_id"]
    );
    assert_eq!(result["payer_organizations"][0]["status"], "combined");
    assert_eq!(
        result["payer_organizations"][0]["events"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    call(&a, &t, PREVIEW, change, 409).await;
    call(&a, &t, PREVIEW, plan(payer), 409).await;
}
#[tokio::test]
async fn payers_retire_reopen_and_correct_a_linked_plan_while_preserving_active_coverage() {
    let (a, t, _) = demo_with_admin().await;
    let evt = publish(&a, &t, org("River", ""), "org").await;
    let added = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"River","plan_name":"Legacy"}),
        201,
    )
    .await;
    let id = &added["id"];
    let member = call(&a, &t, "/api/enrollments", add_member(id), 201).await;
    let mut assign = plan(&evt["entity_id"]);
    assign["plan_id"] = id.clone();
    call(&a, &t, PREVIEW, assign.clone(), 422).await;
    assign["definition"] = Value::Null;
    publish(&a, &t, assign.clone(), "link").await;
    assign["status"] = json!("retired");
    assign["revision"] = json!(1);
    publish(&a, &t, assign.clone(), "retire").await;
    let mut another = add_member(id);
    another["patient_id"] = json!(4);
    call(&a, &t, "/api/enrollments", another.clone(), 409).await;
    let st = state(&a, &t).await;
    assert_eq!(st["enrollments"][0], member);
    assert_eq!(st["payer_groups"][0]["status"], "retired");
    assign["revision"] = json!(2);
    assign["status"] = json!("active");
    publish(&a, &t, assign, "reopen").await;
    call(&a, &t, "/api/enrollments", another, 201).await;
}
#[tokio::test]
async fn payers_enforce_write_and_view_access_validation_and_transaction_boundaries() {
    let (a, t, _) = demo_with_admin().await;
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    let draft = org("River", "RV88");
    let prepared = prepare(&a, &t, draft.clone(), "office").await;
    call(&a, &t, COMMIT, prepared.clone(), 201).await;
    for role in ["read_only", "receptionist", "clinician", "billing"] {
        let token = if role == "billing" {
            blocked.clone()
        } else {
            demo_staff(&a, &t, role).await
        };
        let st = state(&a, &token).await;
        assert_eq!(
            st["payer_organizations"].as_array().unwrap().len(),
            usize::from(matches!(role, "read_only" | "billing"))
        );
        call(&a, &token, PREVIEW, draft.clone(), 403).await;
        call(&a, &token, COMMIT, prepared.clone(), 403).await;
    }
    for k in crate::payers::RECORDS {
        call(&a, &t, &format!("/api/{k}"), json!({"revision":1}), 404).await;
    }
    for (key, val) in [
        ("fax", "nnn"),
        ("payer_id", "bad~id"),
        ("name", " - "),
        ("email", "test@example"),
        ("kind", "unknown"),
        ("script", "unexpected"),
    ] {
        let mut wrong = org("Testing", "AA22");
        wrong["values"][key] = json!(val);
        call(&a, &t, PREVIEW, wrong, 422).await;
    }
    let e = publish(&a, &t, employer("Example"), "employer").await;
    call(&a, &t, PREVIEW, plan(&e["entity_id"]), 409).await;
    let id = state(&a, &t).await["payer_organizations"][0]["id"].clone();
    let mut invalid = plan(&id);
    invalid["definition"]["fee_schedule_version_id"] = json!(123);
    call(&a, &t, PREVIEW, invalid.clone(), 422).await;
    invalid["definition"]
        .as_object_mut()
        .unwrap()
        .remove("fee_schedule_version_id");
    invalid["definition"]["coverage_percent"] = json!(102);
    call(&a, &t, PREVIEW, invalid, 422).await;
    let mut wrong = prepare(&a, &t, plan(&id), "altered").await;
    wrong["change"]["values"]["number"] = json!("G-99");
    call(&a, &t, COMMIT, wrong, 409).await;
    let st = state(&a, &t).await;
    assert_eq!(st["insurance_plans"], json!([]));
    assert_eq!(st["payer_groups"], json!([]));
}
