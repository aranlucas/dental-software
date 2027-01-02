use super::implants::state;
use super::ortho::{call, date_at};
use super::site_stock::{REPORT, SHELF, assignment, open, setup};
use super::*;

const PLAN: &str = "/api/supplies/counts";
const ACT: &str = "/api/supplies/counts/step";
const OWNERS: &str = "/api/supplies/counts/owners";

async fn plan(a: &Router, t: &str) -> Value {
    let b = call(a, t, REPORT, json!({}), 200).await;
    json!({"location":"East shelf","assignment_id":b["locations"][0]["last"],"category":"PPE","due":date_at(3),"instructions":"Check boxes before lunch","interval_days":30,"request_id":"demo-shelf-count-start","confirm":true})
}
fn change(r: &Value, rev: i64, how: &str) -> Value {
    json!({"id":r["id"],"revision":rev,"action":how,"reason":"Confirmed with counter","confirm":true,"request_id":format!("count-step-{how}-{rev}-fixture")})
}
async fn post(a: &Router, t: &str, v: Value) -> Value {
    let o = call(a, t, ACT, v.clone(), 201).await;
    assert_eq!(call(a, t, ACT, v, 200).await, o);
    o
}
fn counter(r: &Value, rev: i64, how: &str, m: &Value, observed: i64) -> Value {
    let mut v = change(r, rev, how);
    v["observations"] = json!([{"lot_id":m["lot_id"],"quantity":observed}]);
    v
}
fn approval(r: &Value, rev: i64, review: &Value) -> Value {
    let mut v = change(r, rev, "approve");
    v["submission_id"] = review["id"].clone();
    v
}
#[tokio::test]
async fn stock_counts_resume_partial_blind_sheet_review_variances_and_post_only_changes_once() {
    let (a, t, _) = demo_with_admin().await;
    let (_, _, item, m) = setup(&a, &t).await;
    let other = open(&a, &t, &item, 3, "east Shelf", "B911", date_at(-1)).await;
    let hold = open(&a, &t, &item, 5, "EAST SHELF", "B920", date_at(8)).await;
    call(&a,&t,"/api/supplies/holds",json!({"request_id":"held-during-counting","lot_id":hold["lot_id"],"held":true,"reason":"Inspect cartons"}),201).await;
    let make = plan(&a, &t).await;
    let r = call(&a, &t, PLAN, make.clone(), 201).await;
    assert_eq!(call(&a, &t, PLAN, make.clone(), 200).await, r);
    let mut copy = make;
    copy["request_id"] = json!("second-shelf-count-request");
    call(&a, &t, PLAN, copy, 409).await;
    let u = demo_staff(&a, &t, "clinician").await;
    post(&a, &u, change(&r, 1, "start")).await;
    let st = state(&a, &u).await;
    let sheet = &st["supply_counts"][0];
    assert_eq!(sheet["owner"]["role"], "clinician");
    assert_eq!(sheet["lines"].as_array().unwrap().len(), 3);
    assert_eq!(sheet["lines"][2]["held"], true);
    assert!(sheet["lines"][0].get("expected").is_none());
    post(&a, &u, counter(&r, 2, "progress", &m, 13)).await;
    let st = state(&a, &t).await;
    assert_eq!(st["supply_counts"][0]["observations"][0]["quantity"], 13);
    assert_eq!(st["supply_lots"][0]["quantity"], 15);
    let mut v = counter(&r, 3, "submit", &m, 13);
    call(&a, &u, ACT, v.clone(), 422).await;
    v["observations"] = json!([{"lot_id":m["lot_id"],"quantity":13},{"lot_id":other["lot_id"],"quantity":3},{"lot_id":hold["lot_id"],"quantity":6}]);
    let review = post(&a, &u, v).await;
    assert_eq!(review["comparison"]["net_cents"], -700);
    assert_eq!(review["comparison"]["added"], 1);
    assert_eq!(review["comparison"]["removed"], 2);
    assert_eq!(review["comparison"]["changed"], 2);
    let approve = approval(&r, 4, &review);
    call(&a, &u, ACT, approve.clone(), 403).await;
    let mut forged = approve.clone();
    forged["submission_id"] = json!(999);
    call(&a, &t, ACT, forged, 409).await;
    let receipt = post(&a, &t, approve).await;
    assert_eq!(receipt["movement_ids"].as_array().unwrap().len(), 2);
    let st = state(&a, &t).await;
    let lots = &st["supply_lots"];
    assert_eq!(lots[0]["quantity"], 13);
    assert_eq!(lots[1]["quantity"], 3);
    assert_eq!(lots[1]["revision"], 1);
    assert_eq!(lots[2]["quantity"], 6);
    assert_eq!(st["supply_moves"][3]["count_id"], r["id"]);
    assert_eq!(st["supply_moves"][4]["change"], 1);
    assert_eq!(st["supply_moves"][4]["stock_office"]["name"], "Sample EAST");
    assert_eq!(st["supply_counts"].as_array().unwrap().len(), 2);
    assert_eq!(st["supply_counts"][1]["due"], date_at(30));
    assert_eq!(st["supply_counts"][1]["previous_id"], r["id"]);
    assert_eq!(st["supply_holds"][0]["held"], true);
    assert_eq!(st["ledger"], json!([]));
    call(&a, &t, ACT, change(&r, 5, "recount"), 409).await;
}
#[tokio::test]
async fn stock_counts_concurrent_use_and_new_lot_require_a_new_round_and_keep_old_review() {
    let (a, t, _) = demo_with_admin().await;
    let (_, _, item, m) = setup(&a, &t).await;
    let make = plan(&a, &t).await;
    let r = call(&a, &t, PLAN, make, 201).await;
    post(&a, &t, change(&r, 1, "start")).await;
    let review = post(&a, &t, counter(&r, 2, "submit", &m, 13)).await;
    call(&a,&t,"/api/supplies/use",json!({"lot_id":m["lot_id"],"quantity":2,"revision":1,"request_id":"late-use-counting-shelf"}),201).await;
    call(&a, &t, ACT, approval(&r, 3, &review), 409).await;
    let st = state(&a, &t).await;
    assert_eq!(st["supply_moves"].as_array().unwrap().len(), 2);
    assert_eq!(st["supply_counts"][0]["status"], "review");
    post(&a, &t, change(&r, 3, "recount")).await;
    let st = state(&a, &t).await;
    let sheet = &st["supply_counts"][0];
    assert_eq!(sheet["round"], 2);
    assert!(sheet["submission_id"].is_null());
    assert_eq!(sheet["observations"], json!([]));
    assert_eq!(st["supply_count_steps"][1], review);
    open(&a, &t, &item, 3, "East shelf", "NEW", date_at(22)).await;
    call(&a, &t, ACT, counter(&r, 4, "submit", &m, 13), 409).await;
    post(&a, &t, change(&r, 4, "cancel")).await;
    assert_eq!(
        state(&a, &t).await["supply_counts"][0]["status"],
        "cancelled"
    );
}
#[tokio::test]
async fn stock_counts_reject_unrelated_or_duplicate_observations_and_assigned_staff_access_checks()
{
    let (a, t, _) = demo_with_admin().await;
    let (_, _, item, m) = setup(&a, &t).await;
    let other = open(&a, &t, &item, 3, "West shelf", "OTHER", date_at(3)).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let people = call(&a, &t, OWNERS, json!({}), 200).await;
    let admin = people
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["role"] == "admin")
        .unwrap();
    let mut make = plan(&a, &t).await;
    make["owner_id"] = admin["id"].clone();
    for role in ["billing", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, PLAN, make.clone(), 403).await;
        call(&a, &u, ACT, json!({}), 403).await;
        call(&a, &u, OWNERS, json!({}), 403).await;
    }
    let r = call(&a, &t, PLAN, make.clone(), 201).await;
    call(&a, &clinician, PLAN, make.clone(), 403).await;
    call(&a, &clinician, ACT, change(&r, 1, "start"), 403).await;
    let mut shelf = assignment(&Value::Null, "East shelf");
    shelf["previous_id"] = make["assignment_id"].clone();
    call(&a, &t, SHELF, shelf, 409).await;
    let mut ass = change(&r, 1, "assign");
    ass["owner_id"] = Value::Null;
    post(&a, &t, ass).await;
    post(&a, &clinician, change(&r, 2, "start")).await;
    let mut v = counter(&r, 3, "submit", &other, 3);
    call(&a, &clinician, ACT, v.clone(), 422).await;
    v["observations"] =
        json!([{"lot_id":m["lot_id"],"quantity":2},{"lot_id":m["lot_id"],"quantity":1}]);
    call(&a, &clinician, ACT, v, 422).await;
    call(&a, &clinician, ACT, counter(&r, 3, "submit", &m, -1), 422).await;
    let review = post(&a, &clinician, counter(&r, 3, "submit", &m, 0)).await;
    assert_eq!(review["comparison"]["removed"], 15);
    post(&a, &t, approval(&r, 4, &review)).await;
    let st = state(&a, &t).await;
    assert_eq!(st["supply_lots"][0]["quantity"], 0);
    assert_eq!(st["supply_lots"][1]["quantity"], 3);
}
