use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const DIRECTORY: &str = "/api/instruments/directory";
pub(super) const LOAD: &str = "/api/instruments/load";
pub(super) const REVIEW: &str = "/api/instruments/decision";
pub(super) fn save(details: Value) -> Value {
    json!({"previous_id":null,"archived":false,"request_id":format!("new-instrument-entry-{}",details["code"]),"reason":"Office setup","confirm":true,"details":details})
}
pub(super) fn machine() -> Value {
    save(
        json!({"kind":"device","code":"Unit-1","name":"West unit","serial":"EXAMPLE 10","site_id":null}),
    )
}
pub(super) async fn setup(a: &Router, t: &str) -> Value {
    let unit = call(a, t, DIRECTORY, machine(), 200).await;
    let program = call(
        a,
        t,
        DIRECTORY,
        save(json!({"kind":"program","code":"GENERAL","name":"Office record","test":false})),
        200,
    )
    .await;
    let item = call(
        a,
        t,
        DIRECTORY,
        save(json!({"kind":"item","code":"MIR","name":"Mirror"})),
        200,
    )
    .await;
    let pack=call(a,t,DIRECTORY,save(json!({"kind":"pack","code":"EX","name":"Exam kit","contents":[{"item_id":item["id"],"quantity":2}]})),200).await;
    json!({"device_id":unit["id"],"program_id":program["id"],"ran_at":format!("{}T08:00",date_at(-2).as_str().unwrap()),"operator":"Fictional operator","reference":"load-42","note":"Administrative note",
      "packs":[{"pack_id":pack["id"],"quantity":2,"codes":["pack-a","PACK-B"],"expires":date_at(60)},{"pack_id":pack["id"],"quantity":1,"codes":[]}],
      "confirm":true,"request_id":"office-machine-load-042"})
}
pub(super) fn outcome(id: &Value, previous: &Value, status: &str) -> Value {
    json!({"load_id":id,"previous_id":previous,"status":status,"note":"Reviewed the demo entry","reference":"Office log","confirm":true,
    "request_id":format!("signed-outcome-for-{id}-{previous}-{status}")})
}
pub(super) async fn release(a: &Router, t: &str) -> (Value, Value) {
    let v = setup(a, t).await;
    let l = call(a, t, LOAD, v, 200).await;
    let result = call(
        a,
        t,
        REVIEW,
        outcome(&l["id"], &Value::Null, "released"),
        200,
    )
    .await;
    (l, result)
}

