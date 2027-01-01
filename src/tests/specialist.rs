use super::consult_packet::{DELIVERY, change, key, plan, release};
use super::consults::start;
use super::ortho::call;
use super::sharing::add;
use super::*;
pub(super) const ISSUE: &str = "/api/consults/issue";
pub(super) const ENTER: &str = "/api/specialist/enter";
pub(super) const ACT: &str = "/api/specialist/action";
pub(super) const REVOKE: &str = "/api/consults/revoke";
pub(super) fn issue(packet: &Value) -> Value {
    let mut v = key(packet);
    v["recipient"] = packet["letter"]["recipient"].clone();
    v["confirm"] = json!(true);
    v
}
pub(super) async fn session(a: &Router, t: &str, packet: &Value) -> (Value, String, Value) {
    let pass = call(a, t, ISSUE, issue(packet), 200).await;
    let input = json!({"pass":pass["pass"],"recipient":packet["letter"]["recipient"]});
    let (s, p) = request(a, "POST", ENTER, input.clone()).await;
    assert_eq!(s, 200, "{p}");
    assert_eq!(request(a, "POST", ENTER, input).await.0, 401);
    (
        pass,
        p["token"].as_str().unwrap().to_string(),
        p["view"].clone(),
    )
}
pub(super) async fn get_packet(a: &Router, t: &str) -> Value {
    let r = start(a, t, "outgoing").await;
    let f = add(a, t, 1, true).await;
    release(a, t, &plan(&r, json!([f]))).await
}
async fn retrieve(a: &Router, t: &str) -> axum::response::Response {
    a.clone()
        .oneshot(
            Request::post(ACT)
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"action":"open_file","index":0}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap()
}
#[tokio::test]
async fn specialist_release_contains_only_one_letter_and_indexes_and_requires_review_for_receipt() {
    let (a, t, _) = demo_with_admin().await;
    let packet = get_packet(&a, &t).await;
    let (pass, u, view) = session(&a, &t, &packet).await;
    assert_eq!(view["letter"], packet["letter"]);
    for key in [
        "patient_id",
        "referral_id",
        "document_id",
        "phone",
        "digest",
        "Internal acquisition",
        "Private chart",
        "Private approval log",
        "staff_id",
        "ledger",
    ] {
        assert!(!view.to_string().contains(key), "extra {key}");
    }
    call(&a, &t, ISSUE, issue(&packet), 409).await;
    call(&a, &u, "/api/state", Value::Null, 401).await;
    call(&a, &t, ACT, json!({"action":"refresh"}), 401).await;
    for input in [
        json!({"action":"read_messages"}),
        json!({"action":"open_file","index":1}),
        json!({"action":"open_file","index":0,"patient_id":1}),
        json!({"action":"refresh","packet_id":1}),
    ] {
        call(&a, &u, ACT, input, 422).await;
    }
    let ack = json!({"action":"acknowledge","confirm":true});
    call(&a, &u, ACT, ack.clone(), 409).await;
    let file = retrieve(&a, &u).await;
    assert_eq!(file.status(), 200);
    assert_eq!(file.headers()[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(file.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        &file.into_body().collect().await.unwrap().to_bytes()[..],
        b"%PDF-1.5 \nsample pdf"
    );
    for _ in 0..2 {
        assert_eq!(
            call(&a, &u, ACT, ack.clone(), 200).await["acknowledged"],
            true
        );
    }
    let s = super::implants::state(&a, &t).await;
    assert_eq!(s["consult_packet_history"].as_array().unwrap().len(), 1);
    assert_eq!(
        s["consult_packet_history"][0]["recorded_by"]["role"],
        "specialist"
    );
    assert!(!s.to_string().contains(&u) && !s.to_string().contains(pass["pass"].as_str().unwrap()));
    call(&a, &u, ACT, json!({"action":"exit"}), 200).await;
    assert_eq!(retrieve(&a, &u).await.status(), 401);
}
#[tokio::test]
async fn specialist_ends_with_packet_withdrawal_pass_revocation_or_staff_deactivation() {
    let (a, t, db) = demo_with_admin().await;
    let packet = get_packet(&a, &t).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let (pass, u, _) = session(&a, &clinician, &packet).await;
    let mut end =
        json!({"patient_id":1,"packet_id":packet["id"],"reference":"unknown","confirm":true});
    call(&a, &t, REVOKE, end.clone(), 409).await;
    end["reference"] = pass["reference"].clone();
    call(&a, &t, REVOKE, end, 200).await;
    assert_eq!(retrieve(&a, &u).await.status(), 401);
    let (_, u, _) = session(&a, &clinician, &packet).await;
    db.lock()
        .unwrap()
        .execute("UPDATE staff SET active=0 WHERE role='clinician'", [])
        .unwrap();
    assert_eq!(retrieve(&a, &u).await.status(), 401);
    call(
        &a,
        &t,
        DELIVERY,
        change(&packet, &Value::Null, "withdrawn"),
        200,
    )
    .await;
    assert!(
        super::implants::state(&a, &t).await["specialist_access"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    call(&a, &t, ISSUE, issue(&packet), 409).await;
}
#[tokio::test]
async fn specialist_requires_the_intended_recipient_and_does_not_restore_a_pass_or_reuse_expired_secrets()
 {
    let (a, t, db) = demo_with_admin().await;
    let packet = get_packet(&a, &t).await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["portal"])).await;
    call(&a, &limited, ISSUE, issue(&packet), 403).await;
    for role in ["read_only", "billing", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, ISSUE, issue(&packet), 403).await;
        call(&a, &u, REVOKE, issue(&packet), 403).await;
    }
    let pass = call(&a, &t, ISSUE, issue(&packet), 200).await;
    assert_eq!(
        request(
            &a,
            "POST",
            ENTER,
            json!({"recipient":"Other office","pass":pass["pass"]})
        )
        .await
        .0,
        401
    );
    {
        let c = db.lock().unwrap();
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM main.sqlite_master WHERE name='specialist_access'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
        let stored: String = c
            .query_row("SELECT digest FROM temp.specialist_access", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_ne!(stored, pass["pass"]);
        c.execute("UPDATE temp.specialist_access SET expires=0", [])
            .unwrap();
    }
    assert_eq!(
        request(
            &a,
            "POST",
            ENTER,
            json!({"recipient":"Dr. Pine","pass":pass["pass"]})
        )
        .await
        .0,
        401
    );
}
