use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const BOARD: &str = "/api/duplicates/board";
pub(super) const COMPARE: &str = "/api/duplicates/compare";
pub(super) const REVIEW: &str = "/api/duplicates/review";

pub(super) async fn add(a: &Router, t: &str) -> i64 {
    let p=call(a,t,"/api/patients",json!({"name":"Alex Rivera","dob":"1990-04-12","phone":"+1 (202) 555-0110","email":"Example@invalid.example","medical_alerts":"Hidden flag","notes":"Sensitive text"}),201).await;
    p["id"].as_i64().unwrap()
}
pub(super) async fn compare(a: &Router, t: &str, id: i64) -> Value {
    call(a, t, COMPARE, json!({"left":1,"right":id}), 200).await
}
pub(super) fn decision(c: &Value, action: &str, token: &str) -> Value {
    json!({"left":c["left"]["id"],"right":c["right"]["id"],"digest":c["digest"],"action":action,
  "keep_id":if action=="same"{json!(1)}else{Value::Null},"reason":"Example verification result","request_id":token,"confirm":true})
}
#[tokio::test]
async fn duplicate_queue_ranks_identity_evidence_and_does_not_conflate_shared_family_numbers() {
    let (a, t, _) = demo_with_admin().await;
    let id = add(&a, &t).await;
    let other=call(&a,&t,"/api/patients",json!({"name":"Kyle Rivera","dob":"2010-04-01","mobile_phone":"202 555.0110","guarantor_id":1}),201).await;
    let b = call(&a, &t, BOARD, json!({"patient_id":1}), 200).await;
    assert_eq!(b["total"], 2);
    let rows = &b["items"];
    assert_eq!(rows[0]["right"]["id"], id);
    assert_eq!(rows[0]["rank"], 0);
    assert_eq!(rows[1]["rank"], 3);
    assert_eq!(
        rows[1]["reasons"],
        json!(["different_birthdate", "shared_phone", "family"])
    );
    let id2 = other["id"].as_i64().unwrap();
    let c = compare(&a, &t, id2).await;
    call(
        &a,
        &t,
        REVIEW,
        decision(&c, "same", "wrong-birthdate-pair-001"),
        409,
    )
    .await;
    let v = decision(&c, "different", "different-family-members");
    call(&a, &t, REVIEW, v, 201).await;
    assert_eq!(
        call(
            &a,
            &t,
            BOARD,
            json!({"patient_id":1,"evidence":"conflict"}),
            200
        )
        .await["total"],
        0
    );
    let result = call(
        &a,
        &t,
        BOARD,
        json!({"patient_id":1,"evidence":"contact","filter":"different"}),
        200,
    )
    .await;
    assert_eq!(result["items"][0]["right"]["id"], id2);
    assert_eq!(
        call(
            &a,
            &t,
            BOARD,
            json!({"q":"Example@INVALID.example","evidence":"exact"}),
            200
        )
        .await["total"],
        1
    );
    assert_eq!(
        call(
            &a,
            &t,
            BOARD,
            json!({"q":"202-555-0110","filter":"all"}),
            200
        )
        .await["total"],
        3
    );
    call(&a, &t, COMPARE, json!({"left":1,"right":1}), 422).await;
    call(&a, &t, BOARD, json!({"filter":"all","offset":-1}), 422).await;
}
#[tokio::test]
async fn duplicate_reviews_are_private_checked_idempotent_and_stale_after_a_profile_change() {
    let (a, t, _) = demo_with_admin().await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let id = add(&a, &t).await;
    let c = compare(&a, &front, id).await;
    for term in [
        "medical_alerts",
        "Sensitive text",
        "Hidden flag",
        "procedure",
        "claim",
        "address_history",
    ] {
        assert!(!c.to_string().contains(term));
    }
    let before = state(&a, &t).await;
    let v = decision(&c, "same", "record-identity-resolution");
    let r = call(&a, &front, REVIEW, v.clone(), 201).await;
    assert_eq!(r["keep_id"], 1);
    assert_eq!(call(&a, &front, REVIEW, v.clone(), 200).await, r);
    call(&a, &t, REVIEW, v, 409).await;
    call(
        &a,
        &t,
        REVIEW,
        decision(&c, "different", "second-decision-required"),
        409,
    )
    .await;
    let other = compare(&a, &t, id).await;
    assert_eq!(other["status"], "same");
    let after = state(&a, &t).await;
    assert_eq!(before["patients"], after["patients"]);
    assert!(after.get("patient_match_reviews").is_none());
    for role in ["billing", "clinician", "read_only"] {
        let token = demo_staff(&a, &t, role).await;
        call(&a, &token, BOARD, json!({}), 403).await;
        call(&a, &token, COMPARE, json!({"left":1,"right":id}), 403).await;
        call(
            &a,
            &token,
            REVIEW,
            decision(&other, "reopen", "forbidden-review-1001"),
            403,
        )
        .await;
    }
    let (status, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/patients/{id}"),
        json!({"name":"Different Person","phone":"2025550199","email":""}),
    )
    .await;
    assert_eq!(status, 200);
    call(
        &a,
        &t,
        REVIEW,
        decision(&other, "reopen", "outdated-profile-review"),
        409,
    )
    .await;
    let b = call(
        &a,
        &front,
        BOARD,
        json!({"filter":"changed","patient_id":id}),
        200,
    )
    .await;
    assert_eq!(b["total"], 1);
    assert_eq!(b["items"][0]["rank"], 4);
    let new = compare(&a, &front, id).await;
    assert_eq!(new["status"], "changed");
    let answer = call(
        &a,
        &front,
        REVIEW,
        decision(&new, "reopen", "reopen-review-after-change"),
        201,
    )
    .await;
    assert_eq!(answer["previous_id"], r["id"]);
    assert_eq!(
        compare(&a, &t, id).await["history"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
#[tokio::test]
async fn duplicate_recheck_dates_are_explicit_and_permissions_override_write_access() {
    let (a, t, _) = demo_with_admin().await;
    let front = super::permissions::setup(&a, &t, "receptionist", json!(["patient"])).await;
    let id = add(&a, &t).await;
    let c = compare(&a, &front, id).await;
    let mut d = decision(&c, "later", "schedule-pair-review");
    d["due"] = date_at(-1);
    call(&a, &t, REVIEW, d.clone(), 422).await;
    d["due"] = date_at(1);
    call(&a, &front, REVIEW, d.clone(), 403).await;
    call(&a, &t, REVIEW, d, 201).await;
    let q = json!({"patient_id":id});
    assert_eq!(call(&a, &t, BOARD, q.clone(), 200).await["total"], 0);
    let mut now = decision(&compare(&a, &t, id).await, "later", "move-review-to-today");
    now["due"] = date_at(0);
    call(&a, &t, REVIEW, now, 201).await;
    let pending = call(&a, &t, BOARD, q, 200).await;
    assert_eq!(pending["counts"]["due"], 1);
    assert_eq!(pending["items"][0]["status"], "later");
}
