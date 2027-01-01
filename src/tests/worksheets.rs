use super::implants::state;
use super::installments::{SET, change, enroll, row};
use super::manager::plan;
use super::ortho::{call, date_at};
use super::*;
const SHEET: &str = "/api/installments/sheet";
const PREVIEW: &str = "/api/installments/check-sheet";
const APPLY: &str = "/api/installments/apply-sheet";
async fn sheet(a: &Router, t: &str, patients: &[i64]) -> (Value, Vec<Value>) {
    let mut plans = Vec::new();
    for &pid in patients {
        plans.push(plan(a, t, pid, 40000).await);
    }
    let mut items = Vec::new();
    for p in &plans {
        let x = enroll(a, t, p).await;
        items.push(json!({"plan_id":p["id"],"patient_id":p["patient_id"],"digest":x["digest"]}))
    }
    let mut v = call(a, t, SHEET, json!({"items":items}), 200).await;
    assert!(!v.to_string().contains("Rivera"));
    assert!(!v.to_string().contains("AGREEMENT-"));
    for (i, line) in v["lines"].as_array_mut().unwrap().iter_mut().enumerate() {
        assert_eq!(line[3], "card");
        assert_eq!(line[5], "20000");
        line[6] = date_at(0);
        line[7] = json!("paid");
        line[9] = json!(format!("REFERENCE-{i}"));
    }
    (v, plans)
}
fn commit(v: &Value, preview: &Value) -> Value {
    json!({"sheet":v,"digest":preview["digest"],"request_id":"post-batch-sheet-0001","confirm":true})
}
#[tokio::test]
async fn worksheet_mixed_family_results_update_each_receipt_balance_and_replay_the_same_batch() {
    let (a, t, _) = demo_with_admin().await;
    let (mut v, plans) = sheet(&a, &t, &[1, 4, 1]).await;
    v["lines"][1][7] = json!("declined");
    v["lines"][1][8] = json!("insufficient");
    let staff = demo_staff(&a, &t, "billing").await;
    let report = call(&a, &staff, PREVIEW, v.clone(), 200).await;
    assert_eq!(report["errors"], json!([]));
    assert_eq!(report["paid"], 2);
    assert_eq!(report["declined"], 1);
    assert_eq!(report["posted_cents"], 40000);
    assert_eq!(report["reviews"][1]["posted_cents"], 0);
    let input = commit(&v, &report);
    call(&a, &t, APPLY, input.clone(), 409).await;
    let batch = call(&a, &staff, APPLY, input.clone(), 200).await;
    assert_eq!(batch, call(&a, &staff, APPLY, input.clone(), 200).await);
    let s = state(&a, &t).await;
    assert_eq!(s["installment_batches"], json!([batch.clone()]));
    assert_eq!(s["installment_results"].as_array().unwrap().len(), 3);
    assert_eq!(s["ledger"].as_array().unwrap().len(), 5);
    for (i, n) in [80000, 60000].iter().enumerate() {
        assert_eq!(
            s["family_receipts"][i]["review"]["splits"][0]["balance_before_cents"],
            *n
        );
        assert_eq!(
            s["family_receipts"][i]["review"]["splits"][0]["balance_after_cents"],
            *n - 20000
        );
    }
    assert_eq!(batch["result_ids"][1], s["installment_results"][1]["id"]);
    assert!(!batch.to_string().contains("Rivera"));
    assert_eq!(row(&a, &t, &plans[1]).await["state"], "declined");
    let mut replay = input.clone();
    replay["request_id"] = json!("second-request-0000");
    call(&a, &staff, APPLY, replay, 409).await;
    let mut changed = input;
    changed["sheet"]["lines"][1][9] = json!("CHANGED");
    call(&a, &staff, APPLY, changed, 409).await;
}
#[tokio::test]
async fn worksheet_returns_all_bad_rows_safely_and_rejects_changed_cells_reused_plans_and_unknown_columns()
 {
    let (a, t, _) = demo_with_admin().await;
    let (v, _) = sheet(&a, &t, &[1, 4, 7]).await;
    let ok = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let mut broken = v.clone();
    broken["lines"][1][9] = json!("reference-0");
    broken["lines"][2][8] = json!("expired");
    let report = call(&a, &t, PREVIEW, broken.clone(), 200).await;
    assert_eq!(report["errors"][0]["row"], 3);
    assert_eq!(report["errors"][1]["row"], 4);
    assert!(report.get("reviews").is_none());
    assert!(!report.to_string().contains("Alex"));
    call(&a, &t, APPLY, commit(&broken, &ok), 409).await;
    for (i, value) in [
        (0, json!("99999")),
        (1, json!("2")),
        (2, json!("R-missing")),
        (3, json!("eft")),
        (4, date_at(-30)),
        (5, json!("20.00")),
        (6, date_at(1)),
        (7, json!("processed")),
        (8, json!(" ")),
        (9, json!("NOT-1234567890")),
    ] {
        let mut test = v.clone();
        test["lines"][0][i] = value;
        let result = call(&a, &t, PREVIEW, test, 200).await;
        assert_eq!(result["errors"][0]["row"], 2, "{i} {result}");
    }
    let mut duplicate = v.clone();
    duplicate["lines"][1] = v["lines"][0].clone();
    assert_eq!(
        call(&a, &t, PREVIEW, duplicate, 200).await["errors"][0]["row"],
        3
    );
    let mut unknown = v.clone();
    unknown["headers"][3] = json!("bank");
    call(&a, &t, PREVIEW, unknown, 422).await;
    let mut long = v.clone();
    long["lines"] = json!(vec![&v["lines"][0]; 51]);
    call(&a, &t, PREVIEW, long, 422).await;
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 3);
    assert_eq!(s["installment_results"], json!([]));
}
#[tokio::test]
async fn worksheet_stale_decline_and_late_failure_roll_back_money_and_approval() {
    let (a, t, db) = demo_with_admin().await;
    let (mut v, plans) = sheet(&a, &t, &[1, 4]).await;
    v["lines"][1][7] = json!("declined");
    v["lines"][1][8] = json!("expired");
    let input = commit(&v, &call(&a, &t, PREVIEW, v.clone(), 200).await);
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["payments"])).await;
    let limited = commit(&v, &call(&a, &blocked, PREVIEW, v.clone(), 200).await);
    call(&a, &blocked, APPLY, limited, 403).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        for route in [PREVIEW, APPLY, SHEET] {
            call(&a, &u, route, v.clone(), 403).await;
        }
    }
    db.lock().unwrap().execute_batch("CREATE TRIGGER fail_batch BEFORE INSERT ON records WHEN NEW.kind='installment_batches' BEGIN SELECT RAISE(ABORT,'could not finish batch'); END;").unwrap();
    call(&a, &t, APPLY, input.clone(), 500).await;
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_batch")
        .unwrap();
    let r = row(&a, &t, &plans[1]).await;
    call(&a, &t, SET, change(&r, "pause"), 200).await;
    call(&a, &t, APPLY, input, 409).await;
    call(
        &a,
        &t,
        SHEET,
        json!({"items":[{"patient_id":4,"plan_id":r["plan_id"],"digest":r["digest"]}]}),
        409,
    )
    .await;
    let s = state(&a, &t).await;
    for k in [
        "payment_plan_payments",
        "family_receipts",
        "allocations",
        "installment_results",
        "installment_batches",
    ] {
        assert_eq!(s[k], json!([]))
    }
    assert_eq!(s["ledger"].as_array().unwrap().len(), 2);
}
