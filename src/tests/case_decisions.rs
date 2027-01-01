use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::*;
async fn offer(a: &Router, t: &str) -> Value {
    let alt=call(a,t,"/api/procedures",json!({"patient_id":1,"code":"ALTERNATE","description":"Unselected service","fee_cents":65000}),201).await;
    call(a,t,"/api/care/cases",json!({"name":"First choices","patient_id":1,"follow_up":date_at(3),"options":[
 {"name":"Extra visit","notes":"Private explanation","lines":[{"procedure_id":alt["id"],"phase":1,"fee_cents":65000}]},
 {"name":"Routine visit","notes":"Private callback","insurance_cents":4500,"lines":[{"procedure_id":3,"phase":1,"fee_cents":8500}]}
 ]}),201).await
}
fn choose() -> Value {
    json!({"patient_id":1,"revision":1,"option_index":1,"signer":"Alex Rivera","attest":true,"status":"accepted","note":"Private decision log"})
}
fn grant(c: &Value) -> Value {
    json!({"patient_id":1,"form_ids":[],"show_balance":false,"case_id":c["id"],"case_revision":1})
}
fn signature() -> Value {
    json!({"signature_method":"drawn","signer_role":"patient","strokes":[[{"x":0.3,"y":0.7},{"x":0.6,"y":0.2}]]})
}
#[tokio::test]
async fn case_decisions_signatures_validate_before_changing_care_and_freeze_the_presentation() {
    let (a, t, db) = demo_with_admin().await;
    let c = offer(&a, &t).await;
    let path = format!("/api/care/cases/{}/decision", c["id"]);
    for (field, value) in [
        ("signature_method", json!("typed")),
        ("signer_role", json!("guardian")),
        ("strokes", json!([[{"x":2.0,"y":0.0},{"x":0,"y":0}]])),
        ("strokes", json!([[{"x":0.4,"y":0.2},{"x":0.4,"y":0.2}]])),
        ("signer_name", json!("Someone Else")),
    ] {
        let mut v = choose();
        v["signature"] = signature();
        v["signature"][field] = value;
        call(&a, &t, &path, v, 422).await;
    }
    let mut v = choose();
    v["signer"] = json!("Jamie Chen");
    v["signature"] = signature();
    call(&a, &t, &path, v.clone(), 422).await;
    let s = state(&a, &t).await;
    assert_eq!(s["treatment_decisions"], json!([]));
    assert_eq!(s["procedures"][0]["status"], "proposed");
    v["signature"]["signer_role"] = json!("guardian");
    v["signature"]["guardian_relationship"] = json!("Fictional guardian");
    call(&a, &t, &path, v.clone(), 200).await;
    call(&a, &t, &path, v, 409).await;
    let s = state(&a, &t).await;
    let d = &s["treatment_decisions"][0];
    assert_eq!(d["method"], "drawn");
    assert_eq!(d["selected"], "Routine visit");
    assert_eq!(d["signer_role"], "guardian");
    assert_eq!(s["treatment_decisions"].as_array().unwrap().len(), 1);
    assert!(!s.to_string().contains("Fictional guardian"));
    let body = json!({"patient_id":1,"case_id":c["id"]});
    let url = format!("/api/care/decisions/{}/evidence", d["id"]);
    let e = call(&a, &t, &url, body.clone(), 200).await;
    assert_eq!(e["signature"]["strokes"], signature()["strokes"]);
    assert_eq!(
        e["signature"]["guardian_relationship"],
        "Fictional guardian"
    );
    let wrong = json!({"patient_id":4,"case_id":c["id"]});
    call(&a, &t, &url, wrong, 422).await;
    call(
        &a,
        &t,
        ISSUE,
        json!({"patient_id":1,"form_ids":[],"show_balance":false,"decision_id":d["id"]}),
        409,
    )
    .await;
    let summary = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=treatment_decisions&q=routine",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(summary["total"], 1);
    for hidden in [
        "8500",
        "Private",
        "Fictional guardian",
        "Jamie Chen",
        "strokes",
        "handout",
    ] {
        assert!(
            !contains_display_value(&summary, hidden),
            "{hidden}: {summary}"
        );
    }
    {
        let conn = db.lock().unwrap();
        let mut p = record(&conn, "patients", 1).ok().unwrap();
        p["name"] = json!("Renamed chart");
        assert!(save(&conn, "patients", 1, &p).is_ok());
    }
    let doc = call(
        &a,
        &t,
        &format!("/api/care/cases/{}/handout", c["id"]),
        json!({"patient_id":1,"revision":2}),
        200,
    )
    .await;
    assert_eq!(doc["patient"]["name"], "Alex Rivera");
    assert_eq!(doc["receipt"]["id"], d["id"]);
    assert!(!doc.to_string().contains("Private"));
}
#[tokio::test]
async fn case_decisions_release_exactly_the_signed_choice_and_hide_prior_receipts_after_identity_change()
 {
    let (a, t, db) = demo_with_admin().await;
    let c = offer(&a, &t).await;
    let (u, v) = open(&a, &t, grant(&c)).await;
    assert_eq!(v["decision_receipts"], json!([]));
    let after=act(&a,&u,json!({"action":"decision","id":c["id"],"revision":1,"status":"accepted","option_index":1,"signer":"Alex Rivera","attest":true,"signature":signature()}),200).await;
    let receipts = &after["decision_receipts"];
    assert!(after["treatment"].is_null());
    assert_eq!(receipts[0]["selected"]["insurance_cents"], 4500);
    assert_eq!(receipts[0]["selected"]["name"], "Routine visit");
    for key in [
        "65000",
        "Extra visit",
        "Unselected service",
        "Private",
        "strokes",
        "handout",
        "DEMO-EXAM",
        "Admin",
        "1990-04-12",
        "recorded_by",
    ] {
        assert!(!contains_display_value(receipts, key), "{receipts}");
    }
    let s = state(&a, &t).await;
    let d = &s["treatment_decisions"][0];
    assert_eq!(d["source"], "portal");
    let repeat = json!({"patient_id":1,"form_ids":[],"show_balance":false,"decision_id":d["id"]});
    let staff = super::permissions::setup(&a, &t, "clinician", json!(["treatment"])).await;
    call(&a, &staff, ISSUE, repeat.clone(), 403).await;
    let mut wrong = repeat.clone();
    wrong["patient_id"] = json!(4);
    call(&a, &t, ISSUE, wrong, 422).await;
    let (_, plain) = open(
        &a,
        &t,
        json!({"patient_id":1,"form_ids":[],"show_balance":false}),
    )
    .await;
    assert_eq!(plain["decision_receipts"], json!([]));
    let (token, view) = open(&a, &t, repeat.clone()).await;
    assert_eq!(view["decision_receipts"], *receipts);
    {
        let conn = db.lock().unwrap();
        let mut p = record(&conn, "patients", 1).ok().unwrap();
        p["dob"] = json!("1985-01-01");
        assert!(save(&conn, "patients", 1, &p).is_ok());
    }
    assert_eq!(
        act(&a, &token, json!({"action":"refresh"}), 200).await["decision_receipts"],
        json!([])
    );
    call(&a, &t, ISSUE, repeat, 409).await;
}
#[tokio::test]
async fn case_decisions_declined_office_record_needs_explicit_review_and_never_leaks_on_an_earlier_pass()
 {
    let (a, t, _) = demo_with_admin().await;
    let c = offer(&a, &t).await;
    let (u, _) = open(&a, &t, grant(&c)).await;
    call(&a,&t,&format!("/api/care/cases/{}/decision",c["id"]),json!({"patient_id":1,"status":"declined","revision":1,"signer":"Representative","attest":true}),200).await;
    let v = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert!(v["treatment"].is_null());
    assert_eq!(v["decision_receipts"], json!([]));
    let s = state(&a, &t).await;
    let d = &s["treatment_decisions"][0];
    assert_eq!(d["method"], "reported");
    let path = format!("/api/care/decisions/{}/review", d["id"]);
    let evidence = format!("/api/care/decisions/{}/evidence", d["id"]);
    let review = json!({"patient_id":1,"case_id":c["id"],"decision_status":"declined","selected":null,"confirm":true,"reviewer":"Admin"});
    for role in ["read_only", "receptionist", "billing"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, &path, review.clone(), 403).await;
        let r = state(&a, &user).await;
        assert_eq!(
            r["treatment_decisions"].as_array().unwrap().len(),
            usize::from(role == "read_only")
        );
        call(
            &a,
            &user,
            &evidence,
            json!({"patient_id":1,"case_id":c["id"]}),
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
    }
    for (key, value, status) in [
        ("decision_status", json!("accepted"), 409),
        ("confirm", json!(false), 422),
        ("patient_id", json!(4), 422),
        ("reviewer", json!("Someone Else"), 422),
        ("selected", json!("Routine visit"), 409),
    ] {
        let mut rejected = review.clone();
        rejected[key] = value;
        call(&a, &t, &path, rejected, status).await;
    }
    let recorded = call(&a, &t, &path, review.clone(), 200).await;
    assert_eq!(recorded["recorded_by"]["name"], "Admin");
    call(&a, &t, &path, review, 409).await;
    let final_state = state(&a, &t).await;
    assert_eq!(final_state["treatment_decisions"], s["treatment_decisions"]);
    assert_eq!(final_state["decision_reviews"].as_array().unwrap().len(), 1);
}
