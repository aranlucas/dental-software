use super::home_offices::{init, office};
use super::implants::state;
use super::ortho::call;
use super::*;
const SET: &str = "/api/office/preference";
fn choice(site: &Value) -> Value {
    json!({"id":site["id"],"revision":site["revision"]})
}
fn save(site: &Value, key: &str) -> Value {
    json!({"site_id":site["id"],"site_revision":site["revision"],"last_id":null,"request_id":format!("save-next-office-{key}"),"confirm":true})
}
#[tokio::test]
async fn office_picker_default_is_personal_and_respects_revision_and_retries() {
    let (a, t, _) = demo_with_admin().await;
    let (east, west) = init(&a, &t).await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let ro = demo_staff(&a, &t, "read_only").await;
    let original = state(&a, &t).await;
    let personal = state(&a, &desk).await;
    let req = save(&east, "first");
    call(&a, &ro, SET, req.clone(), 403).await;
    let first = call(&a, &desk, SET, req.clone(), 201).await;
    assert_eq!(first, call(&a, &desk, SET, req.clone(), 200).await);
    call(&a, &t, SET, req, 409).await;
    call(&a, &desk, SET, save(&west, "stale"), 409).await;
    let their = state(&a, &desk).await;
    assert_eq!(their["my_office"]["site_id"], east["id"]);
    let s = state(&a, &t).await;
    assert!(s["my_office"].is_null());
    for k in [
        "office_sites",
        "room_placements",
        "patients",
        "appointments",
        "procedures",
        "patient_sites",
    ] {
        assert_eq!(s[k], original[k]);
        assert_eq!(their[k], personal[k]);
    }
    assert!(s.get("staff_office_preferences").is_none());
    assert!(!their.to_string().contains("penicillin"));
    call(
        &a,
        &t,
        "/api/staff_office_preferences",
        save(&west, "generic"),
        404,
    )
    .await;
    let mut clear = save(&Value::Null, "reset");
    clear["last_id"] = first["id"].clone();
    call(&a, &desk, SET, clear, 201).await;
    assert!(state(&a, &desk).await["my_office"]["site_id"].is_null());
}
#[tokio::test]
async fn office_picker_registration_links_all_new_patients_only_after_review_and_is_atomic() {
    let (a, t, db) = demo_with_admin().await;
    let x = office(&a, &t, "NEAR").await;
    let mut v = super::households::family();
    v["registration_office"] = choice(&x);
    let view = call(&a, &t, "/api/households/preview", v.clone(), 200).await;
    assert_eq!(view["office"]["name"], x["name"]);
    assert_eq!(state(&a, &t).await["patient_sites"], json!([]));
    let request = json!({"form":v,"digest":view["digest"],"confirm":true,"request_id":"office-register-family-001","verified":[]});
    let path = "/api/households/register";
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_home BEFORE INSERT ON records WHEN NEW.kind='patient_sites' BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    call(&a, &t, path, request.clone(), 500).await;
    assert_eq!(state(&a, &t).await["patients"].as_array().unwrap().len(), 4);
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_home;")
        .unwrap();
    let result = call(&a, &t, path, request.clone(), 201).await;
    assert_eq!(result, call(&a, &t, path, request, 200).await);
    let after = state(&a, &t).await;
    assert_eq!(after["patient_sites"].as_array().unwrap().len(), 3);
    for (i, id) in result["patient_ids"].as_array().unwrap().iter().enumerate() {
        assert_eq!(&after["patient_sites"][i]["patient_id"], id);
        assert_eq!(after["patient_sites"][i]["site_id"], x["id"]);
    }
}
#[tokio::test]
async fn office_picker_direct_registration_rejects_stale_inactive_and_forbidden_locations() {
    let (a, t, _) = demo_with_admin().await;
    let x = office(&a, &t, "FIRST").await;
    let y = office(&a, &t, "SECOND").await;
    let person = json!({"name":"Ada Harbor","dob":"1985-01-01","registration_office":choice(&x)});
    let mut invalid = person.clone();
    invalid["registration_office"]["revision"] = json!(20);
    call(&a, &t, "/api/patients", invalid, 409).await;
    let restricted = super::permissions::setup(&a, &t, "receptionist", json!(["patient"])).await;
    call(&a, &restricted, "/api/patients", person.clone(), 403).await;
    let mut hidden = person.clone();
    hidden["registration_office"] = choice(&y);
    call(&a,&t,"/api/office/sites",json!({"id":y["id"],"revision":y["revision"],"code":y["code"],"name":y["name"],"active":false}),200).await;
    call(&a, &t, "/api/patients", hidden, 409).await;
    call(&a, &t, SET, save(&y, "stale-office"), 409).await;
    let new = call(&a, &t, "/api/patients", person, 201).await;
    assert!(new.get("registration_office").is_none());
    let result = state(&a, &t).await;
    assert_eq!(result["patients"].as_array().unwrap().len(), 5);
    assert_eq!(result["patient_sites"][0]["site_id"], x["id"]);
    assert_eq!(result["patient_sites"][0]["patient_id"], new["id"]);
    let (status, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"registration_office":choice(&x)}),
    )
    .await;
    assert_eq!(status, 422);
}
