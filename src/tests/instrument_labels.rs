use super::implants::state;
use super::instruments::*;
use super::ortho::{call, date_at};
use super::*;
pub(super) const LABELS: &str = "/api/instruments/labels";
pub(super) const CHECK: &str = "/api/instruments/check-labels";
pub(super) fn request(l: &Value, result: &Value) -> Value {
    json!({"load_id":l["id"],"decision_id":result["id"],"previous_id":null,"reason":"New sheet","codes":["PACK-B","PACK-A"],"start":30,"reprint":false,"request_id":"instrument-sheet-initial","confirm":true})
}
#[tokio::test]
async fn instrument_labels_preserve_codes_and_guard_reprints_and_stale_outcomes() {
    let (a, t, _) = demo_with_admin().await;
    let (load, out) = release(&a, &t).await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let body = request(&load, &out);
    let sheet = call(&a, &doc, LABELS, body.clone(), 200).await;
    assert_eq!(sheet, call(&a, &doc, LABELS, body.clone(), 200).await);
    assert_eq!(sheet["start"], 30);
    assert_eq!(sheet["labels"][0]["code"], "PACK-B");
    assert_eq!(sheet["labels"][1]["code"], "PACK-A");
    assert_eq!(sheet["labels"].as_array().unwrap().len(), 2);
    let svg = String::from_utf8(
        STANDARD
            .decode(sheet["labels"][1]["qr"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    assert!(svg.contains("<svg") && svg.contains("<path"));
    for term in [
        "Fictional operator",
        "patient_id",
        "Administrative note",
        "recorded_by",
        "Fictional 123",
    ] {
        assert!(!sheet.to_string().contains(term));
    }
    let check = json!({"sheet_id":sheet["sheet_id"]});
    call(&a, &doc, CHECK, check.clone(), 200).await;
    let mut again = body;
    again["request_id"] = json!("instrument-sheet-reprint");
    again["previous_id"] = sheet["sheet_id"].clone();
    call(&a, &doc, LABELS, again.clone(), 409).await;
    again["reprint"] = json!(true);
    let replacement = call(&a, &doc, LABELS, again.clone(), 200).await;
    assert_eq!(replacement["labels"], sheet["labels"]);
    call(&a, &doc, CHECK, check, 409).await;
    let check = json!({"sheet_id":replacement["sheet_id"]});
    call(&a, &doc, CHECK, check.clone(), 200).await;
    call(
        &a,
        &t,
        REVIEW,
        outcome(&load["id"], &out["id"], "held"),
        200,
    )
    .await;
    call(&a, &doc, CHECK, check, 409).await;
    call(&a, &doc, LABELS, again, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["instrument_label_sheets"].as_array().unwrap().len(), 2);
    assert!(!s["instrument_label_sheets"].to_string().contains("\"qr\""));
}
#[tokio::test]
async fn instrument_labels_reject_unreleased_expired_missing_and_duplicate_packs_atomically() {
    let (a, t, _) = demo_with_admin().await;
    let mut v = setup(&a, &t).await;
    v["packs"][0]["expires"] = date_at(-1);
    let load = call(&a, &t, LOAD, v, 200).await;
    let body = request(&load, &json!({"id":123}));
    call(&a, &t, LABELS, body, 409).await;
    let out = call(
        &a,
        &t,
        REVIEW,
        outcome(&load["id"], &Value::Null, "released"),
        200,
    )
    .await;
    let mut body = request(&load, &out);
    call(&a, &t, LABELS, body.clone(), 409).await;
    body["codes"] = json!(["another"]);
    call(&a, &t, LABELS, body.clone(), 409).await;
    let code = &load["packs"][2]["code"];
    body["codes"] = json!([code, code]);
    call(&a, &t, LABELS, body.clone(), 422).await;
    body["codes"] = json!([code]);
    body["start"] = json!(31);
    call(&a, &t, LABELS, body.clone(), 422).await;
    body["start"] = json!(1);
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["supplies"])).await;
    call(&a, &restricted, LABELS, body.clone(), 403).await;
    for role in ["receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, LABELS, body.clone(), 403).await;
        call(&a, &u, CHECK, json!({"sheet_id":1}), 403).await;
    }
    assert_eq!(state(&a, &t).await["instrument_label_sheets"], json!([]));
    call(&a, &t, LABELS, body, 200).await;
}
