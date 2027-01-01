use super::*;
use std::io::{Cursor, Read};
use zip::ZipArchive;
fn scope() -> Value {
    json!({"patient_id":1,"purpose":"Transfer chart","recipient":"Demo specialist","sections":["clinical","visits","account"],"document_ids":[],"exclude":[]})
}
async fn call(a: &Router, t: &str, route: &str, data: Value, code: u16) -> Value {
    let (s, out) = authenticated_request(
        a,
        t,
        if data.is_null() { "GET" } else { "POST" },
        &format!("/api/copies/{route}"),
        data,
    )
    .await;
    assert_eq!(s, code, "{route} {out}");
    out
}
async fn authorization(a: &Router, t: &str, v: &Value) -> Value {
    let preview = call(a, t, "preview", v.clone(), 200).await;
    json!({"selection":v,"digest":preview["digest"],"request_id":"record-copy-test-01","confirmed":true})
}
#[tokio::test]
async fn copies_export_only_reviewed_fields_and_safe_original_names_then_log_delivery() {
    let (a, t, _) = demo_with_admin().await;
    let raw = b"%PDF-1.4\nOriginal of test";
    let (_,doc)=authenticated_request(&a,&t,"POST","/api/documents",json!({"patient_id":1,"name":"../../<Sample>.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(raw)})).await;
    let id = doc["id"].as_i64().unwrap();
    for (pid, body) in [
        (1, "First line\n<study> & review"),
        (4, "Private patient four"),
    ] {
        authenticated_request(
            &a,
            &t,
            "POST",
            "/api/notes",
            json!({"patient_id":pid,"body":body}),
        )
        .await;
    }
    let (status,_)=authenticated_request(&a,&t,"POST","/api/ledger",json!({"patient_id":1,"kind":"adjustment","amount_cents":-950,"description":"Private family member name"})).await;
    assert_eq!(status, 201);
    let mut v = scope();
    v["sections"] = json!(["clinical", "account", "originals"]);
    v["document_ids"] = json!([id]);
    let permit = authorization(&a, &t, &v).await;
    let approved = call(&a, &t, "approve", permit.clone(), 201).await;
    assert_eq!(approved, call(&a, &t, "approve", permit, 200).await);
    let close = format!("{}/close", approved["id"]);
    let receipt = json!({"patient_id":1,"status":"delivered","method":"in_person","note":"Handed to recipient","revision":1});
    call(&a, &t, &close, receipt.clone(), 409).await;
    let path = format!("{}/archive", approved["id"]);
    let bytes = download(&a, &t, &format!("/api/copies/{path}")).await;
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(archive.len(), 3);
    let mut original = vec![];
    archive
        .by_name(&format!("originals/record-{id}.pdf"))
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();
    assert_eq!(original, raw);
    let mut html = String::new();
    archive
        .by_name("record.html")
        .unwrap()
        .read_to_string(&mut html)
        .unwrap();
    assert!(html.contains("First line\n&lt;study&gt; &amp; review"));
    assert!(html.contains("−$9.50"));
    let record: Value = serde_json::from_reader(archive.by_name("record.json").unwrap()).unwrap();
    assert_eq!(record["patient"]["name"], "Alex Rivera");
    assert_eq!(
        record["counts"],
        json!({"originals":1,"clinical":2,"account":1})
    );
    for forbidden in [
        "Private patient four",
        "Jamie Chen",
        "Private family member name",
        "medical_alerts",
        "penicillin",
        "guarantor_id",
        "Demo specialist",
        "request_id",
        "fee_cents",
        "content_base64",
    ] {
        assert!(!record.to_string().contains(forbidden), "{forbidden}");
        assert!(!html.contains(forbidden), "{forbidden}");
    }
    assert_eq!(
        call(&a, &t, &close, receipt.clone(), 200).await["status"],
        "delivered"
    );
    call(&a, &t, &close, receipt, 409).await;
    call(&a, &t, &path, Value::Null, 409).await;
}
#[tokio::test]
async fn copies_recheck_patient_selection_and_stale_records_before_release() {
    let (a, t, _) = demo_with_admin().await;
    let mut request = authorization(&a, &t, &scope()).await;
    let original = request.clone();
    request["selection"]["recipient"] = json!("Someone else");
    call(&a, &t, "approve", request, 409).await;
    let mut invalid = original.clone();
    invalid["confirmed"] = json!(false);
    call(&a, &t, "approve", invalid, 422).await;
    authenticated_request(
        &a,
        &t,
        "POST",
        "/api/notes",
        json!({"patient_id":1,"body":"Fresh update"}),
    )
    .await;
    call(&a, &t, "approve", original, 409).await;
    let permit = authorization(&a, &t, &scope()).await;
    let row = call(&a, &t, "approve", permit, 201).await;
    authenticated_request(
        &a,
        &t,
        "POST",
        "/api/notes",
        json!({"patient_id":1,"body":"Another update"}),
    )
    .await;
    let path = format!("{}/archive", row["id"]);
    call(&a, &t, &path, Value::Null, 409).await;
    let close = format!("{}/close", row["id"]);
    let mut data =
        json!({"patient_id":4,"revision":1,"status":"cancelled","note":"Needs an update"});
    let (status, _) = authenticated_request(
        &a,
        &t,
        "POST",
        &format!("/api/copies/{close}"),
        data.clone(),
    )
    .await;
    assert!(status.is_client_error());
    data["patient_id"] = json!(1);
    call(&a, &t, &close, data, 200).await;
}
#[tokio::test]
async fn copies_enforce_admin_scope_omissions_dates_and_private_state() {
    let (a, t, _) = demo_with_admin().await;
    let (_,other)=authenticated_request(&a,&t,"POST","/api/documents",json!({"patient_id":4,"name":"Other.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(b"%PDF-1.4\nOther")})).await;
    for patch in [
        json!({"exclude":[6]}),
        json!({"sections":["originals"],"document_ids":[other["id"]]}),
        json!({"sections":["account","account"]}),
        json!({"from":"2026-08-02","to":"2026-08-01"}),
        json!({"sections":["staff"]}),
        json!({"sections":["visits"],"to":"2020-01-01"}),
    ] {
        let mut v = scope();
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        call(&a, &t, "preview", v, 422).await;
    }
    let mut v = scope();
    v["exclude"] = json!([3]);
    let preview = call(&a, &t, "preview", v.clone(), 200).await;
    assert_eq!(preview["preview"]["counts"]["clinical"], 0);
    assert_eq!(preview["preview"]["counts"]["visits"], 1);
    let authorized = authorization(&a, &t, &v).await;
    let permit = call(&a, &t, "approve", authorized, 201).await;
    for role in ["clinician", "read_only", "billing", "receptionist"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, "preview", v.clone(), 403).await;
        call(
            &a,
            &user,
            &format!("{}/archive", permit["id"]),
            Value::Null,
            403,
        )
        .await;
        let (_, view) = authenticated_request(&a, &user, "GET", "/api/state", Value::Null).await;
        assert!(view.get("patient_copies").is_none_or(|x| x == &json!([])));
        assert!(!view.to_string().contains("Demo specialist"));
    }
}
