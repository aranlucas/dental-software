use super::implants::state;
use super::labwork::{catalog, place};
use super::ortho::{call, date_at};
use super::*;
pub(super) const TRACK: &str = "/api/labwork/track";
pub(super) async fn fixture(a: &Router, t: &str) -> Value {
    let s = catalog(a, t).await;
    let slip = place(a, t, &s).await;
    case(a, t, &slip).await
}
pub(super) async fn case(a: &Router, t: &str, row: &Value) -> Value {
    state(a, t).await["lab_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == row["case_id"] || r["id"] == row["id"])
        .unwrap()
        .clone()
}
pub(super) fn payload(c: &Value, op: &str) -> Value {
    let mut input = json!({"case_id":c["id"],"patient_id":c["patient_id"],"slip_id":c["slip_id"],"revision":c["revision"],
      "day":date_at(0),"operation":op,"request_id":format!("lab-tracking-{}-{op}-{}",c["id"],c["revision"]),
      "confirm":true,"note":"Recorded locally"});
    let extra = match op {
        "dispatch" | "return" => {
            json!({"carrier":"Local courier","tracking":"PP-101","shipping_cents":1050,"due_date":date_at(7)})
        }
        "receive" => json!({"location":"Sample shelf","reference":"Delivery example"}),
        "approve" | "hold" => json!({"receipt_id":c["receipt_id"],"location":"Room 2"}),
        "deliver" => json!({"review_id":c["review_id"],"appointment_id":c["appointment_id"]}),
        "assign" => json!({"check_on":date_at(1),"assignee_id":1}),
        "call" => json!({"contact":"Example lab","check_on":date_at(3),"due_date":date_at(2)}),
        "visit" => json!({"appointment_id":2}),
        "correct" => json!({"target_id":c["tracking_id"]}),
        _ => json!({}),
    };
    input
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    if op == "return" {
        input["return_kind"] = json!("remake");
    }
    input
}
pub(super) async fn track(a: &Router, t: &str, c: &Value, op: &str) -> Value {
    call(a, t, TRACK, payload(c, op), 200).await;
    case(a, t, c).await
}
#[tokio::test]
async fn lab_tracking_tracks_shipments_holds_returns_and_new_receipts_require_separate_review() {
    let (a, t, _) = demo_with_admin().await;
    let staff = demo_staff(&a, &t, "clinician").await;
    let initial = fixture(&a, &t).await;
    call(&a, &staff, TRACK, payload(&initial, "receive"), 409).await;
    let sent = track(&a, &staff, &initial, "dispatch").await;
    let received = track(&a, &staff, &sent, "receive").await;
    call(&a, &staff, TRACK, payload(&received, "deliver"), 409).await;
    let held = track(&a, &staff, &received, "hold").await;
    assert_eq!(held["quality"], "hold");
    let approved = track(&a, &staff, &held, "approve").await;
    let returned = track(&a, &staff, &approved, "return").await;
    assert_eq!(returned["quality"], Value::Null);
    assert_eq!(returned["cycle"], 2);
    assert_eq!(returned["return_kind"], "remake");
    let second = track(&a, &staff, &returned, "receive").await;
    let mut first_receipt = payload(&second, "approve");
    first_receipt["receipt_id"] = approved["receipt_id"].clone();
    call(&a, &staff, TRACK, first_receipt, 409).await;
    let checked = track(&a, &staff, &second, "approve").await;
    let mut old_review = payload(&checked, "deliver");
    old_review["review_id"] = approved["review_id"].clone();
    call(&a, &staff, TRACK, old_review, 409).await;
    let delivered = track(&a, &staff, &checked, "deliver").await;
    assert_eq!(delivered["status"], "delivered");
    assert_eq!(delivered["delivery_day"], date_at(0));
    call(&a, &staff, TRACK, payload(&delivered, "cancel"), 409).await;
    let records = state(&a, &staff).await;
    assert_eq!(records["lab_tracking"].as_array().unwrap().len(), 8);
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn lab_tracking_correction_leaves_prior_entry_preserves_receipt_and_allows_resuming() {
    let (a, t, _) = demo_with_admin().await;
    let initial = fixture(&a, &t).await;
    let mut c = initial;
    for op in ["dispatch", "receive", "approve", "deliver"] {
        c = track(&a, &t, &c, op).await;
    }
    let old_rev = c["revision"].clone();
    let q = payload(&c, "correct");
    let fix = call(&a, &t, TRACK, q.clone(), 200).await;
    assert_eq!(call(&a, &t, TRACK, q, 200).await, fix);
    let now = case(&a, &t, &c).await;
    assert_eq!(now["status"], "received");
    assert_eq!(now["quality"], "approved");
    assert_eq!(now["review_id"], c["review_id"]);
    assert_eq!(now["revision"], old_rev.as_i64().unwrap() + 1);
    assert!(now["delivery_day"].is_null());
    call(&a, &t, TRACK, payload(&now, "correct"), 409).await;
    let held = track(&a, &t, &now, "hold").await;
    let mut wrong = payload(&held, "correct");
    wrong["target_id"] = c["tracking_id"].clone();
    call(&a, &t, TRACK, wrong, 409).await;
    let mut cancel = payload(&held, "cancel");
    cancel["day"] = date_at(-1);
    call(&a, &t, TRACK, cancel, 422).await;
    let records = state(&a, &t).await;
    assert_eq!(records["lab_tracking"][3]["id"], fix["target_id"]);
    assert_eq!(records["lab_tracking"][3]["after"]["status"], "delivered");
}
#[tokio::test]
async fn lab_tracking_requires_recent_calendar_links_active_owners_and_correct_patient() {
    let (a, t, _) = demo_with_admin().await;
    let c = fixture(&a, &t).await;
    let mut q = payload(&c, "assign");
    q["assignee_id"] = json!(888);
    call(&a, &t, TRACK, q, 422).await;
    let c = track(&a, &t, &c, "assign").await;
    assert_eq!(c["assignee"]["name"], "Admin");
    let mut q = payload(&c, "visit");
    q["appointment_id"] = json!(5);
    call(&a, &t, TRACK, q, 422).await;
    let c = track(&a, &t, &c, "visit").await;
    let c = track(&a, &t, &c, "call").await;
    assert_eq!(c["appointment_id"], 2);
    assert_eq!(c["due_date"], date_at(2));
    assert_eq!(c["check_on"], date_at(3));
    let mut q = payload(&c, "dispatch");
    q["day"] = date_at(1);
    call(&a, &t, TRACK, q, 422).await;
    let mut c = c;
    for op in ["dispatch", "receive", "approve"] {
        let mut v = payload(&c, op);
        v["day"] = date_at(-2);
        call(&a, &t, TRACK, v, 200).await;
        c = case(&a, &t, &c).await;
    }
    let mut wrong = payload(&c, "deliver");
    wrong["day"] = date_at(-1);
    call(&a, &t, TRACK, wrong, 409).await;
    let delivered = track(&a, &t, &c, "deliver").await;
    assert_eq!(delivered["appointment_id"], 2);
}
#[tokio::test]
async fn lab_tracking_restricts_roles_and_retries_and_rolls_back_if_projection_fails() {
    let (a, t, db) = demo_with_admin().await;
    let c = fixture(&a, &t).await;
    let q = payload(&c, "dispatch");
    for role in ["billing", "receptionist", "read_only"] {
        let other = demo_staff(&a, &t, role).await;
        call(&a, &other, TRACK, q.clone(), 403).await;
    }
    let other = super::permissions::setup(&a, &t, "clinician", json!(["lab"])).await;
    call(&a, &other, TRACK, q.clone(), 403).await;
    let mut wrong = q.clone();
    wrong["patient_id"] = json!(4);
    call(&a, &t, TRACK, wrong, 422).await;
    let mut wrong = q.clone();
    wrong["slip_id"] = json!(0);
    call(&a, &t, TRACK, wrong, 409).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER abort_tracking BEFORE UPDATE ON records WHEN OLD.kind='lab_cases' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, TRACK, q.clone(), 500).await;
    assert_eq!(case(&a, &t, &c).await, c);
    assert_eq!(state(&a, &t).await["lab_tracking"], json!([]));
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER abort_tracking;")
        .unwrap();
    let saved = call(&a, &t, TRACK, q.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, TRACK, q.clone(), 200).await);
    let mut changed = q.clone();
    changed["tracking"] = json!("Other");
    call(&a, &t, TRACK, changed, 409).await;
    call(&a, &t, TRACK, payload(&c, "call"), 409).await;
}
