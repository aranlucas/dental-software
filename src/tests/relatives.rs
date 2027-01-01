use super::*;

const CONTACTS: &str = "/api/people/contacts";
const FLAGS: &str = "/api/people/flags";
const LOG: &str = "/api/team/contacts";
async fn post(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
fn contact() -> Value {
    json!({"patient_id":1,"name":"Jamie Chen","relative_id":4,"relationship":"Spouse","phone":"555-0114","permissions":["emergency","guardian"],
        "starts_on":Local::now().date_naive(),"source":"Patient confirmed by phone","attest":true})
}
fn call(row: &Value) -> Value {
    json!({"patient_id":1,"contact_id":row["id"],"purpose":"emergency","channel":"phone","direction":"outbound","subject":"Call back","body":"Fictional entry","outcome":"connected"})
}
fn alert() -> Value {
    json!({"patient_id":1,"title":"Contact before arrival","body":"Confirm transportation","starts_on":Local::now().date_naive(),"priority":"important","pages":["Schedule","Patients"],"attest":true,"also_for":[]})
}
#[tokio::test]
async fn scopes_apply_to_contact_logs_and_do_not_transfer_patient_texting_permission() {
    let (app, t, db) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let reader = demo_staff(&app, &t, "read_only").await;
    post(&app, &reader, CONTACTS, contact(), 403).await;
    let v = post(&app, &desk, CONTACTS, contact(), 201).await;
    post(&app, &desk, CONTACTS, contact(), 409).await;
    let mut c = call(&v);
    c["patient_id"] = json!(7);
    post(&app, &desk, LOG, c.clone(), 422).await;
    c["patient_id"] = json!(1);
    c["purpose"] = json!("scheduling");
    post(&app, &desk, LOG, c.clone(), 409).await;
    c["purpose"] = json!("emergency");
    c["confirmation"] = json!("confirmed");
    post(&app, &desk, LOG, c.clone(), 422).await;
    c["confirmation"] = Value::Null;
    c["channel"] = json!("text");
    post(&app, &desk, LOG, c.clone(), 409).await;
    c["channel"] = json!("email");
    post(&app, &desk, LOG, c.clone(), 409).await;
    c["channel"] = json!("phone");
    let record = post(&app, &desk, LOG, c.clone(), 201).await;
    assert_eq!(record["recipient"]["relationship"], "Spouse");
    let path = format!("{CONTACTS}/{}/revoke", v["id"]);
    post(
        &app,
        &t,
        &path,
        json!({"patient_id":1,"revision":1,"reason":"No longer valid"}),
        200,
    )
    .await;
    post(&app, &t, LOG, c, 409).await;
    let c = db.lock().unwrap();
    assert_eq!(
        list(&c, "communications").unwrap_or_default(),
        json!([record]).as_array().unwrap().clone()
    );
    assert!(list(&c, "ledger").is_ok_and(|s| s.is_empty()));
}
#[tokio::test]
async fn replacement_keeps_the_original_and_rechecks_identity_dates_and_revision() {
    let (app, t, db) = demo_with_admin().await;
    let mut v = contact();
    v["relative_id"] = json!(1);
    post(&app, &t, CONTACTS, v.clone(), 422).await;
    v["relative_id"] = json!(7);
    post(&app, &t, CONTACTS, v, 409).await;
    let first = post(&app, &t, CONTACTS, contact(), 201).await;
    let mut change = contact();
    change["previous_id"] = first["id"].clone();
    change["revision"] = json!(1);
    change["reason"] = json!("Amend named permissions");
    change["source"] = json!("");
    post(&app, &t, CONTACTS, change.clone(), 422).await;
    post(&app, &t, LOG, call(&first), 201).await;
    change["source"] = json!("Family reported change");
    change["starts_on"] = json!(Local::now().date_naive().succ_opt().unwrap());
    let later = post(&app, &t, CONTACTS, change.clone(), 201).await;
    post(&app, &t, CONTACTS, change, 409).await;
    post(&app, &t, LOG, call(&first), 409).await;
    post(&app, &t, LOG, call(&later), 409).await;
    assert_eq!(
        list(&db.lock().unwrap(), "patient_contacts").unwrap_or_default()[0]["status"],
        "replaced"
    );
}
#[tokio::test]
async fn flags_copy_only_within_a_household_and_acknowledgements_are_per_user() {
    let (app, t, db) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let bill = demo_staff(&app, &t, "billing").await;
    let mut v = alert();
    v["also_for"] = json!([4]);
    post(&app, &desk, FLAGS, v.clone(), 409).await;
    {
        let c = db.lock().unwrap();
        let mut p = record(&c, "patients", 4).unwrap_or_default();
        p["guarantor_id"] = json!(1);
        save(&c, "patients", 4, &p).unwrap_or_else(|e| panic!("{}", e.1));
    }
    let created = post(&app, &desk, FLAGS, v, 201).await;
    let flags = &created["alerts"];
    assert_eq!(flags.as_array().unwrap().len(), 2);
    let id = &flags[0]["id"];
    let path = format!("{FLAGS}/{id}/read");
    let input = json!({"patient_id":1,"revision":1});
    let read = post(&app, &desk, &path, input.clone(), 200).await;
    assert_eq!(read, post(&app, &desk, &path, input.clone(), 200).await);
    assert_ne!(read, post(&app, &bill, &path, input.clone(), 200).await);
    post(
        &app,
        &desk,
        &path,
        json!({"patient_id":4,"revision":1}),
        422,
    )
    .await;
    let close = format!("{FLAGS}/{id}/close");
    let reason = json!({"patient_id":1,"revision":1,"reason":"Handled"});
    post(&app, &bill, &close, reason.clone(), 403).await;
    post(&app, &desk, &close, reason, 200).await;
    post(&app, &desk, &path, input, 409).await;
    let c = db.lock().unwrap();
    assert_eq!(list(&c, "flag_reads").unwrap_or_default().len(), 2);
    assert_eq!(
        list(&c, "practice_flags").unwrap_or_default()[1]["status"],
        "active"
    );
}
