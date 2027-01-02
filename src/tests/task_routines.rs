use super::implants::state;
use super::ortho::call;
use super::tasklists::{add, link};
use super::*;

const DATES: &str = "/api/tasklists/dates";
const START: &str = "/api/tasklists/start";
const STOP: &str = "/api/tasklists/stop";
async fn schedule(a: &Router, t: &str) -> Value {
    let list = add(a, t, "Practice reminders").await;
    let model = json!({"first":"2028-01-31","time":"10:15","pattern":"monthly","until":"2028-03-31","every":1,"weekdays":[]});
    let dates = call(a, t, DATES, model.clone(), 200).await;
    assert_eq!(dates, json!(["2028-01-31", "2028-02-29", "2028-03-31"]));
    json!({"title":"Confirm supply count","details":"Review weekly quantities","priority":"normal","schedule":model,"dates":dates,"request_id":"task-routine-request-apply","confirm":true,"task_list":link(&list)})
}
async fn patch(a: &Router, t: &str, id: &Value, v: Value, status: u16) -> Value {
    let (s, r) = authenticated_request(a, t, "PUT", &format!("/api/tasks/{id}"), v).await;
    assert_eq!(s, status, "{r}");
    r
}
#[tokio::test]
async fn tasklists_reminders_advance_exactly_once_after_reopen_and_finish_on_the_inclusive_end_date()
 {
    let (a, t, _) = demo_with_admin().await;
    let mut plan = schedule(&a, &t).await;
    plan["patient_id"] = json!(1);
    plan["identity"] = json!({"name":"Wrong patient","dob":"1990-04-12"});
    call(&a, &t, START, plan.clone(), 409).await;
    plan["identity"]["name"] = json!("Alex Rivera");
    let first = call(&a, &t, START, plan.clone(), 200).await;
    assert_eq!(first, call(&a, &t, START, plan, 200).await);
    let id = &first["task_id"];
    let visit = &state(&a, &t).await["appointments"][0];
    let pv = json!({"id":visit["id"],"start":visit["start"],"provider":visit["provider"],"status":visit["status"]});
    let close = json!({"revision":1,"priority":"urgent","title":"Confirm desk count","due_date":"2028-02-04","comment":"First time only","status":"done","appointment":pv});
    patch(&a, &t, id, close.clone(), 200).await;
    patch(&a, &t, id, close, 409).await;
    patch(&a, &t, id, json!({"revision":2,"status":"open"}), 200).await;
    patch(&a, &t, id, json!({"revision":3,"status":"done"}), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["tasks"].as_array().unwrap().len(), 3);
    let second = &s["tasks"][2];
    assert_eq!(second["title"], "Confirm desk count");
    assert_eq!(second["due_time"], "10:15");
    assert_eq!(second["priority"], "urgent");
    assert_eq!(second["due_date"], "2028-02-29");
    assert_eq!(second["occurrence"], 2);
    assert_eq!(second["patient_id"], 1);
    assert_eq!(second["task_list_id"], s["tasks"][1]["task_list_id"]);
    assert!(second["appointment"].is_null());
    assert!(!second.to_string().contains("First time only"));
    patch(
        &a,
        &t,
        &second["id"],
        json!({"revision":1,"status":"done"}),
        200,
    )
    .await;
    let s = state(&a, &t).await;
    assert_eq!(s["tasks"][3]["due_date"], "2028-03-31");
    patch(
        &a,
        &t,
        &s["tasks"][3]["id"],
        json!({"revision":1,"status":"done"}),
        200,
    )
    .await;
    let end = state(&a, &t).await;
    assert_eq!(end["task_routines"][0]["status"], "finished");
    assert!(end["task_routines"][0]["task_id"].is_null());
    assert_eq!(
        end["task_routines"][0]["events"].as_array().unwrap().len(),
        3
    );
    assert_eq!(end["tasks"].as_array().unwrap().len(), 4);
}
#[tokio::test]
async fn tasklists_stop_preserves_open_work_and_checks_permission_group_and_latest_task() {
    let (a, t, _) = demo_with_admin().await;
    let plan = schedule(&a, &t).await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["tasks"])).await;
    let receptionist = demo_staff(&a, &t, "receptionist").await;
    call(&a, &limited, START, plan.clone(), 403).await;
    let actor = state(&a, &t).await["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["role"] == "clinician")
        .unwrap()
        .clone();
    let mut changed = plan.clone();
    changed["assignee_id"] = actor["id"].clone();
    call(&a, &t, START, changed, 422).await;
    let r = call(&a, &t, START, plan, 200).await;
    let mut stop = json!({"id":r["id"],"revision":1,"task_id":r["task_id"],"task_revision":1,"reason":"Process changed","confirm":true});
    call(&a, &receptionist, STOP, stop.clone(), 403).await;
    patch(
        &a,
        &t,
        &r["task_id"],
        json!({"revision":1,"comment":"Review"}),
        200,
    )
    .await;
    call(&a, &t, STOP, stop.clone(), 409).await;
    stop["task_revision"] = json!(2);
    let ended = call(&a, &t, STOP, stop, 200).await;
    assert_eq!(ended["status"], "stopped");
    assert_eq!(state(&a, &t).await["tasks"][1]["status"], "open");
    patch(
        &a,
        &t,
        &r["task_id"],
        json!({"revision":2,"status":"done"}),
        200,
    )
    .await;
    assert_eq!(state(&a, &t).await["tasks"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn tasklists_calendar_rejects_invalid_intervals_dates_times_and_discrepant_preview() {
    let (a, t, _) = demo_with_admin().await;
    let plan = schedule(&a, &t).await;
    for (key, value) in [
        ("time", json!("25:00")),
        ("pattern", json!("weekly")),
        ("until", json!("2028-01-30")),
        ("weekdays", json!([0])),
        ("every", json!(-1)),
        ("every", json!(i64::MAX)),
        ("pattern", json!("ordinal")),
    ] {
        let mut spec = plan["schedule"].clone();
        spec[key] = value;
        call(&a, &t, DATES, spec, 422).await;
    }
    let mut edit = plan.clone();
    edit["schedule"]["every"] = json!(2);
    call(&a, &t, START, edit, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(s["task_routines"], json!([]));
}
