use super::benefits::{RECORD, balance, draft, plan, submit, usage};
use super::cycles::{SAVE, line, prefs, ready, row};
use super::family_statements::{CHECK, PREVIEW, form, issue, items};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) async fn opt_in(a: &Router, t: &str, p: i64) -> Value {
    let r = row(a, t, p).await;
    let mut q = prefs(&r);
    q["settings"]["estimate_pending"] = json!(true);
    q["settings"]["defer_future"] = json!(true);
    call(a, t, SAVE, q, 200).await;
    row(a, t, p).await
}
async fn reserve(a: &Router, t: &str, e: &Value, r: &Value, n: i64) {
    let b = balance(a, t, e).await;
    let mut q = usage(&b, n, 0);
    q["claim_id"] = r["id"].clone();
    q["request_id"] = json!(format!("reserve-claim-test-{n}"));
    call(a, t, RECORD, q, 200).await;
}
#[tokio::test]
async fn portions_charge_only_current_installments_and_keep_future_principal_out_of_amount_due() {
    let (a, t, _) = demo_with_admin().await;
    let _ = super::manager::plan(&a, &t, 1, 15000).await;
    line(&a, &t, 1, 2000).await;
    assert_eq!(ready(&a, &t, 1).await["status"], "review");
    let r = opt_in(&a, &t, 1).await;
    assert_eq!(r["status"], "ready", "{r}");
    assert_eq!(r["net_due_cents"], 17000);
    assert_eq!(r["request_cents"], 9500);
    assert_eq!(r["installments_due_cents"], 7500);
    let copies = issue(&a, &t, &form()).await;
    let snap = &copies[0]["snapshot"];
    assert_eq!(snap["net_due_cents"], 9500);
    assert_eq!(snap["open_balance_cents"], 17000);
    assert_eq!(snap["people"][0]["future_cents"], 7500);
    assert!(!snap.to_string().contains("Private chart details"));
    assert_eq!(
        state(&a, &t).await["family_statement_runs"][0]["total_cents"],
        9500
    );
}
#[tokio::test]
async fn portions_use_only_reviewed_submitted_estimates_and_recheck_before_printing() {
    let (a, t, _) = demo_with_admin().await;
    let (_, e) = plan(&a, &t).await;
    let c = draft(&a, &t, &e).await;
    let r = opt_in(&a, &t, 1).await;
    assert_eq!(r["status"], "review");
    submit(&a, &t, &c).await;
    assert_eq!(row(&a, &t, 1).await["status"], "review");
    reserve(&a, &t, &e, &c, 5200).await;
    let r = row(&a, &t, 1).await;
    assert_eq!(r["status"], "ready", "{r}");
    assert_eq!(r["pending_cents"], 5200);
    let docs = issue(&a, &t, &form()).await;
    assert_eq!(docs[0]["snapshot"]["net_due_cents"], 3300);
    call(&a, &t, CHECK, items(&docs), 200).await;
    reserve(&a, &t, &e, &c, 4200).await;
    call(&a, &t, CHECK, items(&docs), 409).await;
    assert_eq!(state(&a, &t).await["family_statements"], docs);
}
#[tokio::test]
async fn portions_never_count_the_same_charge_as_both_deferred_and_pending() {
    let (a, t, _) = demo_with_admin().await;
    let (_, e) = plan(&a, &t).await;
    let c = draft(&a, &t, &e).await;
    submit(&a, &t, &c).await;
    reserve(&a, &t, &e, &c, 3400).await;
    let id = state(&a, &t).await["ledger"][0]["id"].clone();
    call(&a,&t,"/api/payment-plans/create",json!({"patient_id":1,"title":"Demo overlap","charge_ids":[id],"frequency":"monthly","first_due_date":date_at(0),"installment_count":2}),201).await;
    let r = opt_in(&a, &t, 1).await;
    assert_eq!(r["status"], "review");
    assert!(r["issues"].to_string().contains("more than one"));
    call(&a, &t, PREVIEW, form(), 409).await;
}
#[tokio::test]
async fn portions_defer_fully_scheduled_balances_and_require_credit_allocation() {
    let (a, t, _) = demo_with_admin().await;
    let charge = line(&a, &t, 1, 11000).await;
    call(&a,&t,"/api/payment-plans/create",json!({"patient_id":1,"title":"Future","charge_ids":[charge["id"]],"frequency":"monthly","first_due_date":date_at(8),"installment_count":2}),201).await;
    let r = opt_in(&a, &t, 1).await;
    assert_eq!(r["status"], "later");
    assert_eq!(r["request_cents"], 0);
    line(&a, &t, 1, 1800).await;
    assert_eq!(row(&a, &t, 1).await["request_cents"], 1800);
    line(&a, &t, 1, -200).await;
    let r = row(&a, &t, 1).await;
    assert!(r["request_cents"].is_null());
    assert!(r["issues"].to_string().contains("credits"));
}
