use super::implants::state;
use super::ortho::{call, date_at};
use super::*;

const PREVIEW: &str = "/api/office/homes/preview";
const APPLY: &str = "/api/office/homes/apply";
const HOME: &str = "/api/office/home";
pub(super) async fn office(a: &Router, t: &str, name: &str) -> Value {
    call(a,t,"/api/office/sites",json!({"name":format!("Sample {name}"),"code":name,"active":true,"address":"Demo address","phone":"555-0101","hours":"Mon–Fri","directions":"Exit A"}),201).await
}
async fn room(a: &Router, t: &str, x: &Value, room: &str) {
    call(a,t,"/api/office/rooms",json!({"room":room,"site_id":x["id"],"effective":date_at(-30),"reason":"Initial assignment"}),201).await;
}
pub(super) async fn init(a: &Router, t: &str) -> (Value, Value) {
    let x = office(a, t, "EAST").await;
    let y = office(a, t, "WEST").await;
    room(a, t, &x, "Room 1").await;
    room(a, t, &y, "Room 2").await;
    (x, y)
}
async fn assign(a: &Router, t: &str, x: &Value, id: i64) -> Value {
    call(
        a,
        t,
        HOME,
        json!({"site_id":x["id"],"patient_id":id,"note":"Initial placement"}),
        201,
    )
    .await
}
fn move_request(from: &Value, to: &Value, ids: Value) -> Value {
    json!({"from_id":from["id"],"to_id":to["id"],"patient_ids":ids})
}
async fn start(a: &Router, t: &str, draft: Value, key: &str) -> Value {
    let v = call(a, t, PREVIEW, draft.clone(), 200).await;
    json!({"draft":draft,"digest":v["digest"],"request_id":format!("change-home-office-{key}"),"confirm":true,"keep_visits":true,"unassign":false,"reason":"New office preference"})
}
#[tokio::test]
async fn home_offices_review_unassigned_patients_and_existing_visits_then_reassign_without_moving_treatment()
 {
    let (a, t, _) = demo_with_admin().await;
    let user = demo_staff(&a, &t, "receptionist").await;
    let (x, y) = init(&a, &t).await;
    let initial = assign(&a, &t, &x, 7).await;
    call(&a, &t, "/api/procedures/9/complete", json!({}), 200).await;
    let draft = move_request(&Value::Null, &x, json!([1, 4]));
    let snapshot = state(&a, &t).await;
    let v = call(&a, &user, PREVIEW, draft.clone(), 200).await;
    assert_eq!(v["appointments"].as_array().unwrap().len(), 2);
    assert_eq!(v["review_count"], 1);
    assert_eq!(v["appointments"][0]["site_id"], x["id"]);
    assert_eq!(v["appointments"][1]["site_id"], y["id"]);
    assert_eq!(v["people"][1]["person"]["name"], "Jamie Chen");
    assert!(!v.to_string().contains("medical_alerts"));
    assert!(!v.to_string().contains("procedure_ids"));
    let mut req = start(&a, &user, draft, "first").await;
    req["keep_visits"] = json!(false);
    call(&a, &user, APPLY, req.clone(), 422).await;
    assert_eq!(
        snapshot["patient_sites"],
        state(&a, &t).await["patient_sites"]
    );
    req["keep_visits"] = json!(true);
    let result = call(&a, &user, APPLY, req.clone(), 201).await;
    assert_eq!(result, call(&a, &user, APPLY, req, 200).await);
    assert_eq!(result["edits"].as_array().unwrap().len(), 2);
    let draft = move_request(&x, &y, json!([1, 4, 7]));
    let changed = call(&a, &t, APPLY, start(&a, &t, draft, "second").await, 201).await;
    assert_eq!(changed["edits"][2]["previous_id"], initial["id"]);
    assert_eq!(changed["to"]["name"], "Sample WEST");
    assert_eq!(changed["kept_visits"], 3);
    let after = state(&a, &t).await;
    assert_eq!(after["patient_sites"].as_array().unwrap().len(), 6);
    assert_eq!(after["home_office_changes"].as_array().unwrap().len(), 2);
    assert_eq!(after["ledger"][0]["service_location"]["id"], x["id"]);
    for k in [
        "patients",
        "ledger",
        "procedures",
        "appointments",
        "room_placements",
    ] {
        assert_eq!(snapshot[k], after[k], "{k}")
    }
    let mut remove = start(&a, &t, move_request(&y, &Value::Null, json!([4])), "third").await;
    call(&a, &t, APPLY, remove.clone(), 422).await;
    remove["unassign"] = json!(true);
    call(&a, &t, APPLY, remove, 201).await;
    let after = state(&a, &t).await;
    assert!(after["patient_sites"][6]["site_id"].is_null());
}
#[tokio::test]
async fn home_offices_block_concurrent_room_and_patient_changes() {
    let (a, t, _) = demo_with_admin().await;
    let x = office(&a, &t, "FIRST").await;
    let draft = move_request(&Value::Null, &x, json!([1, 4]));
    let prior = start(&a, &t, draft.clone(), "scheduling").await;
    room(&a, &t, &x, "Room 1").await;
    call(&a, &t, APPLY, prior, 409).await;
    let other = start(&a, &t, draft.clone(), "staff").await;
    assign(&a, &t, &x, 4).await;
    call(&a, &t, APPLY, other, 409).await;
    call(&a, &t, PREVIEW, draft, 409).await;
    let st = state(&a, &t).await;
    assert_eq!(st["home_office_changes"], json!([]));
    assert_eq!(st["patient_sites"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn home_offices_enforce_people_permission_scope_and_all_or_nothing_retries() {
    let (a, t, db) = demo_with_admin().await;
    let blocked = super::permissions::setup(&a, &t, "receptionist", json!(["patient"])).await;
    let (x, _) = init(&a, &t).await;
    let v = move_request(&Value::Null, &x, json!([1, 4]));
    let request = start(&a, &t, v.clone(), "permissions").await;
    for u in [
        blocked,
        demo_staff(&a, &t, "billing").await,
        demo_staff(&a, &t, "clinician").await,
        demo_staff(&a, &t, "read_only").await,
    ] {
        call(&a, &u, PREVIEW, v.clone(), 403).await;
        call(&a, &u, APPLY, request.clone(), 403).await;
    }
    for invalid in [
        json!([]),
        json!([1, 1]),
        json!([1, "4"]),
        json!([-1]),
        json!((1..=101).collect::<Vec<i64>>()),
    ] {
        call(
            &a,
            &t,
            PREVIEW,
            move_request(&Value::Null, &x, invalid),
            422,
        )
        .await;
    }
    call(&a, &t, PREVIEW, move_request(&x, &x, json!([1])), 422).await;
    call(&a, &t, "/api/home_office_changes", v, 404).await;
    db.lock().unwrap().execute_batch("CREATE TEMP TRIGGER second_error BEFORE INSERT ON records WHEN NEW.kind='patient_sites' AND json_extract(NEW.data,'$.patient_id')=4 BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    call(&a, &t, APPLY, request.clone(), 500).await;
    let st = state(&a, &t).await;
    assert_eq!(st["patient_sites"], json!([]));
    assert_eq!(st["home_office_changes"], json!([]));
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER second_error;")
        .unwrap();
    call(&a, &t, APPLY, request, 201).await;
}
