use super::exchange::{profile, reviewed};
use super::ortho::{call, date_at};
use super::predet::{PATH, sent, setup, status};
use super::*;
fn route(r: &Value) -> String {
    format!("/api/exchange/estimates/{}", r["id"])
}
fn file_route(f: &Value) -> String {
    format!("/api/exchange/estimate-files/{}", f["id"])
}
pub(super) async fn start(a: &Router, t: &str) -> (Value, Value) {
    let (plan, input) = setup(a, t).await;
    let r = call(a, t, PATH, input, 200).await;
    call(a, t, "/api/exchange/profiles", profile(&plan), 200).await;
    (r, plan)
}
fn selection(v: &Value) -> Value {
    json!({"patient_id":v["patient_id"],"profile_id":v["profile_id"],"source_digest":v["source_digest"],"last_id":v["last_id"]})
}
async fn edit(a: &Router, t: &str, r: &Value) -> Value {
    let path = route(r);
    let source = call(a, t, &path, Value::Null, 200).await;
    let mut detail = selection(&source);
    detail["confirm"] = json!(true);
    detail["values"] = reviewed(&source)["values"].clone();
    detail["values"]["claim_note"] = json!("Estimate only");
    let saved = call(a, t, &(path.clone() + "/details"), detail, 200).await;
    let q = call(a, t, &path, Value::Null, 200).await;
    assert_eq!(q["valid"], true);
    assert_eq!(saved["id"], q["last_id"]);
    selection(&q)
}
pub(super) async fn preview(a: &Router, t: &str, r: &Value) -> (Value, Value) {
    let choices = edit(a, t, r).await;
    let p = call(a, t, &(route(r) + "/preview"), choices.clone(), 200).await;
    let req = json!({"selection":choices,"request_id":"predetermination-demo-file-01","confirm":true,"date":p["batch"]["date"],"time":p["batch"]["time"],"digest":p["digest"]});
    (p, req)
}
pub(super) fn handoff(f: &Value) -> Value {
    json!({"patient_id":f["patient_id"],"revision":f["revision"],"target":"recorded","follow_up":date_at(5),"note":"Outside transfer example 12","confirm":true})
}
#[tokio::test]
async fn estimate_files_mark_pb_and_do_not_create_claim_or_charge() {
    let (a, t, _) = demo_with_admin().await;
    let (r, _) = start(&a, &t).await;
    let bill = demo_staff(&a, &t, "billing").await;
    let (p, v) = preview(&a, &bill, &r).await;
    let data = p["data"].as_str().unwrap();
    assert!(data.starts_with("ISA*00"));
    assert_eq!(&data[102..106], "T*:~");
    assert!(!data.contains("DTP*472*"));
    let clm = data
        .lines()
        .find(|l| l.starts_with("CLM*"))
        .unwrap()
        .trim_end_matches('~')
        .split('*')
        .collect::<Vec<_>>();
    assert_eq!(clm[1], format!("ENAMEL-EST-{}", r["id"]));
    assert_eq!(clm[2], "85.00");
    assert_eq!(clm.len(), 20);
    assert_eq!(clm[19], "PB");
    assert!(data.contains("REF*6R*ENAMEL-EST-3~"));
    assert!(!p.to_string().contains("Proposed treatment only"));
    assert!(data.contains("NTE*ADD*Estimate only~"));
    assert!(data.contains("SV3*AD:D0000*85.00~"));
    let path = route(&r) + "/prepare";
    let f = call(&a, &bill, &path, v.clone(), 200).await;
    assert_eq!(call(&a, &bill, &path, v, 200).await, f);
    let stored = call(&a, &bill, &file_route(&f), Value::Null, 200).await;
    assert_eq!(stored["data"], data);
    call(&a, &bill, &status(&r), sent(&r), 409).await;
    call(&a, &bill, &route(&r), Value::Null, 409).await;
    let state = call(&a, &bill, &(file_route(&f) + "/status"), handoff(&f), 200).await;
    assert_eq!(state["status"], "recorded");
    call(&a, &bill, &(file_route(&f) + "/status"), handoff(&f), 409).await;
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    for k in [
        "claims",
        "ledger",
        "claim_files",
        "claim_batches",
        "claim_activities",
    ] {
        assert_eq!(s[k], json!([]), "{k}");
    }
    assert_eq!(s["predeterminations"][0]["status"], "sent");
    assert_eq!(s["predeterminations"][0]["follow_up"], date_at(5));
    assert_eq!(
        s["predeterminations"][0]["events"][0]["estimate_file_id"],
        f["id"]
    );
    assert_eq!(s["procedures"][0]["status"], "planned");
}
#[tokio::test]
async fn estimate_files_hold_changed_services_for_review_without_hindering_charge_recording() {
    let (a, t, _) = demo_with_admin().await;
    let (r, _) = start(&a, &t).await;
    let (_, req) = preview(&a, &t, &r).await;
    let path = route(&r) + "/prepare";
    let mut stale = req.clone();
    stale["digest"] = json!("wrong");
    call(&a, &t, &path, stale, 409).await;
    let f = call(&a, &t, &path, req, 200).await;
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    let p = file_route(&f) + "/status";
    call(&a, &t, &p, handoff(&f), 409).await;
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["estimate_files"][0]["status"], "prepared");
    assert_eq!(s["predeterminations"][0]["status"], "draft");
    let outcome=call(&a,&t,&p,json!({"revision":1,"patient_id":1,"target":"retired","confirm":true,"note":"Service has been delivered"}),200).await;
    assert_eq!(outcome["status"], "retired");
    let c = call(
        &a,
        &t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":r["enrollment_id"],"procedure_ids":[3]}),
        201,
    )
    .await;
    let (s, m) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/claims/{}/status", c["id"]),
        json!({"status":"ready"}),
    )
    .await;
    assert_eq!(s, 200, "{m}");
    let items = super::exchange::ready(&a, &t).await;
    let claim = call(&a, &t, "/api/exchange/preview", items, 200).await;
    assert_eq!(claim["batch"]["control"], 2);
    let data = claim["data"].as_str().unwrap();
    assert!(data.contains("CLM*ENAMEL-") && data.contains("DTP*472*"));
    assert!(!data.contains("***PB~"));
}
#[tokio::test]
async fn estimate_files_block_changed_identity_profile_stale_details_and_secondary_coverage() {
    let (a, t, _) = demo_with_admin().await;
    let (r, plan) = start(&a, &t).await;
    let path = route(&r);
    let old = call(&a, &t, &path, Value::Null, 200).await;
    let mut review = selection(&old);
    review["confirm"] = json!(true);
    review["values"] = reviewed(&old)["values"].clone();
    for field in ["authorization", "predetermination"] {
        let mut invalid = review.clone();
        invalid["values"][field] = json!("not-a-claim");
        call(&a, &t, &(path.clone() + "/details"), invalid, 422).await;
    }
    let picked = edit(&a, &t, &r).await;
    call(&a, &t, &(path.clone() + "/details"), review, 409).await;
    let mut change = profile(&plan);
    change["last_id"] = picked["profile_id"].clone();
    change["values"]["receiver"] = json!("NEWDEMO");
    call(&a, &t, "/api/exchange/profiles", change, 200).await;
    call(&a, &t, &(path.clone() + "/preview"), picked, 409).await;
    let (s, body) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"dob":"1982-01-22"}),
    )
    .await;
    assert_eq!(s, 200, "{body}");
    call(&a, &t, &path, Value::Null, 409).await;
    let (a, t, _) = demo_with_admin().await;
    let (_, mut v) = setup(&a, &t).await;
    let other = call(
        &a,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Second","plan_name":"Family"}),
        201,
    )
    .await;
    let e=call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":other["id"],"priority":2,"subscriber_name":"Alex Rivera","subscriber_id":"SECONDARY","effective_date":"2020-01-01"}),201).await;
    v["enrollment_id"] = e["id"].clone();
    let secondary = call(&a, &t, PATH, v, 200).await;
    let msg = call(&a, &t, &route(&secondary), Value::Null, 422).await;
    assert!(
        msg["error"]
            .as_str()
            .unwrap()
            .contains("primary dental coverage")
    );
}
#[tokio::test]
async fn estimate_files_follow_billing_privileges_and_scope() {
    let (a, t, _) = demo_with_admin().await;
    let (r, _) = start(&a, &t).await;
    let (_, v) = preview(&a, &t, &r).await;
    let limited = super::permissions::setup(&a, &t, "billing", json!(["claims"])).await;
    let path = route(&r) + "/prepare";
    call(&a, &limited, &path, v.clone(), 403).await;
    let f = call(&a, &t, &path, v.clone(), 200).await;
    let status = file_route(&f) + "/status";
    let mut wrong = handoff(&f);
    wrong["patient_id"] = json!(4);
    call(&a, &t, &status, wrong, 422).await;
    call(&a, &limited, &status, handoff(&f), 403).await;
    for role in ["read_only", "receptionist", "clinician"] {
        let token = demo_staff(&a, &t, role).await;
        let readable = role == "read_only";
        call(
            &a,
            &token,
            &file_route(&f),
            Value::Null,
            if readable { 200 } else { 403 },
        )
        .await;
        call(&a, &token, &path, v.clone(), 403).await;
        call(&a, &token, &status, handoff(&f), 403).await;
        let state = call(&a, &token, "/api/state", Value::Null, 200).await;
        assert_eq!(
            state["estimate_files"].as_array().unwrap().len(),
            usize::from(readable)
        );
    }
}
