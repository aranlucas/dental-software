use super::consult_services::order;
use super::consults::{API, start};
use super::ortho::{call, date_at};
use super::sharing::add;
use super::*;

pub(super) const PREVIEW: &str = "/api/consults/preview";
pub(super) const PREPARE: &str = "/api/consults/prepare";
pub(super) const CHECK: &str = "/api/consults/check";
pub(super) const DELIVERY: &str = "/api/consults/delivery";
pub(super) fn plan(r: &Value, files: Value) -> Value {
    json!({"patient_id":1,"referral_id":r["id"],"revision":1,"include_phone":false,"subject":"Specialist review","message":"See & review <script>test</script>","sender":"Dr. Example","callback":"Office 555-0182","through":date_at(3),"service_ids":[],"files":files})
}
pub(super) fn approval(plan: &Value, p: &Value) -> Value {
    json!({"plan":plan,"digest":p["digest"],"authority":"Private approval log","originals_checked":true,"recipient":p["letter"]["recipient"],"confirm":true,"request_id":format!("packet-approve-{:08}",plan["referral_id"])})
}
pub(super) fn key(r: &Value) -> Value {
    json!({"patient_id":1,"packet_id":r["id"],"digest":r["digest"]})
}
pub(super) async fn release(a: &Router, t: &str, q: &Value) -> Value {
    let v = call(a, t, PREVIEW, q.clone(), 200).await;
    call(a, t, PREPARE, approval(q, &v), 200).await
}
#[tokio::test]
async fn consult_packet_only_delivers_the_approved_view_and_named_originals() {
    use std::io::{Cursor, Read};
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let file = add(&a, &t, 1, true).await;
    let request = call(&a, &t, API, order(&r, 1), 200).await;
    let mut q = plan(&r, json!([file]));
    q["revision"] = json!(2);
    q["service_ids"] = json!([request["id"]]);
    let saved = release(&a, &t, &q).await;
    assert_eq!(saved, release(&a, &t, &q).await);
    let input = key(&saved);
    let reply = a
        .clone()
        .oneshot(
            Request::post("/api/consults/archive")
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .body(Body::from(input.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()["content-type"], "application/zip");
    assert_eq!(reply.headers()["cache-control"], "no-store");
    let bytes = reply.into_body().collect().await.unwrap().to_bytes();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(zip.len(), 3);
    let data: Value = serde_json::from_reader(zip.by_name("letter.json").unwrap()).unwrap();
    assert_eq!(data, saved["letter"]);
    assert_eq!(data["services"][0]["code"], "DEMO-EXAM");
    let mut html = String::new();
    zip.by_name("letter.html")
        .unwrap()
        .read_to_string(&mut html)
        .unwrap();
    assert!(html.contains("&lt;script&gt;test&lt;/script&gt;"));
    assert!(!html.contains("<script>"));
    for term in [
        "Internal acquisition",
        "Insurance treatment note",
        "Signed clinical note",
        "Review existing notes",
        "patient_id",
        "document_id",
        "referral_id",
        "Private approval log",
        "202-555-0110",
        "manager_id",
        "fee_cents",
    ] {
        assert!(
            !html.contains(term) && !data.to_string().contains(term),
            "extra {term}"
        );
    }
    let mut bytes = vec![];
    zip.by_name("files/attachment-01.pdf")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, b"%PDF-1.5 \nsample pdf");
    let id = file["document_id"].as_i64().unwrap();
    assert_eq!(
        authenticated_request(
            &a,
            &t,
            "PUT",
            &format!("/api/documents/{id}/metadata"),
            json!({"revision":1,"note":"Reclassified"})
        )
        .await
        .0,
        200
    );
    call(&a, &t, CHECK, input.clone(), 409).await;
    call(&a, &t, "/api/consults/archive", input, 409).await;
}

#[tokio::test]
async fn consult_packet_permissions_review_and_file_scope_hold_through_release() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let file = add(&a, &t, 1, true).await;
    let q = plan(&r, json!([file]));
    let other = add(&a, &t, 4, false).await;
    for files in [
        json!([file, file]),
        json!([other]),
        json!([{"document_id":file["document_id"],"revision":1,"title":"Name","payload":"injected"}]),
    ] {
        call(&a, &t, PREVIEW, plan(&r, files), 422).await;
    }
    for role in ["read_only", "billing", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        for path in [PREVIEW, PREPARE, CHECK, DELIVERY, "/api/consults/archive"] {
            call(&a, &u, path, q.clone(), 403).await;
        }
    }
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    call(&a, &limited, PREVIEW, q.clone(), 403).await;
    let second = json!({"username":"second","display_name":"Second clinician","role":"clinician","password":"Fictional-staff-only-33!"});
    call(&a, &t, "/api/staff", second.clone(), 201).await;
    let (status, login) = request(&a, "POST", "/api/auth/login", second).await;
    assert_eq!(status, StatusCode::OK);
    let doc = login["token"].as_str().unwrap().to_owned();
    let p = call(&a, &doc, PREVIEW, q.clone(), 200).await;
    let mut input = approval(&q, &p);
    call(&a, &t, PREPARE, input.clone(), 409).await;
    input["plan"]["include_phone"] = json!(true);
    call(&a, &doc, PREPARE, input, 409).await;
    for (k, val, n) in [
        ("recipient", json!("Different provider"), 409),
        ("confirm", json!(false), 422),
        ("originals_checked", json!(false), 422),
    ] {
        let mut v = approval(&q, &p);
        v[k] = val;
        call(&a, &doc, PREPARE, v, n).await;
    }
    let saved = call(&a, &doc, PREPARE, approval(&q, &p), 200).await;
    call(&a, &limited, CHECK, key(&saved), 403).await;
    call(&a, &doc, CHECK, key(&saved), 200).await;
    super::consults::progress(&a, &doc, &r, 1, "contacted", 200).await;
    call(&a, &doc, CHECK, key(&saved), 409).await;
}
pub(super) fn change(packet: &Value, last: &Value, state: &str) -> Value {
    json!({"patient_id":1,"packet_id":packet["id"],"last_id":last["id"],"method":"hand","status":state,"note":"Test handling","confirm":true,"request_id":format!("packet-event-{state}-{}",packet["id"])})
}
#[tokio::test]
async fn consult_packet_log_checks_stale_events_and_preserves_a_withdrawn_handoff() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "incoming").await;
    let packet = release(&a, &t, &plan(&r, json!([]))).await;
    let first = change(&packet, &Value::Null, "delivered");
    call(
        &a,
        &t,
        DELIVERY,
        change(&packet, &Value::Null, "received"),
        409,
    )
    .await;
    let delivery = call(&a, &t, DELIVERY, first.clone(), 200).await;
    assert_eq!(delivery, call(&a, &t, DELIVERY, first, 200).await);
    call(
        &a,
        &t,
        DELIVERY,
        change(&packet, &Value::Null, "withdrawn"),
        409,
    )
    .await;
    let receipt = call(
        &a,
        &t,
        DELIVERY,
        change(&packet, &delivery, "received"),
        200,
    )
    .await;
    call(
        &a,
        &t,
        DELIVERY,
        change(&packet, &receipt, "withdrawn"),
        200,
    )
    .await;
    call(&a, &t, CHECK, key(&packet), 409).await;
    let s = super::implants::state(&a, &t).await;
    assert_eq!(s["consult_packet_history"].as_array().unwrap().len(), 3);
    assert_eq!(s["consult_packets"][0], packet);
}

#[tokio::test]
async fn consult_packet_rechecks_the_directory_even_after_a_frozen_referral() {
    use super::sources::{DIR, doctor, referral};
    let (a, t, _) = demo_with_admin().await;
    let doctor1 = call(&a, &t, DIR, doctor(), 200).await;
    let r = call(&a, &t, "/api/care/referrals", referral(&doctor1), 201).await;
    let mut q = plan(&r, json!([]));
    q["include_phone"] = json!(true);
    let packet = release(&a, &t, &q).await;
    assert_eq!(packet["letter"]["patient"]["phone"], "202-555-0110");
    let mut d = doctor();
    d["request_id"] = json!("directory-changed-after-approval");
    d["last_id"] = doctor1["id"].clone();
    d["reason"] = json!("Revised contact");
    d["details"]["name"] = json!("Dr. Revised");
    call(&a, &t, DIR, d, 200).await;
    call(&a, &t, CHECK, key(&packet), 409).await;
    let fresh = call(&a, &t, PREVIEW, q, 200).await;
    assert_eq!(fresh["letter"]["recipient"], "Dr. Revised");
    assert_eq!(packet["letter"]["recipient"], "Dr. Sample");
}