#[tokio::test]
async fn instruments_require_current_catalog_versions_and_a_permanent_code_for_each_pack() {
    let (a, t, _) = demo_with_admin().await;
    let mut v = setup(&a, &t).await;
    assert_eq!(
        call(&a, &t, DIRECTORY, machine(), 200).await["details"]["code"],
        "UNIT-1"
    );
    for (key, val) in [("code", "UNIT-2"), ("serial", "Other")] {
        let mut dup = machine();
        dup["request_id"] = json!("machine-same-serial-or-code");
        dup["details"][key] = json!(val);
        call(&a, &t, DIRECTORY, dup, 409).await;
    }
    let mut invalid = v.clone();
    invalid["packs"][0]["codes"] = json!(["PACK-a", "pack-A"]);
    call(&a, &t, LOAD, invalid, 409).await;
    for (key, val) in [
        ("expires", date_at(-3)),
        ("codes", json!(["single"])),
        ("codes", json!(["0", "bad space"])),
        ("quantity", json!(61)),
    ] {
        let mut invalid = v.clone();
        invalid["packs"][0][key] = val;
        call(&a, &t, LOAD, invalid, 422).await;
    }
    let mut future = v.clone();
    future["ran_at"] = json!(format!("{}T08:15", date_at(1).as_str().unwrap()));
    call(&a, &t, LOAD, future, 422).await;
    let result = call(&a, &t, LOAD, v.clone(), 200).await;
    assert_eq!(result, call(&a, &t, LOAD, v.clone(), 200).await);
    assert_eq!(result["packs"][0]["code"], "PACK-A");
    assert!(
        result["packs"][2]["code"]
            .as_str()
            .unwrap()
            .starts_with("PK-")
    );
    v["request_id"] = json!("save-load-once-again");
    call(&a, &t, LOAD, v.clone(), 409).await;
    v["reference"] = json!("next");
    call(&a, &t, LOAD, v.clone(), 409).await;
    let mut update = machine();
    update["previous_id"] = v["device_id"].clone();
    update["details"]["name"] = json!("Renamed machine");
    update["request_id"] = json!("catalog-amended-machine");
    let renamed = call(&a, &t, DIRECTORY, update.clone(), 200).await;
    update["request_id"] = json!("another-machine-edit");
    call(&a, &t, DIRECTORY, update, 409).await;
    v["packs"][0]["codes"] = json!([]);
    call(&a, &t, LOAD, v.clone(), 409).await;
    v["device_id"] = renamed["id"].clone();
    let item = state(&a, &t).await["instrument_catalog"][2]["id"].clone();
    call(&a,&t,DIRECTORY,json!({"previous_id":item,"archived":true,"reason":"Removed","request_id":"retire-mirror-in-directory","confirm":true}),200).await;
    call(&a, &t, LOAD, v, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["instrument_catalog"][0]["details"]["name"], "West unit");
    assert_eq!(s["instrument_loads"], json!([result]));
}
#[tokio::test]
async fn instruments_restrict_directory_writes_holds_releases_and_voids_with_signed_history() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let v = setup(&a, &t).await;
    call(&a, &doc, DIRECTORY, machine(), 403).await;
    let load = call(&a, &doc, LOAD, v.clone(), 200).await;
    let id = &load["id"];
    let request = outcome(id, &Value::Null, "released");
    let accepted = call(&a, &doc, REVIEW, request.clone(), 200).await;
    assert_eq!(accepted, call(&a, &doc, REVIEW, request.clone(), 200).await);
    call(&a, &t, REVIEW, outcome(id, &Value::Null, "held"), 409).await;
    let held = call(&a, &doc, REVIEW, outcome(id, &accepted["id"], "held"), 200).await;
    let second = outcome(id, &held["id"], "released");
    call(&a, &doc, REVIEW, second.clone(), 403).await;
    call(&a, &t, REVIEW, outcome(id, &held["id"], "voided"), 409).await;
    super::instrument_trace::account_unused(&a, &t).await;
    let retry = call(&a, &t, REVIEW, second, 200).await;
    let fail = call(&a, &doc, REVIEW, outcome(id, &retry["id"], "failed"), 200).await;
    call(&a, &t, REVIEW, outcome(id, &fail["id"], "released"), 409).await;
    for role in ["receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, LOAD, v.clone(), 403).await;
        call(&a, &u, REVIEW, request.clone(), 403).await;
        let db = state(&a, &u).await;
        assert_eq!(
            db["instrument_decisions"].as_array().unwrap().len(),
            if role == "read_only" { 4 } else { 0 }
        );
    }
}
#[tokio::test]
async fn instruments_test_loads_cannot_release_packs_and_stock_permission_is_enforced() {
    let (a, t, _) = demo_with_admin().await;
    let doc = super::permissions::setup(&a, &t, "clinician", json!(["supplies"])).await;
    let mut v = setup(&a, &t).await;
    call(&a, &doc, LOAD, v.clone(), 403).await;
    let test = call(
        &a,
        &t,
        DIRECTORY,
        save(json!({"kind":"program","name":"Device check","code":"Check","test":true})),
        200,
    )
    .await;
    v["program_id"] = test["id"].clone();
    call(&a, &t, LOAD, v.clone(), 422).await;
    v["packs"] = json!([]);
    let l = call(&a, &t, LOAD, v, 200).await;
    call(
        &a,
        &t,
        REVIEW,
        outcome(&l["id"], &Value::Null, "released"),
        409,
    )
    .await;
    let q = outcome(&l["id"], &Value::Null, "passed");
    call(&a, &doc, REVIEW, q.clone(), 403).await;
    call(&a, &t, REVIEW, q, 200).await;
    assert_eq!(
        state(&a, &t).await["instrument_decisions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[tokio::test]
async fn instruments_preserve_issued_loads_after_catalog_retirement_and_reject_outcome_rewrites() {
    let (a, t, _) = demo_with_admin().await;
    let (load, decision) = release(&a, &t).await;
    let prior = &load["device_id"];
    call(&a,&t,DIRECTORY,json!({"archived":true,"previous_id":prior,"reason":"Replaced","confirm":true,"request_id":"retire-device-version-1"}),200).await;
    let mut altered = outcome(&load["id"], &Value::Null, "released");
    altered["reference"] = json!("Another reference");
    call(&a, &t, REVIEW, altered, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["instrument_loads"], json!([load]));
    assert_eq!(s["instrument_decisions"], json!([decision]));
}
