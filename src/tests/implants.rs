use super::ortho::{call, date_at};
use super::*;
pub(super) const ENDPOINT: &str = "/api/implants/record";
pub(super) async fn state(a: &Router, t: &str) -> Value {
    call(a, t, "/api/state", Value::Null, 200).await
}
pub(super) async fn lot(a: &Router, t: &str) -> Value {
    let supplier = call(
        a,
        t,
        "/api/supplies/suppliers",
        json!({"name":"Example Supplier","active":true}),
        201,
    )
    .await;
    let item=call(a,t,"/api/supplies/items",json!({"name":"Demo implant","sku":"FX-1","barcode":"0123","supplier_id":supplier["id"],"supplier_sku":"Z12","unit":"unit","category":"Implants","unit_cents":8100,"reorder":1,"target":4,"location":"Storage","active":true,"track_expiry":true}),201).await;
    let opening=call(a,t,"/api/supplies/opening",json!({"item_id":item["id"],"request_id":"opening-device-0001","unit_cents":8100,"quantity":3,"batch":"LOT-001","expiry":"2099-12-31","location":"Storage","note":"Counted"}),201).await;
    json!({"lot_id":opening["lot_id"],"revision":1})
}
pub(super) fn entry() -> Value {
    json!({"patient_id":1,"revision":0,"action":"register","service_date":date_at(0),"provider":"Dr. Morgan","notes":"Example registration","next_date":date_at(90),"appointment_id":2,
   "device":{"tooth":"8","component":"fixture","source":"practice","manufacturer":"Example Devices","system":"Fictional product","reference":"F-11","batch":"B1","serial":"SJ-01","udi":"T-1","length":"10.0","diameter":"3.75"},
   "confirm":true,"request_id":"register-fixture-001"})
}
fn extra(original: &Value, rev: u64, action: &str) -> Value {
    json!({"patient_id":1,"device_id":original["device_id"],"service_date":date_at(0),"provider":"Dr. Example","action":action,"revision":rev,"notes":"Fictional follow-up","confirm":true,"request_id":format!("device-followup-{action}-{rev}")})
}
pub(super) async fn register(a: &Router, t: &str, q: Value) -> Value {
    call(a, t, ENDPOINT, q, 200).await
}

