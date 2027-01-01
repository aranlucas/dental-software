use super::implants::{entry, lot, register, state};
use super::ortho::{call, date_at};
use super::*;

const PREVIEW: &str = "/api/notices/preview";
const OPEN: &str = "/api/notices/open";
const VIEW: &str = "/api/notices/view";
const REVIEW: &str = "/api/notices/review";
const STATUS: &str = "/api/notices/status";
fn draft() -> Value {
    json!({"issuer":"Demo supplier","reference":"A61","received":date_at(-1),"details":"Notice entered from sample letter",
        "batches":["lot-001"],"manufacturer":"Example devices","serials":[],"owner_id":1,"due_date":date_at(3)})
}
async fn from_stock(a: &Router, t: &str) -> Value {
    let mut input = draft();
    input["item_id"] = state(a, t).await["supply_items"][0]["id"].clone();
    input
}
async fn prepare(a: &Router, t: &str, input: Value) -> Value {
    let r = call(a, t, PREVIEW, input.clone(), 200).await;
    json!({"request_id":format!("notice-open-{}-test",input["reference"]),"notice":input,"digest":r["trace"]["digest"],"confirm":true})
}
async fn view(a: &Router, t: &str) -> Value {
    call(a, t, VIEW, Value::Null, 200).await[0].clone()
}
fn resolved(n: &Value, pid: i64) -> Value {
    json!({"patient_id":pid,"notice_id":n["id"],"digest":n["trace"]["digest"],"revision":n["revision"],
        "outcome":"resolved","note":"Reviewed fictional materials","owner_id":1,"confirm":true,"request_id":format!("resolution-for-match-{pid}-{}",n["trace"]["digest"].as_str().unwrap())})
}
fn status(n: &Value, to: &str) -> Value {
    json!({"notice_id":n["id"],"digest":n["trace"]["digest"],"revision":n["revision"],
        "status":to,"note":"Demo action completed","confirm":true,"request_id":format!("notice-status-{to}-{}",n["revision"])})
}
async fn release(a: &Router, t: &str, lot: &Value, expected: u16) {
    let h = state(a, t).await["supply_holds"][0]["id"].clone();
    call(a,t,"/api/supplies/holds",json!({"request_id":"release-held-lot-001","last_id":h,"lot_id":lot["lot_id"],"held":false,"reason":"Office review"}),expected).await;
}
#[tokio::test]
async fn notices_trace_one_chart_across_linked_issues_and_devices_hold_across_locations_and_preserve_after_close()
 {
    let (a, t, _) = demo_with_admin().await;
    let stock = lot(&a, &t).await;
    let mut q = entry();
    q["device"]["stock"] = stock.clone();
    register(&a, &t, q).await;
    let input = from_stock(&a, &t).await;
    let stale = prepare(&a, &t, input.clone()).await;
    let transfer=call(&a,&t,"/api/supplies/move",json!({"request_id":"transfer-device-notice-1","lot_id":stock["lot_id"],"quantity":1,"revision":2,"location":"Room 5","kind":"transfer","note":"Restock example"}),201).await;
    call(&a, &t, OPEN, stale, 409).await;
    assert_eq!(state(&a, &t).await["supply_holds"], json!([]));
    let submission = prepare(&a, &t, input.clone()).await;
    let saved = call(&a, &t, OPEN, submission.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, OPEN, submission, 200).await);
    call(&a, &t, PREVIEW, input, 409).await;
    let n = view(&a, &t).await;
    let trace = &n["trace"];
    assert_eq!(trace["lots"].as_array().unwrap().len(), 2);
    assert_eq!(trace["units"], 2);
    assert_eq!(trace["issued"], 1);
    assert_eq!(trace["devices"], 1);
    assert_eq!(trace["pending"], 1);
    assert_eq!(trace["groups"][0]["evidence"].as_array().unwrap().len(), 2);
    call(&a,&t,"/api/supplies/use",json!({"request_id":"blocked-in-second-room","lot_id":transfer["destination_lot_id"],"quantity":1,"revision":1,"patient_id":4}),409).await;
    call(&a, &t, STATUS, status(&n, "closed"), 409).await;
    release(&a, &t, &stock, 409).await;
    let submitted = resolved(&n, 1);
    let r = call(&a, &t, REVIEW, submitted.clone(), 200).await;
    assert_eq!(r, call(&a, &t, REVIEW, submitted, 200).await);
    call(&a, &t, STATUS, status(&n, "closed"), 409).await;
    let close = status(&view(&a, &t).await, "closed");
    call(&a, &t, STATUS, close.clone(), 200).await;
    call(&a, &t, STATUS, close, 200).await;
    assert_eq!(view(&a, &t).await["trace"]["holds"][0]["held"], true);
    release(&a, &t, &stock, 201).await;
    let mut reopen = status(&view(&a, &t).await, "open");
    reopen["owner_id"] = json!(1);
    reopen["due_date"] = date_at(7);
    call(&a, &t, STATUS, reopen, 200).await;
    assert_eq!(view(&a, &t).await["trace"]["holds"][0]["held"], true);
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn notices_new_matches_reopen_a_chart_review_and_superseded_devices_remain_in_history() {
    let (a, t, _) = demo_with_admin().await;
    let mut q = entry();
    q["device"]["source"] = json!("outside");
    let first = register(&a, &t, q.clone()).await;
    let mut input = draft();
    input["serials"] = json!(["sj-01", "SJ-02"]);
    input["batches"] = json!([]);
    call(&a, &t, OPEN, prepare(&a, &t, input).await, 200).await;
    let n = view(&a, &t).await;
    assert_eq!(n["trace"]["devices"], 1);
    call(&a, &t, REVIEW, resolved(&n, 4), 422).await;
    call(&a, &t, REVIEW, resolved(&n, 1), 200).await;
    let n = view(&a, &t).await;
    assert_eq!(n["trace"]["pending"], 0);
    q["device"]["serial"] = json!("SJ-02");
    q["device"]["tooth"] = json!("14");
    q["request_id"] = json!("additional-device-001");
    register(&a, &t, q).await;
    call(&a, &t, STATUS, status(&n, "closed"), 409).await;
    let n = view(&a, &t).await;
    assert_eq!(n["trace"]["pending"], 1);
    assert_eq!(n["trace"]["groups"][0]["status"], "changed");
    let v = json!({"patient_id":1,"device_id":first["device_id"],"action":"register","supersedes_id":first["id"],"revision":1,"void":true,"reason":"Entry in error","confirm":true,"request_id":"void-device-post-notice"});
    register(&a, &t, v).await;
    let n = view(&a, &t).await;
    assert_eq!(n["trace"]["devices"], 1);
    assert_eq!(n["at_open"][0]["evidence"][0]["serial"], "SJ-01");
    assert_eq!(n["trace"]["groups"][0]["status"], "changed");
}
#[tokio::test]
async fn notices_unassigned_issues_separate_from_patients_and_multiple_active_notices_block_release()
 {
    let (a, t, _) = demo_with_admin().await;
    let stock = lot(&a, &t).await;
    call(&a,&t,"/api/supplies/use",json!({"lot_id":stock["lot_id"],"quantity":2,"revision":1,"request_id":"unassigned-use-notice-1"}),201).await;
    let mut q = from_stock(&a, &t).await;
    call(&a, &t, OPEN, prepare(&a, &t, q.clone()).await, 200).await;
    q["reference"] = json!("A62");
    call(&a, &t, OPEN, prepare(&a, &t, q).await, 200).await;
    let n = view(&a, &t).await;
    assert_eq!(n["trace"]["groups"][0]["patient_id"], 0);
    assert_eq!(n["trace"]["issued"], 2);
    let mut r = resolved(&n, 0);
    r["outcome"] = json!("callback");
    r["due_date"] = date_at(3);
    call(&a, &t, REVIEW, r, 422).await;
    call(&a, &t, REVIEW, resolved(&n, 0), 200).await;
    call(&a, &t, STATUS, status(&view(&a, &t).await, "closed"), 200).await;
    assert_eq!(
        state(&a, &t).await["supply_holds"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    release(&a, &t, &stock, 409).await;
}
#[tokio::test]
async fn notices_patient_review_is_role_limited_signed_and_protected_from_stale_follow_up() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let mut q = entry();
    q["device"]["batch"] = json!("LOT-001");
    register(&a, &t, q).await;
    call(
        &a,
        &clinician,
        OPEN,
        prepare(&a, &clinician, draft()).await,
        200,
    )
    .await;
    let n = view(&a, &clinician).await;
    let mut update = resolved(&n, 1);
    update["outcome"] = json!("callback");
    call(&a, &clinician, REVIEW, update.clone(), 422).await;
    update["due_date"] = date_at(2);
    call(&a, &clinician, REVIEW, update.clone(), 200).await;
    call(&a, &t, REVIEW, update, 409).await;
    let changed = view(&a, &t).await;
    assert_eq!(changed["trace"]["groups"][0]["status"], "callback");
    call(&a, &clinician, STATUS, status(&n, "closed"), 403).await;
    call(&a, &t, REVIEW, resolved(&n, 1), 409).await;
    for role in ["receptionist", "billing", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, REVIEW, resolved(&changed, 1), 403).await;
        if role == "read_only" {
            assert_eq!(view(&a, &staff).await["id"], n["id"]);
        } else {
            call(&a, &staff, VIEW, Value::Null, 403).await;
            let s = state(&a, &staff).await;
            assert!(!s.to_string().contains("Notice entered from sample letter"));
            assert!(!s.to_string().contains("Reviewed fictional materials"));
        }
    }
}
#[tokio::test]
async fn notices_hold_future_lots_even_before_receipt_and_roll_back_on_failure() {
    let (a, t, db) = demo_with_admin().await;
    lot(&a, &t).await;
    let mut q = from_stock(&a, &t).await;
    q["batches"] = json!(["LOT-002", "lot-002"]);
    call(&a, &t, PREVIEW, q.clone(), 422).await;
    q["batches"] = json!(["LOT-002", "Lot-003"]);
    let input = prepare(&a, &t, q.clone()).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER hold_failure BEFORE INSERT ON records WHEN NEW.kind='supply_holds' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, OPEN, input.clone(), 500).await;
    assert_eq!(state(&a, &t).await["product_notices"], json!([]));
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER hold_failure;")
        .unwrap();
    call(&a, &t, OPEN, input, 200).await;
    let opened=call(&a,&t,"/api/supplies/opening",json!({"request_id":"stock-after-notice-0002","batch":"lot-003","item_id":q["item_id"],"unit_cents":8100,"quantity":2,"expiry":"2099-12-31","location":"Room 2","note":"After opening"}),201).await;
    assert_eq!(view(&a, &t).await["trace"]["units"], 2);
    call(&a,&t,"/api/supplies/use",json!({"request_id":"block-on-new-receipt","lot_id":opened["lot_id"],"quantity":1,"revision":1,"patient_id":4}),409).await;
}
