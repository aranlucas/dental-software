use super::implants::state;
use super::lab_tracking::{TRACK, fixture, payload, track};
use super::ortho::{call, date_at};
use super::*;
const PREVIEW: &str = "/api/supplies/lab-preview";
const MATCH: &str = "/api/supplies/lab-invoice";
pub(super) async fn receipt(a: &Router, t: &str) -> Value {
    let mut c = fixture(a, t).await;
    for op in ["dispatch", "receive"] {
        c = track(a, t, &c, op).await;
    }
    c
}
pub(super) fn invoice(c: &Value) -> Value {
    json!({"laboratory_id":c["laboratory_id"],"reference":"Fictional 1002","day":date_at(0),"due":date_at(10),"charges_cents":200,
      "total_cents":21000,"lines":[{"receipt_id":c["receipt_id"],"billed_cents":20800}]})
}
pub(super) async fn verify(a: &Router, t: &str, v: &Value) -> Value {
    let preview = call(a, t, PREVIEW, v.clone(), 200).await;
    json!({"input":v,"digest":preview["digest"],"confirm":true,"request_id":"receipt-invoice-match-0001"})
}
pub(super) fn payment(kind: &str, rev: i64, cents: i64) -> Value {
    json!({"request_id":format!("lab-match-{kind}-000{rev}"),"revision":rev,"kind":kind,"day":date_at(0),
        "reference":format!("Practice {kind} {rev}"),"amount_cents":cents,"bank":if kind=="payment"{json!("1000")}else{Value::Null},
        "note":"Fictional entry","confirm":true})
}
#[tokio::test]
async fn lab_bills_match_the_case_once_pay_reverse_void_and_release_receipt_without_patient_charges()
 {
    let (a, t, _) = demo_with_admin().await;
    let c = receipt(&a, &t).await;
    let billed = invoice(&c);
    let q = verify(&a, &t, &billed).await;
    let saved = call(&a, &t, MATCH, q.clone(), 201).await;
    assert_eq!(call(&a, &t, MATCH, q.clone(), 200).await, saved);
    assert_eq!(saved["lab_items"][0]["case_id"], c["id"]);
    assert_eq!(saved["category"], "laboratory");
    call(&a, &t, TRACK, payload(&c, "correct"), 409).await;
    let mut other = billed;
    other["reference"] = json!("Another lab invoice");
    call(&a, &t, PREVIEW, other.clone(), 409).await;
    let endpoint = format!("/api/supplies/invoices/{}/settle", saved["id"]);
    let mut invalid = payment("payment", 1, 400);
    invalid["bank"] = json!("5400");
    call(&a, &t, &endpoint, invalid, 422).await;
    let paid = call(&a, &t, &endpoint, payment("payment", 1, 15000), 201).await;
    call(&a, &t, &endpoint, payment("void", 2, 21000), 409).await;
    let mut reverse = payment("reverse", 2, 15000);
    reverse["payment_id"] = paid["id"].clone();
    call(&a, &t, &endpoint, reverse, 201).await;
    call(&a, &t, &endpoint, payment("void", 3, 21000), 201).await;
    let s = state(&a, &t).await;
    let j = &s["journal_entries"];
    assert_eq!(j.as_array().unwrap().len(), 4);
    assert_eq!(j[0]["lines"][0]["account"], "5400");
    assert_eq!(j[0]["lines"][0]["amount_cents"], 21000);
    assert_eq!(j[3]["lines"][1]["account"], "5400");
    assert_eq!(j[3]["lines"][1]["amount_cents"], -21000);
    assert_eq!(s["ledger"], json!([]));
    call(&a, &t, PREVIEW, other.clone(), 200).await;
    track(&a, &t, &c, "correct").await;
    call(&a, &t, PREVIEW, other, 409).await;
}
#[tokio::test]
async fn lab_bills_repricing_exceptions_case_changes_and_duplicate_lines_are_rechecked() {
    let (a, t, _) = demo_with_admin().await;
    let c = receipt(&a, &t).await;
    let mut v = invoice(&c);
    v["total_cents"] = json!(18900);
    call(&a, &t, PREVIEW, v.clone(), 409).await;
    v["lines"][0]["billed_cents"] = json!(18700);
    call(&a, &t, PREVIEW, v.clone(), 422).await;
    v["lines"][0]["reason"] = json!("Fictional discount");
    let q = verify(&a, &t, &v).await;
    let mut moved = q.clone();
    moved["input"]["note"] = json!("Alteration");
    call(&a, &t, MATCH, moved, 409).await;
    let copy = v["lines"][0].clone();
    v["lines"].as_array_mut().unwrap().push(copy);
    call(&a, &t, PREVIEW, v.clone(), 409).await;
    track(&a, &t, &c, "approve").await;
    call(&a, &t, MATCH, q.clone(), 409).await;
    let saved = call(&a, &t, MATCH, verify(&a, &t, &q["input"]).await, 201).await;
    assert_eq!(saved["difference_cents"], -2100);
    let mut wrong = invoice(&c);
    wrong["lines"][0]["receipt_id"] = c["shipment_id"].clone();
    wrong["reference"] = json!("Another");
    call(&a, &t, PREVIEW, wrong, 422).await;
}
#[tokio::test]
async fn lab_bills_preserve_no_charge_returns_and_distinct_cycles_without_duplicate_expense() {
    let (a, t, _) = demo_with_admin().await;
    let original = receipt(&a, &t).await;
    let sent = track(&a, &t, &original, "return").await;
    let c = track(&a, &t, &sent, "receive").await;
    let mut v = invoice(&c);
    v["lines"][0]["billed_cents"] = json!(0);
    v["total_cents"] = json!(0);
    v["charges_cents"] = json!(0);
    let q = verify(&a, &t, &v).await;
    let saved = call(&a, &t, MATCH, q, 201).await;
    assert_eq!(saved["status"], "no_charge");
    let endpoint = format!("/api/supplies/invoices/{}/settle", saved["id"]);
    call(&a, &t, &endpoint, payment("void", 1, 0), 201).await;
    assert_eq!(state(&a, &t).await["journal_entries"], json!([]));
    v["reference"] = json!("Combined bill");
    v["total_cents"] = json!(20800);
    v["lines"]
        .as_array_mut()
        .unwrap()
        .push(invoice(&original)["lines"][0].clone());
    let mut req = verify(&a, &t, &v).await;
    req["request_id"] = json!("different-lab-bill-0005");
    let saved = call(&a, &t, MATCH, req, 201).await;
    assert_eq!(saved["estimated_cents"], 20800);
    assert_eq!(saved["lab_items"][0]["cycle"], 2);
    assert_eq!(saved["lab_items"][1]["cycle"], 1);
}
#[tokio::test]
async fn lab_bills_limit_financial_projection_and_roll_back_failed_posting() {
    let (a, t, db) = demo_with_admin().await;
    let c = receipt(&a, &t).await;
    let draft = invoice(&c);
    let q = verify(&a, &t, &draft).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_lab_post BEFORE INSERT ON records WHEN NEW.kind='journal_entries' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, MATCH, q.clone(), 500).await;
    assert_eq!(state(&a, &t).await["supply_invoices"], json!([]));
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_lab_post;")
        .unwrap();
    call(&a, &t, MATCH, q.clone(), 201).await;
    for role in ["clinician", "receptionist", "read_only", "billing"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, PREVIEW, draft.clone(), 403).await;
        call(&a, &staff, MATCH, q.clone(), 403).await;
        let s = state(&a, &staff).await;
        if role == "billing" {
            let bill = &s["supply_invoices"][0];
            assert_eq!(bill["total_cents"], 21000);
            assert!(!bill.to_string().contains("Alex Rivera"));
            assert!(!bill.to_string().contains("Demo ceramic"));
            assert!(!bill.to_string().contains("Delivery example"));
            assert!(s.get("lab_tracking").is_none() || s["lab_tracking"] == json!([]));
        }
    }
}