#[tokio::test]
async fn implants_inventory_registration_is_atomic_idempotent_and_preserves_snapshots() {
    let (a, t, _) = demo_with_admin().await;
    let dentist = demo_staff(&a, &t, "clinician").await;
    let mut q = entry();
    q["device"]["stock"] = lot(&a, &t).await;
    let original = register(&a, &dentist, q.clone()).await;
    assert_eq!(original["batch"], "LOT-001");
    assert_eq!(original["supplier"], "Example Supplier");
    assert_eq!(register(&a, &dentist, q.clone()).await, original);
    let history = call(
        &a,
        &dentist,
        "/api/patients/1/clinical-history/print?kind=implant_events&q=lot-001",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(history["events"][0]["record"]["serial"], "SJ-01");
    for k in ["request_id", "fingerprint", "unit_cents"] {
        assert!(!history.to_string().contains(k));
    }
    q["device"]["stock"]["revision"] = json!(2);
    q["request_id"] = json!("register-duplicate-001");
    q["device"]["serial"] = json!("sj-01");
    call(&a, &t, ENDPOINT, q.clone(), 409).await;
    q["device"]["serial"] = json!("SJ-02");
    q["patient_id"] = json!(4);
    call(&a, &t, ENDPOINT, q, 422).await;
    let s = state(&a, &t).await;
    assert_eq!(s["implant_devices"].as_array().unwrap().len(), 1);
    assert_eq!(s["supply_lots"][0]["quantity"], 2);
    assert_eq!(s["supply_moves"].as_array().unwrap().len(), 2);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn implants_hold_prior_issue_capacity_and_voiding_do_not_rewrite_inventory() {
    let (a, t, _) = demo_with_admin().await;
    let stock = lot(&a, &t).await;
    let used=call(&a,&t,"/api/supplies/use",json!({"lot_id":stock["lot_id"],"patient_id":1,"quantity":1,"revision":1,"request_id":"prior-issue-fixture-1"}),201).await;
    call(&a,&t,"/api/supplies/holds",json!({"lot_id":stock["lot_id"],"held":true,"reason":"Packaging","request_id":"stock-hold-fixture-01"}),201).await;
    let mut q = entry();
    q["device"]["stock"] = json!({"lot_id":stock["lot_id"],"revision":2});
    call(&a, &t, ENDPOINT, q.clone(), 409).await;
    q["device"]["stock"] = json!({"use_id":used["id"]});
    let recorded = register(&a, &t, q.clone()).await;
    q["device"]["serial"] = json!("T2");
    q["request_id"] = json!("other-fixture-entry-2");
    call(&a, &t, ENDPOINT, q.clone(), 409).await;
    let mut void = extra(&recorded, 1, "register");
    void["void"] = json!(true);
    void["supersedes_id"] = recorded["id"].clone();
    void["reason"] = json!("Entered against wrong device");
    register(&a, &t, void).await;
    register(&a, &t, q).await;
    let s = state(&a, &t).await;
    assert_eq!(s["implant_devices"][0]["status"], "void");
    assert_eq!(s["implant_devices"][1]["use_id"], used["id"]);
    assert_eq!(s["supply_lots"][0]["quantity"], 2);
    assert_eq!(s["supply_moves"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn implants_corrections_rebuild_status_preserve_later_entries_and_never_reissue_units() {
    let (a, t, _) = demo_with_admin().await;
    let mut q = entry();
    q["device"]["stock"] = lot(&a, &t).await;
    let first = register(&a, &t, q.clone()).await;
    let restored = register(&a, &t, extra(&first, 1, "restore")).await;
    call(&a, &t, ENDPOINT, extra(&first, 1, "review"), 409).await;
    register(&a, &t, extra(&first, 2, "failure")).await;
    let removal = register(&a, &t, extra(&first, 3, "remove")).await;
    call(&a, &t, ENDPOINT, extra(&first, 4, "review"), 409).await;
    q["device_id"] = first["device_id"].clone();
    q["device"]["stock"] = Value::Null;
    q["supersedes_id"] = first["id"].clone();
    q["reason"] = json!("Lot label transcription");
    q["revision"] = json!(4);
    q["request_id"] = json!("device-history-correction-1");
    q["device"]["serial"] = json!("ABC-1");
    let correct = register(&a, &t, q.clone()).await;
    assert_eq!(correct["use_id"], first["use_id"]);
    let before = state(&a, &t).await;
    assert_eq!(before["implant_devices"][0]["status"], "removed");
    q["request_id"] = json!("device-history-correction-2");
    q["revision"] = json!(5);
    call(&a, &t, ENDPOINT, q, 409).await;
    let mut retract = extra(&first, 5, "remove");
    retract["void"] = json!(true);
    retract["supersedes_id"] = removal["id"].clone();
    retract["reason"] = json!("Incorrect chart");
    register(&a, &t, retract).await;
    let s = state(&a, &t).await;
    let d = &s["implant_devices"][0];
    assert_eq!(d["status"], "failed");
    assert_eq!(d["serial"], "ABC-1");
    assert_eq!(d["restored_on"], date_at(0));
    assert_eq!(s["implant_events"][0], first);
    assert_eq!(s["implant_events"][1], restored);
    assert_eq!(s["supply_lots"][0]["quantity"], 2);
}
#[tokio::test]
async fn implants_validate_device_fields_components_cross_patient_links_and_chronology() {
    let (a, t, _) = demo_with_admin().await;
    for (k, val) in [
        ("tooth", json!("08")),
        ("component", json!("bad")),
        ("length", json!("-1")),
        ("diameter", json!("3.21mm")),
        ("expiry", json!("bad")),
        ("manufacturer", json!(" ")),
    ] {
        let mut v = entry();
        v["device"][k] = val;
        call(&a, &t, ENDPOINT, v, 422).await;
    }
    let p = register(&a, &t, entry()).await;
    let mut child = entry();
    child["device"]["fixture_id"] = p["device_id"].clone();
    child["device"]["serial"] = json!("AB-1");
    child["device"]["component"] = json!("abutment");
    child["request_id"] = json!("implant-abutment-1");
    child["device"]["tooth"] = json!("9");
    call(&a, &t, ENDPOINT, child.clone(), 409).await;
    child["device"]["tooth"] = json!("8");
    child["patient_id"] = json!(4);
    child["appointment_id"] = Value::Null;
    call(&a, &t, ENDPOINT, child.clone(), 422).await;
    child["patient_id"] = json!(1);
    child["service_date"] = date_at(-1);
    call(&a, &t, ENDPOINT, child.clone(), 409).await;
    child["service_date"] = date_at(0);
    register(&a, &t, child).await;
    let mut void = extra(&p, 1, "register");
    void["void"] = json!(true);
    void["supersedes_id"] = p["id"].clone();
    void["reason"] = json!("Test parent void");
    call(&a, &t, ENDPOINT, void, 409).await;
    let mut out_of_order = extra(&p, 1, "review");
    out_of_order["service_date"] = date_at(-5);
    call(&a, &t, ENDPOINT, out_of_order, 409).await;
    let mut cross = extra(&p, 1, "review");
    cross["procedure_id"] = json!(6);
    call(&a, &t, ENDPOINT, cross, 422).await;
}
#[tokio::test]
async fn implants_respect_both_clinical_and_stock_access_and_revert_on_audit_failure() {
    let (a, t, db) = demo_with_admin().await;
    let dentist = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    let mut q = entry();
    q["device"]["stock"] = lot(&a, &t).await;
    call(&a, &dentist, ENDPOINT, q.clone(), 403).await;
    for role in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, ENDPOINT, q.clone(), 403).await;
    }
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_implant BEFORE INSERT ON audit WHEN NEW.action='record_implant_event' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    call(&a, &t, ENDPOINT, q, 500).await;
    let s = state(&a, &t).await;
    assert_eq!(s["implant_devices"], json!([]));
    assert_eq!(s["implant_events"], json!([]));
    assert_eq!(s["supply_lots"][0]["quantity"], 3);
    assert_eq!(s["supply_moves"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn implant_stock_permission_denies_issuance_but_allows_outside_history() {
    let (a, t, _) = demo_with_admin().await;
    let clinician = super::permissions::setup(&a, &t, "clinician", json!(["supplies"])).await;
    let mut q = entry();
    q["device"]["stock"] = lot(&a, &t).await;
    call(&a, &clinician, ENDPOINT, q.clone(), 403).await;
    q["device"]["stock"] = Value::Null;
    q["device"]["source"] = json!("outside");
    q["device"]["serial"] = json!("");
    q["device"]["batch"] = json!("");
    register(&a, &clinician, q).await;
    for role in ["billing", "receptionist", "read_only"] {
        let other = demo_staff(&a, &t, role).await;
        let data = state(&a, &other).await;
        for k in ["implant_devices", "implant_events"] {
            assert_eq!(
                data[k].as_array().unwrap().len(),
                usize::from(role == "read_only")
            );
        }
    }
    assert_eq!(state(&a, &t).await["supply_lots"][0]["quantity"], 3);
}
