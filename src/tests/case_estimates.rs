use super::ortho::{call, date_at};
use super::predet::{quote, quoted, setup, status};
use super::*;
const CASE: &str = "/api/care/cases";
fn proposal(q: &Value) -> Value {
    json!({"patient_id":1,"name":"Fictional estimate test","follow_up":date_at(7),"options":[{"name":"Option A","notes":"Keep staff evidence separate","estimate":{"id":q["id"],"revision":q["revision"]},"lines":[{"procedure_id":3,"phase":1,"fee_cents":8500}]}]})
}
fn change(case: &Value, q: &Value) -> Value {
    json!({"patient_id":1,"revision":case["revision"],"option_index":0,"estimate":{"id":q["id"],"revision":q["revision"]},"note":"Reviewed revised correspondence","confirm":true})
}
fn accept(case: &Value) -> Value {
    json!({"patient_id":1,"revision":case["revision"],"option_index":0,"status":"accepted","attest":true,"signer":"Alex Rivera"})
}
fn endpoint(c: &Value, method: &str) -> String {
    format!("/api/care/cases/{}/{method}", c["id"])
}
#[tokio::test]
async fn case_estimates_follow_selected_procedures_and_release_only_the_amounts() {
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let q = quoted(&a, &t, &v).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let s = call(&a, &clinician, "/api/state", Value::Null, 200).await;
    assert_eq!(s["case_estimates"][0]["id"], q["id"]);
    assert_eq!(s["predeterminations"], json!([]));
    for k in [
        "reference",
        "subscriber_id",
        "narrative",
        "attachments",
        "events",
        "note",
        "message",
    ] {
        assert!(s["case_estimates"][0].get(k).is_none());
    }
    let option = proposal(&q);
    let c = call(&a, &clinician, CASE, option, 201).await;
    assert_eq!(c["options"][0]["insurance_cents"], 5200);
    assert_eq!(c["options"][0]["estimate"]["patient_cents"], 2500);
    let pass = call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"case_id":c["id"],"case_revision":c["revision"],"form_ids":[],"show_balance":false}),
        200,
    )
    .await;
    let (s, view) = request(
        &a,
        "POST",
        "/api/portal/enter",
        json!({"pass":pass["pass"]}),
    )
    .await;
    assert_eq!(s, 200, "{view}");
    let o = &view["view"]["treatment"]["options"][0];
    assert_eq!(o["estimate"]["patient_cents"], 2500, "{view}");
    assert_eq!(o["estimate"]["reduction_cents"], 800);
    for hidden in [
        "XX-1",
        "EST-17",
        "Keep staff evidence",
        "Internal reply",
        "Proposed treatment",
        "revision\":3",
        "message\"",
    ] {
        assert!(!o.to_string().contains(hidden), "{o}");
    }
    let mut correction = quote(&q);
    correction["lines"][0]["benefit_cents"] = json!(3800);
    let q2 = call(&a, &t, &status(&q), correction, 200).await;
    let token = view["token"].as_str().unwrap();
    let refresh = call(
        &a,
        token,
        "/api/portal/action",
        json!({"action":"refresh"}),
        200,
    )
    .await;
    assert!(refresh["treatment"].is_null());
    call(&a,token,"/api/portal/action",json!({"action":"decision","id":c["id"],"revision":1,"option_index":0,"status":"accepted","attest":true,"signer":"Example"}),409).await;
    call(&a, &t, &endpoint(&c, "decision"), accept(&c), 409).await;
    call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"case_id":c["id"],"case_revision":c["revision"],"form_ids":[],"show_balance":false}),
        409,
    )
    .await;
    call(
        &a,
        &clinician,
        &endpoint(&c, "estimate"),
        change(&c, &q),
        409,
    )
    .await;
    let updated = call(
        &a,
        &clinician,
        &endpoint(&c, "estimate"),
        change(&c, &q2),
        200,
    )
    .await;
    assert_eq!(updated["options"][0]["estimate"]["patient_cents"], 3900);
    assert_eq!(
        updated["events"][0]["before"]["estimate"],
        c["options"][0]["estimate"]
    );
    assert_eq!(
        updated["events"][0]["after"]["estimate"],
        updated["options"][0]["estimate"]
    );
    let refresh = call(
        &a,
        token,
        "/api/portal/action",
        json!({"action":"refresh"}),
        200,
    )
    .await;
    assert!(refresh["treatment"].is_null());
    let final_item = call(
        &a,
        &clinician,
        &endpoint(&c, "decision"),
        accept(&updated),
        200,
    )
    .await;
    assert_eq!(final_item["status"], "accepted");
    call(
        &a,
        &clinician,
        &endpoint(&c, "estimate"),
        change(&final_item, &q2),
        409,
    )
    .await;
}
#[tokio::test]
async fn case_estimates_validates_ownership_lines_revisions_and_amounts_independently() {
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let q = quoted(&a, &t, &v).await;
    let mut other = proposal(&q);
    other["patient_id"] = json!(4);
    other["options"][0]["lines"][0]["procedure_id"] = json!(6);
    call(&a, &t, CASE, other, 422).await;
    for patch in [
        json!({"insurance_cents":7000}),
        json!({"estimate":{"id":q["id"],"revision":q["revision"],"benefit_cents":7000}}),
    ] {
        let mut input = proposal(&q);
        input["options"][0]
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        call(&a, &t, CASE, input, 422).await;
    }
    let extra = call(
        &a,
        &t,
        "/api/procedures",
        json!({"patient_id":1,"description":"Demo service","code":"DEMO-B","fee_cents":4500}),
        201,
    )
    .await;
    let mut changed = proposal(&q);
    changed["options"][0]["lines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"procedure_id":extra["id"],"fee_cents":4500,"phase":1}));
    call(&a, &t, CASE, changed, 409).await;
    let old = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(old["treatment_cases"], json!([]));
    assert_eq!(old["procedures"][0]["status"], "planned");
    let (code, msg) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/procedures/3",
        json!({"description":"Edited test service"}),
    )
    .await;
    assert_eq!(code, 200, "{msg}");
    call(&a, &t, CASE, proposal(&q), 409).await;
}
#[tokio::test]
async fn case_estimates_allow_only_authorized_and_confirmed_changes_and_preserve_prior_manual_values()
 {
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let q = quoted(&a, &t, &v).await;
    let mut input = proposal(&q);
    input["options"][0]["estimate"] = Value::Null;
    input["options"][0]["insurance_cents"] = json!(3500);
    let c = call(&a, &t, CASE, input, 201).await;
    let path = endpoint(&c, "estimate");
    for token in [
        demo_staff(&a, &t, "billing").await,
        demo_staff(&a, &t, "receptionist").await,
        demo_staff(&a, &t, "read_only").await,
        super::permissions::setup(&a, &t, "clinician", json!(["treatment"])).await,
    ] {
        call(&a, &token, &path, change(&c, &q), 403).await;
    }
    let mut bad = change(&c, &q);
    bad["confirm"] = json!(false);
    call(&a, &t, &path, bad, 422).await;
    let u = call(&a, &t, &path, change(&c, &q), 200).await;
    assert_eq!(u["events"][0]["before"]["insurance_cents"], 3500);
    call(&a, &t, &path, change(&c, &q), 409).await;
    let mut clear = change(&u, &q);
    clear["estimate"] = Value::Null;
    clear["insurance_cents"] = json!(9500);
    call(&a, &t, &path, clear.clone(), 422).await;
    clear["insurance_cents"] = Value::Null;
    let after = call(&a, &t, &path, clear, 200).await;
    assert!(after["options"][0]["insurance_cents"].is_null());
    assert!(after["options"][0].get("estimate").is_none());
    assert_eq!(
        after["events"][1]["before"]["estimate"]["benefit_cents"],
        5200
    );
    assert_eq!(after["options"][0]["lines"], c["options"][0]["lines"]);
}
#[tokio::test]
async fn case_estimates_count_only_each_options_matching_subset_once() {
    let (a, t, _) = demo_with_admin().await;
    let (_, mut v) = setup(&a, &t).await;
    let extra = call(
        &a,
        &t,
        "/api/procedures",
        json!({"patient_id":1,"description":"Demo service","code":"DEMO-B","fee_cents":4500}),
        201,
    )
    .await;
    v["procedure_ids"] = json!([3, extra["id"]]);
    v["expected_lines"].as_array_mut().unwrap().push(json!({"procedure_id":extra["id"],"description":"Demo service","code":"DEMO-B","fee_cents":4500,"tooth":"","surfaces":""}));
    let r = call(&a, &t, super::predet::PATH, v, 200).await;
    let sent = call(&a, &t, &status(&r), super::predet::sent(&r), 200).await;
    let mut estimates = quote(&sent);
    estimates["lines"].as_array_mut().unwrap().push(json!({"procedure_id":extra["id"],"decision":"alternative","message":"Private test evidence","benefit_cents":2000,"reduction_cents":500,"deductible_cents":500}));
    let q = call(&a, &t, &status(&r), estimates, 200).await;
    let mut input = proposal(&q);
    let mut other = input["options"][0].clone();
    other["name"] = json!("Both");
    other["lines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"procedure_id":extra["id"],"fee_cents":4500,"phase":2}));
    input["options"].as_array_mut().unwrap().push(other);
    let c = call(&a, &t, CASE, input, 201).await;
    let o = &c["options"];
    assert_eq!(o[0]["estimate"]["lines"].as_array().unwrap().len(), 1);
    assert_eq!(o[0]["estimate"]["patient_cents"], 2500);
    assert_eq!(o[1]["estimate"]["patient_cents"], 4500);
    assert_eq!(o[1]["estimate"]["benefit_cents"], 7200);
    assert_eq!(o[1]["estimate"]["reduction_cents"], 1300);
    assert_eq!(o[1]["estimate"]["deductible_cents"], 1700);
    assert!(!c.to_string().contains("Private test evidence"));
    call(&a,&t,&status(&r),json!({"patient_id":1,"revision":q["revision"],"status":"withdrawn","note":"Test","confirm":true}),200).await;
    call(&a, &t, &endpoint(&c, "decision"), accept(&c), 409).await;
    let after = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(after["case_estimates"], json!([]));
    assert!(after["ledger"].as_array().unwrap().is_empty());
}
#[tokio::test]
async fn handout_projects_only_patient_fields_rechecks_current_estimates_and_holds_the_decision_amounts()
 {
    let (a, t, _) = demo_with_admin().await;
    let (_, v) = setup(&a, &t).await;
    let q = quoted(&a, &t, &v).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let c = call(&a, &clinician, CASE, proposal(&q), 201).await;
    let url = endpoint(&c, "handout");
    let req = json!({"patient_id":1,"revision":1});
    let visible = call(&a, &clinician, &url, req.clone(), 200).await;
    let option = &visible["options"][0];
    assert_eq!(option["patient_cents"], 2500);
    assert_eq!(option["lines"][0]["patient_cents"], 2500);
    assert_eq!(option["lines"][0]["savings_cents"], 800);
    assert_eq!(option["lines"][0]["insurance_cents"], 5200);
    for forbidden in [
        "Keep staff evidence",
        "Internal reply",
        "EST-17",
        "XX-1",
        "follow_up",
        "events",
        "recorded_by",
        "procedure_id",
        "provider",
        "Proposed treatment",
    ] {
        assert!(!visible.to_string().contains(forbidden), "{visible}");
    }
    for (role, code) in [("billing", 403), ("receptionist", 403), ("read_only", 200)] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, &url, req.clone(), code).await;
    }
    call(&a, &t, &url, json!({"patient_id":4,"revision":1}), 422).await;
    let mut correction = quote(&q);
    correction["lines"][0]["benefit_cents"] = json!(3800);
    let q2 = call(&a, &t, &status(&q), correction, 200).await;
    call(&a, &clinician, &url, req.clone(), 409).await;
    let revised = call(
        &a,
        &clinician,
        &endpoint(&c, "estimate"),
        change(&c, &q2),
        200,
    )
    .await;
    call(&a, &t, &url, req, 409).await;
    let mut decision = accept(&revised);
    decision["note"] = json!("Staff-only call notes");
    let chosen = call(&a, &clinician, &endpoint(&c, "decision"), decision, 200).await;
    let printed = call(
        &a,
        &t,
        &url,
        json!({"patient_id":1,"revision":chosen["revision"]}),
        200,
    )
    .await;
    assert_eq!(printed["decision"]["status"], "accepted");
    assert_eq!(printed["decision"]["signer"], "Alex Rivera");
    assert_eq!(printed["decision"]["selected_option"], 0);
    assert_eq!(printed["options"][0]["insurance_cents"], 3800);
    assert!(
        !printed.to_string().contains("Staff-only")
            && !printed.to_string().contains("Reviewed revised")
    );
}
#[tokio::test]
async fn handout_never_allocates_a_manual_amount_across_treatments_or_offers_a_withdrawn_case() {
    let (a, t, _) = demo_with_admin().await;
    let v = json!({"patient_id":1,"name":"Options","follow_up":date_at(4),"options":[{"name":"A","insurance_cents":3500,"lines":[{"phase":1,"procedure_id":3,"fee_cents":8500}]},{"name":"B","lines":[{"phase":1,"procedure_id":3,"fee_cents":8500}]}]});
    let c = call(&a, &t, CASE, v, 201).await;
    let url = endpoint(&c, "handout");
    let visible = call(&a, &t, &url, json!({"patient_id":1,"revision":1}), 200).await;
    assert_eq!(visible["options"][0]["patient_cents"], 5000);
    assert!(visible["options"][0]["lines"][0]["patient_cents"].is_null());
    assert!(visible["options"][1]["patient_cents"].is_null());
    call(
        &a,
        &t,
        &endpoint(&c, "decision"),
        json!({"patient_id":1,"revision":1,"status":"withdrawn","note":"Revised proposal"}),
        200,
    )
    .await;
    call(&a, &t, &url, json!({"patient_id":1,"revision":2}), 409).await;
}
