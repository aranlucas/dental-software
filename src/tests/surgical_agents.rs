use super::implants::state;
use super::ortho::call;
use super::surgery_time::{SIGN, at, begin, request, retract};
use super::*;
pub(super) const SAVE: &str = "/api/surgery/administration";
pub(super) fn administration(e: &Value, n: i64, t: &str, amount: &str) -> Value {
    let mut v = request(e, n, "administration", t);
    v["agent"] = json!({"category":"medication","name":"Compound F","formulation":"Fictional preparation A","unit":"mg","amount":amount,"provider":"Dr. Demo","route":"Example route","site":"Left","lot":"Demo lot"});
    v
}
pub(super) fn gas(e: &Value, n: i64, t: &str) -> Value {
    let mut v = administration(e, n, t, "25.0");
    v["agent"]["category"] = json!("gas");
    v["agent"]["unit"] = json!("%");
    v["agent"]["name"] = json!("Gas F");
    v
}
pub(super) fn end(e: &Value, n: i64, r: &Value, t: &str) -> Value {
    json!({"patient_id":1,"case_id":e["case_id"],"identity":e["identity"],"action":"stop","evaluation_id":e["id"],"revision":n,"supersedes_id":r["id"],
 "confirm":true,"request_id":format!("stop-recorded-gas-{n}"),"until":at(t)})
}
#[tokio::test]
async fn surgery_agents_total_compatible_decimal_quantities_and_recompute_after_corrections() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    let q = administration(&e, 2, "09:05", "0.1000");
    let r = call(&a, &t, SAVE, q.clone(), 200).await;
    assert_eq!(r, call(&a, &t, SAVE, q, 200).await);
    assert_eq!(r["agent"]["amount"], "0.1000");
    let mut v = administration(&e, 3, "09:06", "0.2");
    v["repeat_id"] = r["id"].clone();
    let r2 = call(&a, &t, SAVE, v, 200).await;
    let mut other = administration(&e, 4, "09:07", "3.000001");
    other["agent"]["unit"] = json!("mL");
    call(&a, &t, SAVE, other, 200).await;
    let mut separate = administration(&e, 5, "09:09", "2");
    separate["agent"]["formulation"] = json!("Fictional preparation B");
    call(&a, &t, SAVE, separate, 200).await;
    let s = state(&a, &t).await;
    let groups = s["surgery_cases"][0]["timing"]["agents"]["amounts"]
        .as_array()
        .unwrap();
    assert_eq!(groups.len(), 3);
    assert!(
        groups
            .iter()
            .any(|g| g["count"] == 2 && g["total"] == "0.3" && g["unit"] == "mg")
    );
    assert!(
        groups
            .iter()
            .any(|g| g["count"] == 1 && g["total"] == "3.000001" && g["unit"] == "mL")
    );
    let mut edit = administration(&e, 6, "09:06", "0.66");
    edit["supersedes_id"] = r2["id"].clone();
    edit["reason"] = json!("Reviewed original note");
    let last = call(&a, &t, SAVE, edit, 200).await;
    assert!(
        state(&a, &t).await["surgery_cases"][0]["timing"]["agents"]["amounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["total"] == "0.76")
    );
    call(&a, &t, SIGN, retract(&e, 7, &last), 200).await;
    let s = state(&a, &t).await;
    assert!(
        s["surgery_cases"][0]["timing"]["agents"]["amounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["total"] == "0.1")
    );
    assert_eq!(s["surgery_events"][2], r);
    assert_eq!(s["surgery_events"][3], r2);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn surgery_agents_gas_intervals_have_reviewed_stops_no_overlap_and_no_quantity_total() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    let start = call(&a, &t, SAVE, gas(&e, 2, "09:04"), 200).await;
    call(&a, &t, SAVE, gas(&e, 3, "09:15"), 409).await;
    call(&a, &t, SAVE, end(&e, 3, &start, "09:04"), 422).await;
    let ended = call(&a, &t, SAVE, end(&e, 3, &start, "09:20"), 200).await;
    assert_eq!(ended["minutes"], 16);
    assert_eq!(ended["agent"], start["agent"]);
    assert_eq!(ended["supersedes_id"], start["id"]);
    call(&a, &t, SAVE, end(&e, 4, &ended, "09:25"), 409).await;
    let mut next = gas(&e, 4, "09:17");
    next["agent"]["name"] = json!("GAS F");
    call(&a, &t, SAVE, next.clone(), 409).await;
    next["at"] = at("09:20");
    call(&a, &t, SAVE, next, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["surgery_cases"][0]["timing"]["agents"]["open_gases"], 1);
    assert_eq!(
        s["surgery_cases"][0]["timing"]["agents"]["amounts"],
        json!([])
    );
    assert_eq!(s["surgery_events"][2], start);
}
#[tokio::test]
async fn surgery_agents_check_amounts_units_duplicate_records_stock_and_repeat_sources() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    for amount in [
        "0.000000",
        "1e2",
        "-1",
        "2.",
        "1.0000001",
        "0",
        "-0",
        "+7",
        "1,3",
        "1 000",
        ".5",
        "0000001",
    ] {
        call(&a, &t, SAVE, administration(&e, 2, "09:10", amount), 422).await;
    }
    for (field, raw) in [
        ("unit", "MG"),
        ("unit", "%"),
        ("formulation", ""),
        ("provider", ""),
        ("expiry", "2024-13-10"),
    ] {
        let mut q = administration(&e, 2, "09:10", "1");
        q["agent"][field] = json!(raw);
        call(&a, &t, SAVE, q, 422).await;
    }
    let mut high = gas(&e, 2, "09:04");
    high["agent"]["amount"] = json!("100.01");
    call(&a, &t, SAVE, high, 422).await;
    let mut wrong = administration(&e, 2, "09:10", "1");
    wrong["use_id"] = json!(2);
    call(&a, &t, SAVE, wrong, 404).await;
    let first = call(&a, &t, SAVE, administration(&e, 2, "09:10", "1"), 200).await;
    call(&a, &t, SAVE, administration(&e, 3, "09:10", "2"), 409).await;
    let mut repeat = administration(&e, 3, "09:09", "3");
    repeat["repeat_id"] = first["id"].clone();
    call(&a, &t, SAVE, repeat.clone(), 422).await;
    repeat["at"] = at("09:12");
    repeat["agent"]["route"] = json!("Other route");
    call(&a, &t, SAVE, repeat, 422).await;
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(
        &a,
        &restricted,
        SAVE,
        administration(&e, 3, "09:15", "1"),
        403,
    )
    .await;
    assert_eq!(
        state(&a, &t).await["surgery_events"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}
#[tokio::test]
async fn surgery_agents_link_only_matching_previous_material_use_and_never_issue_stock() {
    let (a, t, _) = demo_with_admin().await;
    let e = begin(&a, &t).await;
    let lot = super::implants::lot(&a, &t).await;
    let used=call(&a,&t,"/api/supplies/use",json!({"lot_id":lot["lot_id"],"patient_id":1,"appointment_id":2,"quantity":1,"revision":1,"request_id":"existing-lot-surgery-1"}),201).await;
    let before = state(&a, &t).await;
    let mut q = administration(&e, 2, "09:05", "1.25");
    q["use_id"] = used["id"].clone();
    call(&a, &t, SAVE, q.clone(), 409).await;
    q["agent"]["lot"] = json!("LOT-001");
    let r = call(&a, &t, SAVE, q, 200).await;
    assert_eq!(r["stock"]["batch"], "LOT-001");
    assert!(!r["stock"].to_string().contains("cents"));
    call(&a, &t, SIGN, retract(&e, 3, &r), 200).await;
    let s = state(&a, &t).await;
    for k in [
        "supply_moves",
        "supply_lots",
        "appointments",
        "procedures",
        "ledger",
    ] {
        assert_eq!(s[k], before[k]);
    }
}
