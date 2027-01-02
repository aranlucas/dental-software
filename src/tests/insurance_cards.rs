use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open as issue;
use super::*;
const BOARD: &str = "/api/insurance-cards/board";
const SIGN: &str = "/api/insurance-cards/sign";
const OPEN: &str = "/api/insurance-cards/open";
const EXAMPLE: &[u8] = b"%PDF-1.7\nFictional Insurance only\n%%EOF\n";
async fn card(a: &Router, t: &str, pid: i64, category: &str, bytes: &[u8]) -> Value {
    let doc=call(a,t,"/api/documents",json!({"patient_id":pid,"name":"Internal-only title","category":category,"note":"Clinical reviewer only","media_type":"application/pdf","content_base64":STANDARD.encode(bytes)}),201).await;
    json!({"document_id":doc["id"],"revision":doc["revision"]})
}
async fn setup(a: &Router, t: &str) -> (Value, Value) {
    let p = call(
        a,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Card test","plan_name":"Sample plan"}),
        201,
    )
    .await;
    call(a,t,"/api/enrollments",json!({"patient_id":1,"plan_id":p["id"],"subscriber_name":"Alex Rivera","subscriber_id":"S-9401","effective_date":"2021-01-01"}),201).await;
    let doc = card(a, t, 1, "Insurance", EXAMPLE).await;
    let r = call(a, t, BOARD, json!({"patient_id":1}), 200).await;
    (r["targets"][0].clone(), doc)
}
fn request(target: &Value, doc: &Value) -> Value {
    json!({"action":"release","scope":target["scope"],"patient_id":1,"target_id":target["id"],"target_stamp":target["stamp"],"previous_id":target["latest_id"],"front":doc,"through":date_at(14),"confirm":true,"reviewed":true,"request_id":"example-authorize-card-0001"})
}
fn view(r: &Value) -> Value {
    json!({"scope":r["scope"],"patient_id":r["patient_id"],"target_id":r["target_id"],"release_id":r["id"],"side":"front"})
}
fn withdraw(r: &Value) -> Value {
    json!({"action":"withdraw","scope":r["scope"],"patient_id":1,"target_id":r["target_id"],"target_stamp":r["target_stamp"],"previous_id":r["id"],"reason":"replaced","request_id":"withdraw-example-insurance-card","confirm":true})
}
async fn read(a: &Router, t: &str, v: Value) -> Vec<u8> {
    let response = a
        .clone()
        .oneshot(
            Request::post(OPEN)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::from(v.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.headers()["content-security-policy"], "sandbox");
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}
#[tokio::test]
async fn insurance_cards_only_release_named_originals_and_withdraw_without_changing_the_chart() {
    let (a, t, db) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    let (target, doc) = setup(&a, &t).await;
    let back = b"%PDF-1.7\nFictional back of card\n%%EOF";
    let other = card(&a, &t, 1, "Insurance", back).await;
    let mut draft = request(&target, &doc);
    draft["back"] = other;
    call(&a, &billing, SIGN, draft.clone(), 403).await;
    let item = call(&a, &t, SIGN, draft.clone(), 200).await;
    assert_eq!(call(&a, &t, SIGN, draft, 200).await, item);
    let office = call(&a, &billing, BOARD, json!({"patient_id":1}), 200).await;
    assert_eq!(office["targets"][0]["status"], "active");
    assert_eq!(office["targets"][0]["files"].as_array().unwrap().len(), 2);
    for word in [
        "Internal-only title",
        "Clinical reviewer only",
        "digest",
        "document_id",
        "history",
        "recorded_by",
        "suggested",
    ] {
        assert!(!office.to_string().contains(word), "{word}");
    }
    assert_eq!(
        state(&a, &billing).await["insurance_card_releases"],
        json!([])
    );
    for role in ["read_only", "clinician", "receptionist"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, BOARD, json!({"patient_id":1}), 403).await;
        call(&a, &u, OPEN, view(&item), 403).await;
    }
    let mut v = view(&item);
    assert_eq!(read(&a, &billing, v.clone()).await, EXAMPLE);
    v["side"] = json!("back");
    assert_eq!(read(&a, &billing, v.clone()).await, back);
    let count:i64=db.lock().unwrap().query_row("SELECT count(*) FROM audit WHERE entity='insurance_card_releases' AND action IN ('open_card_front','open_card_back')",[],|r|r.get(0)).unwrap();
    assert_eq!(count, 2);
    v["patient_id"] = json!(4);
    call(&a, &billing, OPEN, v, 409).await;
    let event = call(&a, &t, SIGN, withdraw(&item), 200).await;
    assert_eq!(event["previous_id"], item["id"]);
    call(&a, &billing, OPEN, view(&item), 409).await;
    assert_eq!(
        state(&a, &t).await["documents"].as_array().unwrap().len(),
        2
    );
}
#[tokio::test]
async fn insurance_cards_recheck_restricted_groups_revisions_content_and_concurrent_changes() {
    let (a, t, db) = demo_with_admin().await;
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["insurance"])).await;
    let (target, doc) = setup(&a, &t).await;
    let unrelated = card(&a, &t, 1, "Clinical", EXAMPLE).await;
    let wrong = card(&a, &t, 4, "Insurance", EXAMPLE).await;
    for f in [unrelated, wrong] {
        call(&a, &t, SIGN, request(&target, &f), 422).await;
    }
    for (k, v) in [
        ("reviewed", json!(false)),
        ("through", date_at(-1)),
        ("through", date_at(367)),
        ("back", doc.clone()),
    ] {
        let mut d = request(&target, &doc);
        d[k] = v;
        call(&a, &t, SIGN, d, 422).await;
    }
    let mut next = request(&target, &doc);
    let released = call(&a, &t, SIGN, next.clone(), 200).await;
    next["request_id"] = json!("second-administrator-reviewing");
    call(&a, &t, SIGN, next, 409).await;
    call(&a, &blocked, BOARD, json!({"patient_id":1}), 403).await;
    call(&a, &blocked, OPEN, view(&released), 403).await;
    let id = doc["document_id"].as_i64().unwrap();
    let mut damaged = EXAMPLE.to_vec();
    damaged[18] ^= 1;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE files SET content=? WHERE id=?",
            params![damaged, id],
        )
        .unwrap();
    call(&a, &t, OPEN, view(&released), 409).await;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE files SET content=? WHERE id=?",
            params![EXAMPLE, id],
        )
        .unwrap();
    assert_eq!(read(&a, &t, view(&released)).await, EXAMPLE);
    assert_eq!(
        authenticated_request(
            &a,
            &t,
            "PUT",
            &format!("/api/documents/{id}/metadata"),
            json!({"revision":1,"note":"New chart metadata"})
        )
        .await
        .0,
        200
    );
    call(&a, &t, OPEN, view(&released), 409).await;
    let stale = call(&a, &t, BOARD, json!({"patient_id":1}), 200).await;
    assert_eq!(stale["targets"][0]["status"], "changed");
    call(&a, &t, SIGN, withdraw(&released), 200).await;
}
#[tokio::test]
async fn insurance_cards_for_a_submission_stop_at_disposition_and_cannot_be_swapped_for_other_files()
 {
    let (a, t, db) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    let mut grant = super::uploads::pass(1);
    grant["collect_insurance"] = json!(true);
    let (k, _) = issue(&a, &t, grant).await;
    let mut file = super::uploads::file();
    file["kind"] = json!("insurance");
    act(&a, &k, file, 200).await;
    let msg = json!({"action":"coverage_submission","priority":1,"values":{"carrier":"Example","member_id":"SAMPLE-18","relationship":"self"},"front_slot":1,"signer":"Alex Rivera","signer_role":"patient","attest":true,"request_id":"submit-for-viewing-0001"});
    act(&a, &k, msg, 200).await;
    let extra = card(&a, &t, 1, "Insurance", EXAMPLE).await;
    let board = call(&a, &t, BOARD, json!({"patient_id":1}), 200).await;
    let target = &board["targets"][0];
    assert_eq!(target["ready"], false);
    call(&a, &t, SIGN, request(target, &extra), 422).await;
    let upload = state(&a, &t).await["patient_uploads"][0].clone();
    let mut review = super::uploads::review(&upload, true);
    review["document"]["category"] = json!("Insurance");
    let filed = call(&a, &t, super::uploads::REVIEW, review, 200).await;
    let board = call(&a, &t, BOARD, json!({"patient_id":1}), 200).await;
    let target = &board["targets"][0];
    assert_eq!(target["suggested"]["front"], filed["document_id"]);
    assert_eq!(target["ready"], true);
    call(&a, &t, SIGN, request(target, &extra), 422).await;
    let doc = json!({"document_id":filed["document_id"],"revision":1});
    let selection = json!({"patient_id":1,"submission_id":target["id"]});
    let old = call(
        &a,
        &billing,
        "/api/coverage-intake/open",
        selection.clone(),
        200,
    )
    .await;
    let old_draft = json!({"patient_id":1,"submission_id":target["id"],"decision":"decline","stamp":old["stamp"],"reason":"Reviewed the subscriber."});
    let preview = call(
        &a,
        &billing,
        "/api/coverage-intake/preview",
        old_draft.clone(),
        200,
    )
    .await;
    let original = b"%PDF-1.7\nFictional upload\n%%EOF\n";
    let mut damaged = original.to_vec();
    damaged[15] ^= 1;
    let doc_id = doc["document_id"].as_i64().unwrap();
    db.lock()
        .unwrap()
        .execute(
            "UPDATE files SET content=? WHERE id=?",
            params![damaged, doc_id],
        )
        .unwrap();
    call(&a, &t, SIGN, request(target, &doc), 409).await;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE files SET content=? WHERE id=?",
            params![original, doc_id],
        )
        .unwrap();
    let item = call(&a, &t, SIGN, request(target, &doc), 200).await;
    call(&a,&billing,"/api/coverage-intake/save",json!({"draft":old_draft,"stamp":preview["stamp"],"request_id":"decline-previous-preview","confirm":true}),409).await;
    assert_eq!(
        read(&a, &billing, view(&item)).await,
        b"%PDF-1.7\nFictional upload\n%%EOF\n"
    );
    let selection = json!({"patient_id":1,"submission_id":target["id"]});
    let check = call(&a, &billing, "/api/coverage-intake/open", selection, 200).await;
    assert_eq!(check["release"]["status"], "active");
    let draft = json!({"patient_id":1,"submission_id":target["id"],"decision":"decline","stamp":check["stamp"],"reason":"Declined after checking group number."});
    let preview = call(
        &a,
        &billing,
        "/api/coverage-intake/preview",
        draft.clone(),
        200,
    )
    .await;
    call(&a,&billing,"/api/coverage-intake/save",json!({"draft":draft,"stamp":preview["stamp"],"request_id":"decline-example-00001","confirm":true}),200).await;
    call(&a, &billing, OPEN, view(&item), 409).await;
    let board = call(&a, &t, BOARD, json!({"patient_id":1}), 200).await;
    assert_eq!(board["targets"], json!([]));
    assert_eq!(board["history"][0]["id"], item["id"]);
}
#[tokio::test]
async fn insurance_cards_expire_after_the_last_local_day_and_reapproval_does_not_reactivate_a_link()
{
    let (a, t, db) = demo_with_admin().await;
    let (target, doc) = setup(&a, &t).await;
    let mut draft = request(&target, &doc);
    draft["through"] = date_at(0);
    let original = call(&a, &t, SIGN, draft.clone(), 200).await;
    assert_eq!(read(&a, &t, view(&original)).await, EXAMPLE);
    let mut missing = view(&original);
    missing["side"] = json!("back");
    call(&a, &t, OPEN, missing, 409).await;

    // Simulate the day after the release without moving the system clock.
    db.lock()
        .unwrap()
        .execute(
            "UPDATE records SET data=json_set(data,'$.through',?) WHERE id=?",
            params![
                date_at(-1).as_str().unwrap(),
                original["id"].as_i64().unwrap()
            ],
        )
        .unwrap();
    let expired = call(&a, &t, BOARD, json!({"patient_id":1}), 200).await;
    assert_eq!(expired["targets"][0]["status"], "expired");
    assert_eq!(expired["targets"][0]["files"], json!([]));
    call(&a, &t, OPEN, view(&original), 409).await;
    draft["previous_id"] = original["id"].clone();
    draft["through"] = date_at(30);
    draft["request_id"] = json!("new-term-for-reviewer");
    let fresh = call(&a, &t, SIGN, draft, 200).await;
    assert_eq!(read(&a, &t, view(&fresh)).await, EXAMPLE);
    call(&a, &t, OPEN, view(&original), 409).await;
    call(&a, &t, SIGN, withdraw(&original), 409).await;

    let id = target["id"].as_i64().unwrap();
    db.lock()
        .unwrap()
        .execute(
            "UPDATE records SET data=json_set(data,'$.subscriber_id','REVISED') WHERE id=?",
            [id],
        )
        .unwrap();
    call(&a, &t, OPEN, view(&fresh), 409).await;
    let changed = call(&a, &t, BOARD, json!({"patient_id":1}), 200).await;
    assert_eq!(changed["targets"][0]["status"], "changed");
}
