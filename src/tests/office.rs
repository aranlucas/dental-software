use super::*;
const PROFILE: &str = "/api/office/profile";
const HOME: &str = "/api/office/home";
const ROOM: &str = "/api/office/rooms";
const SITE: &str = "/api/office/sites";
const TYPE: &str = "/api/office/types";
const ADOPT: &str = "/api/office/catalog";
fn today() -> NaiveDate {
    Local::now().date_naive()
}
async fn call(app: &Router, t: &str, path: &str, v: Value, expected: u16) -> Value {
    let (s, r) =
        authenticated_request(app, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, expected, "{path} {r}");
    r
}
async fn post(app: &Router, t: &str, path: &str, v: Value) -> Value {
    call(app, t, path, v, 201).await
}
async fn state(app: &Router, t: &str) -> Value {
    call(app, t, "/api/state", Value::Null, 200).await
}
fn site(code: &str) -> Value {
    json!({"name":format!("Office {code}"),"active":true,"code":code,"address":"123 Demo Way","phone":"555-0111","hours":"Monday to Friday","directions":"West entrance"})
}
fn place(room: &str, site: &Value) -> Value {
    json!({"room":room,"site_id":site["id"],"effective":today(),"reason":"Local setup"})
}
fn config(s: &Value) -> Value {
    json!({"primary_site_id":s["id"],"name":"Example Dental","phone":"555-0100","email":"desk@example.com","show_letterhead":true,"footer":"Thanks"})
}
#[tokio::test]
async fn home_locations_are_revisioned_and_ledger_tags_never_change_when_a_patient_moves() {
    let (app, admin, _) = demo_with_admin().await;
    let front = demo_staff(&app, &admin, "receptionist").await;
    let original = post(&app, &admin, SITE, site("ONE")).await;
    let other = post(&app, &admin, SITE, site("TWO")).await;
    let h = post(
        &app,
        &front,
        HOME,
        json!({"patient_id":1,"site_id":original["id"]}),
    )
    .await;
    let charge = json!({"patient_id":1,"kind":"charge","amount_cents":500,"description":"Example"});
    let mut forged = charge.clone();
    forged["service_location"] = json!({"id":other["id"]});
    call(&app, &admin, "/api/ledger", forged, 422).await;
    let prior = post(&app, &admin, "/api/ledger", charge.clone()).await;
    assert_eq!(prior["service_location"]["code"], "ONE");
    let paid = post(
        &app,
        &admin,
        "/api/ledger",
        json!({"patient_id":1,"kind":"payment","amount_cents":1500,"description":"Paid"}),
    )
    .await;
    let mut move_home = json!({"patient_id":1,"site_id":other["id"]});
    call(&app, &front, HOME, move_home.clone(), 409).await;
    move_home["last_id"] = h["id"].clone();
    post(&app, &front, HOME, move_home).await;
    let current = post(&app, &admin, "/api/ledger", charge).await;
    assert_eq!(current["service_location"]["code"], "TWO");
    post(&app,&admin,"/api/refunds/create",json!({"patient_id":1,"payment_id":paid["id"],"amount_cents":400,"reason":"Credit balance","request_id":"refund-home-location-A"})).await;
    let s = state(&app, &admin).await;
    assert_eq!(s["ledger"][0], prior);
    assert_eq!(
        s["ledger"][1]["service_location"],
        s["ledger"][3]["service_location"]
    );
    assert_eq!(s["clinics"], json!([]));
}
#[tokio::test]
async fn room_placement_has_an_effective_date_and_cannot_move_a_booked_visit() {
    let (app, t, _) = demo_with_admin().await;
    let west = post(&app, &t, SITE, site("WEST")).await;
    let east = post(&app, &t, SITE, site("EAST")).await;
    post(&app, &t, HOME, json!({"patient_id":1,"site_id":east["id"]})).await;
    let initial = post(&app, &t, ROOM, place("Room 1", &west)).await;
    let mut change = place("Room 1", &east);
    change["last_id"] = initial["id"].clone();
    call(&app, &t, ROOM, change.clone(), 409).await;
    let next = today().succ_opt().unwrap();
    change["effective"] = json!(next);
    post(&app, &t, ROOM, change).await;
    let s = state(&app, &t).await;
    let a = &s["appointments"][0];
    let path = format!("/api/appointments/{}/edit", a["id"]);
    call(
        &app,
        &t,
        &path,
        json!({"status":"completed","procedure_ids":[3],"expected_appointment":a}),
        200,
    )
    .await;
    let saved = state(&app, &t).await;
    assert_eq!(saved["procedures"][0]["service_location"]["code"], "WEST");
    assert_eq!(saved["ledger"][0]["service_location"]["basis"], "visit");
    assert_eq!(saved["ledger"][0]["service_location"]["id"], west["id"]);
    let mut attempt = site("WEST");
    attempt["id"] = west["id"].clone();
    attempt["active"] = json!(false);
    attempt["revision"] = json!(1);
    call(&app, &t, SITE, attempt, 409).await;
}
#[tokio::test]
async fn office_setup_requires_admin_and_appointment_type_snapshots_survive_renames() {
    let (app, t, _) = demo_with_admin().await;
    let staff = demo_staff(&app, &t, "receptionist").await;
    let west = post(&app, &t, SITE, site("WEST")).await;
    let cfg = config(&west);
    let item = post(&app, &t, PROFILE, cfg.clone()).await;
    call(&app, &t, PROFILE, cfg, 409).await;
    assert_eq!(item["name"], "Example Dental");
    for path in [PROFILE, SITE, ROOM, TYPE, ADOPT] {
        call(&app, &staff, path, json!({}), 403).await;
    }
    let catalog = json!({"providers":["Dr. Morgan"],"rooms":["Room 1","Room 2"],"confirm":true});
    let mut wrong = catalog.clone();
    wrong["rooms"] = json!(["Room 1"]);
    call(&app, &t, ADOPT, wrong, 409).await;
    assert_eq!(state(&app, &t).await["providers"], json!([]));
    post(&app, &t, ADOPT, catalog).await;
    let mut data = json!({"name":"Intake","active":true,"reason":"New patient","minutes":45,"color":"teal","priority":"normal","provider":"Dr. Morgan","room":"Room 2"});
    let kind = post(&app, &t, TYPE, data.clone()).await;
    let mut visit = json!({"patient_id":1,"provider":"Dr. Morgan","operatory":"Room 2","visit_type_id":kind["id"],
        "start":"2090-01-01T09:00","end":"2090-01-01T09:45","reason":"New patient","visit_type":{"color":"red"}});
    call(&app, &staff, "/api/appointments", visit.clone(), 422).await;
    visit.as_object_mut().unwrap().remove("visit_type");
    visit["expected_visit_type_revision"] = json!(2);
    call(&app, &staff, "/api/appointments", visit.clone(), 409).await;
    visit["expected_visit_type_revision"] = json!(1);
    let booking = post(&app, &staff, "/api/appointments", visit).await;
    assert!(booking.get("expected_visit_type_revision").is_none());
    assert_eq!(booking["visit_type"]["name"], "Intake");
    data["id"] = kind["id"].clone();
    data["revision"] = json!(1);
    data["name"] = json!("Review");
    call(&app, &t, TYPE, data, 200).await;
    assert_eq!(
        state(&app, &staff).await["appointments"][4]["visit_type"]["name"],
        "Intake"
    );
}
