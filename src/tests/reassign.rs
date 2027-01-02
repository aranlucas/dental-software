use super::households::start;
use super::implants::state;
use super::ortho::call;
use super::*;
const PREVIEW: &str = "/api/households/move/preview";
const APPLY: &str = "/api/households/move";
const HISTORY: &str = "/api/households/history";
fn ids(r: &Value) -> Vec<i64> {
    r["patient_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect()
}
fn turn(f: &Value) -> Value {
    let m = ids(f);
    json!({"source_id":m[1],"member_ids":m,"destination_id":m[2]})
}
fn apply(form: &Value, plan: &Value, key: &str) -> Value {
    json!({"form":form,"digest":plan["digest"],"reason":"Verified new guarantor","request_id":key,"confirm":true})
}
fn payer(s: &Value, id: i64) -> i64 {
    s["patients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .unwrap()["guarantor_id"]
        .as_i64()
        .unwrap_or(id)
}
#[tokio::test]
async fn household_moves_promote_a_member_without_reposting_any_charge_or_payment() {
    let (a, t, _) = demo_with_admin().await;
    let family = start(&a, &t).await;
    let form = turn(&family);
    let m = ids(&family);
    let billing = demo_staff(&a, &t, "billing").await;
    super::income::post(&a, &t, m[0], 4550, "", 0).await;
    super::income::post(&a, &t, m[1], -3000, "", 0).await;
    let p = call(&a, &billing, PREVIEW, form.clone(), 200).await;
    assert_eq!(p["accounts"][0]["before"], 1550);
    assert_eq!(p["accounts"][0]["after"], 0);
    assert_eq!(p["accounts"][1]["after"], 1550);
    let (patient_pass, _) = super::portal_accounts::open(
        &a,
        &t,
        json!({"patient_id":m[2],"form_ids":[],"show_balance":true}),
    )
    .await;
    let (other_pass, _) = super::portal_accounts::open(
        &a,
        &t,
        json!({"patient_id":4,"form_ids":[],"show_balance":false}),
    )
    .await;
    let before = state(&a, &t).await;
    let v = apply(&form, &p, "reviewed-guarantor-switch-01");
    let done = call(&a, &billing, APPLY, v.clone(), 201).await;
    assert_eq!(call(&a, &billing, APPLY, v, 200).await, done);
    let after = state(&a, &t).await;
    assert!(after["household_moves"].is_null());
    super::portal::act(&a, &patient_pass, json!({"action":"refresh"}), 401).await;
    super::portal::act(&a, &other_pass, json!({"action":"refresh"}), 200).await;
    for id in &m {
        assert_eq!(payer(&after, *id), m[2]);
    }
    for kind in ["procedures", "ledger", "allocations", "appointments"] {
        assert_eq!(before[kind], after[kind]);
    }
    let events = call(&a, &t, HISTORY, json!({"patient_id":m[0]}), 200).await;
    assert_eq!(events["moves"][0]["id"], done["id"]);
    assert_eq!(events["moves"][0]["changes"].as_array().unwrap().len(), 3);
    assert!(!events.to_string().contains("Staff memo"));
}
#[tokio::test]
async fn household_moves_split_families_and_require_a_remaining_guarantor() {
    let (a, t, _) = demo_with_admin().await;
    let family = start(&a, &t).await;
    let m = ids(&family);
    let mut form = json!({"source_id":m[1],"member_ids":[m[1]],"destination_id":1});
    call(&a, &t, PREVIEW, form.clone(), 422).await;
    form["replacement_id"] = json!(m[0]);
    call(&a, &t, PREVIEW, form.clone(), 409).await;
    form["replacement_id"] = json!(m[2]);
    let p = call(&a, &t, PREVIEW, form.clone(), 200).await;
    call(
        &a,
        &t,
        APPLY,
        apply(&form, &p, "new-guarantor-remainder"),
        201,
    )
    .await;
    let s = state(&a, &t).await;
    assert_eq!(payer(&s, m[1]), 1);
    assert_eq!(payer(&s, m[2]), m[2]);
    assert_eq!(payer(&s, m[0]), m[2]);
    form["member_ids"] = json!([m[0], m[1]]);
    form["source_id"] = json!(m[2]);
    form["replacement_id"] = Value::Null;
    call(&a, &t, PREVIEW, form, 409).await;
    let form = json!({"source_id":1,"member_ids":[m[1]],"destination_id":m[1]});
    let p = call(&a, &t, PREVIEW, form.clone(), 200).await;
    call(
        &a,
        &t,
        APPLY,
        apply(&form, &p, "independent-family-member"),
        201,
    )
    .await;
    assert_eq!(payer(&state(&a, &t).await, m[1]), m[1]);
}
#[tokio::test]
async fn household_moves_hide_amounts_and_recheck_money_ownership_and_assignments() {
    let (a, t, _) = demo_with_admin().await;
    let family = start(&a, &t).await;
    let m = ids(&family);
    let desk = demo_staff(&a, &t, "receptionist").await;
    let office = demo_staff(&a, &t, "clinician").await;
    let form = json!({"source_id":m[1],"member_ids":[m[0]],"destination_id":1});
    call(&a, &office, PREVIEW, form.clone(), 403).await;
    let p = call(&a, &desk, PREVIEW, form.clone(), 200).await;
    assert_eq!(p["financial"], false);
    let earlier = apply(&form, &p, "household-amount-created");
    super::income::post(&a, &t, m[0], 7899, "", 0).await;
    call(&a, &desk, APPLY, earlier, 409).await;
    let next = call(&a, &desk, PREVIEW, form.clone(), 200).await;
    assert!(
        next["members"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["amount_cents"].is_null() && r["attention"].is_null())
    );
    assert!(
        next["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["before"].is_null() && r["after"].is_null())
    );
    let other = turn(&family);
    let review = call(&a, &t, PREVIEW, other.clone(), 200).await;
    call(
        &a,
        &desk,
        APPLY,
        apply(&form, &next, "household-amount-reviewed"),
        201,
    )
    .await;
    call(
        &a,
        &t,
        APPLY,
        apply(&other, &review, "competing-family-switch"),
        409,
    )
    .await;
    let blocked = super::permissions::setup(&a, &t, "billing", json!(["patient"])).await;
    let form = json!({"source_id":m[1],"member_ids":[m[2]],"destination_id":1});
    let r = call(&a, &blocked, PREVIEW, form.clone(), 200).await;
    call(
        &a,
        &blocked,
        APPLY,
        apply(&form, &r, "restricted-family-switch"),
        403,
    )
    .await;
    assert_eq!(payer(&state(&a, &t).await, m[2]), m[1]);
}
