use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const PREVIEW: &str = "/api/households/preview";
const REGISTER: &str = "/api/households/register";
pub(super) fn family() -> Value {
    json!({"head_index":1,"shared":{"phone":"202 555 0157","email":"shared@fictional.example","address":"1 Demo Road","postal_code":"11999"},
     "people":[
     {"first_name":"Reese","last_name":"Vale","dob":"2015-10-11","phone_shared":true,"email_shared":false,"email":"individual@demo.example","status":"prospective","address_shared":true},
     {"first_name":"Riley","last_name":"Vale","dob":"1980-03-06","status":"active","phone_shared":true,"email_shared":true,"address_shared":true},
     {"first_name":"River","last_name":"Vale","dob":"2001-08-19","primary_provider":"Dr. Morgan","status":"active","phone_shared":false,"phone":"2025550129","email_shared":true,"address_shared":false}
    ]})
}
fn request(v: &Value, plan: &Value) -> Value {
    json!({"form":v,"digest":plan["digest"],"confirm":true,"request_id":"register-family-12345","verified":[]})
}
pub(super) async fn start(a: &Router, t: &str) -> Value {
    let v = family();
    let p = call(a, t, PREVIEW, v.clone(), 200).await;
    call(a, t, REGISTER, request(&v, &p), 201).await
}
#[tokio::test]
async fn household_registration_checks_the_selected_payer_contact_and_positions_atomically() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let initial = state(&a, &t).await;
    let v = family();
    let p = call(&a, &desk, PREVIEW, v.clone(), 200).await;
    assert!(!p.to_string().contains("medical_alerts"));
    assert_eq!(p["head"]["name"], "Riley Vale");
    assert_eq!(p["people"][1]["person"]["phone"], "202 555 0157");
    assert_eq!(p["people"][0]["person"]["email"], "individual@demo.example");
    assert_eq!(p["people"][2]["person"]["address"], "");
    assert_eq!(state(&a, &t).await["patients"], initial["patients"]);
    let m = request(&v, &p);
    let done = call(&a, &desk, REGISTER, m.clone(), 201).await;
    assert_eq!(call(&a, &desk, REGISTER, m, 200).await, done);
    let s = state(&a, &t).await;
    let member = |idx: usize| {
        s["patients"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == done["patient_ids"][idx])
            .unwrap()
    };
    let head = member(1);
    assert_eq!(head["name"], "Riley Vale");
    assert_eq!(head["id"], done["guarantor_id"]);
    assert!(head["guarantor_id"].is_null());
    assert_eq!(member(0)["status"], "prospective");
    assert_eq!(member(0)["guarantor_id"], head["id"]);
    assert_eq!(member(2)["guarantor_id"], head["id"]);
    assert_eq!(member(2)["phone"], "2025550129");
    for i in 0..3 {
        assert_eq!(member(i)["consent_text"], "unknown")
    }
    assert_eq!(s["patients"].as_array().unwrap().len(), 7);
    assert!(s["household_registrations"].is_null());
}
#[tokio::test]
async fn household_registration_rechecks_existing_members_and_saved_addresses_and_distinguishes_contacts()
 {
    let (a, t, _) = demo_with_admin().await;
    let initial = state(&a, &t).await;
    let mut form = family();
    form["head_index"] = Value::Null;
    form["guarantor_id"] = json!(1);
    form["use_current"] = json!(true);
    form["shared"] = Value::Null;
    let p = call(&a, &t, PREVIEW, form.clone(), 200).await;
    assert_eq!(
        p["people"][0]["person"]["phone"],
        initial["patients"][0]["phone"]
    );
    assert_eq!(p["people"][0]["verify"], false);
    assert_eq!(p["people"][0]["matches"][0]["id"], 1);
    assert_eq!(
        authenticated_request(
            &a,
            &t,
            "PUT",
            "/api/patients/1",
            json!({"address":"New home 94"})
        )
        .await
        .0,
        200
    );
    call(&a, &t, REGISTER, request(&form, &p), 409).await;
    let fresh = call(&a, &t, PREVIEW, form.clone(), 200).await;
    assert_eq!(fresh["people"][0]["person"]["address"], "New home 94");
    call(
        &a,
        &t,
        "/api/patients",
        json!({"name":"Existing family member","guarantor_id":1}),
        201,
    )
    .await;
    call(&a, &t, REGISTER, request(&form, &fresh), 409).await;
    let plan = call(&a, &t, PREVIEW, form.clone(), 200).await;
    let done = call(&a, &t, REGISTER, request(&form, &plan), 201).await;
    assert_eq!(done["guarantor_id"], 1);
    let s = state(&a, &t).await;
    assert_eq!(s["patients"].as_array().unwrap().len(), 8);
    assert_eq!(s["patients"][0]["address"], "New home 94");
}
#[tokio::test]
async fn household_registration_refuses_stale_duplicate_overrides_and_new_patient_restrictions() {
    let (a, t, _) = demo_with_admin().await;
    let mut v = family();
    v["people"][2]["first_name"] = json!("Alex");
    v["people"][2]["last_name"] = json!("Rivera");
    v["people"][2]["dob"] = json!("1990-04-12");
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    assert_eq!(p["people"][2]["verify"], true);
    let mut r = request(&v, &p);
    call(&a, &t, REGISTER, r.clone(), 422).await;
    r["verified"] = json!([{"index":2,"reason":"Separate registrations verified"}]);
    let limited = super::permissions::setup(&a, &t, "receptionist", json!(["new_patient"])).await;
    call(&a, &limited, REGISTER, r.clone(), 403).await;
    assert_eq!(state(&a, &t).await["patients"].as_array().unwrap().len(), 4);
    let other = demo_staff(&a, &t, "billing").await;
    call(&a, &other, PREVIEW, v.clone(), 403).await;
    let mut changed = v.clone();
    changed["people"][2]["dob"] = date_at(2);
    call(&a, &t, PREVIEW, changed, 422).await;
    let mut dup = v.clone();
    dup["people"][1] = v["people"][2].clone();
    call(&a, &t, PREVIEW, dup, 422).await;
    let mut hidden = v.clone();
    hidden["people"][1]["consent_text"] = json!("yes");
    call(&a, &t, PREVIEW, hidden, 422).await;
    let result = call(&a, &t, REGISTER, r, 201).await;
    assert_eq!(result["verified"]["2"], "Separate registrations verified");
}
#[tokio::test]
async fn household_registration_refuses_a_dependent_as_the_payer_and_prevents_silent_role_changes()
{
    let (a, t, _) = demo_with_admin().await;
    let made = start(&a, &t).await;
    let mut form = family();
    form["head_index"] = Value::Null;
    form["guarantor_id"] = made["patient_ids"][2].clone();
    call(&a, &t, PREVIEW, form.clone(), 409).await;
    form["guarantor_id"] = made["guarantor_id"].clone();
    let draft = call(&a, &t, PREVIEW, form.clone(), 200).await;
    assert_eq!(draft["existing_members"].as_array().unwrap().len(), 2);
    form["head_index"] = json!(0);
    call(&a, &t, PREVIEW, form, 422).await;
    assert_eq!(state(&a, &t).await["patients"].as_array().unwrap().len(), 7);
}
