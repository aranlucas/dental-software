use super::home_offices::office;
use super::implants::state;
use super::ortho::call;
use super::*;
const CLOCK: &str = "/api/workforce/clock";
const REPORT: &str = "/api/workforce/offices";
const CHANGE: &str = "/api/workforce/corrections";
const SAVE: &str = "/api/workforce/submit";
const VIEW: &str = "/api/workforce/view?from=2021-01-04&to=2021-01-10";
fn report() -> Value {
    json!({"from":"2021-01-04","to":"2021-01-10"})
}
fn selection(o: &Value) -> Value {
    json!({"id":o["id"],"revision":o["revision"]})
}
fn punch(action: &str, last: &Value) -> Value {
    json!({"request_id":format!("clock-office-{action}-entry-01"),"action":action,"entry_id":last["entry_id"],"revision":last["entry_revision"]})
}
async fn approve(a: &Router, t: &str, k: &str, r: &Value, status: u16) -> Value {
    call(
        a,
        t,
        &format!("/api/workforce/{k}/{}/review", r["id"]),
        json!({"revision":r["revision"],"status":"approved","note":"Reviewed"}),
        status,
    )
    .await
}
fn correction(id: &Value) -> Value {
    json!({"staff_id":id,"kind":"add","request_id":"clock-office-correction-101","start":"2021-01-04T08:00","end":"2021-01-04T17:00","reason":"Private payroll comment",
       "breaks":[{"start":"2021-01-04T10:00","end":"2021-01-04T10:15","paid":true},{"start":"2021-01-04T12:00","end":"2021-01-04T13:00","paid":false}]})
}
#[tokio::test]
async fn work_offices_preserve_the_punch_location_across_breaks_without_leaking_private_notes() {
    let (a, t, _) = demo_with_admin().await;
    let site = office(&a, &t, "WEST").await;
    let user = demo_staff(&a, &t, "clinician").await;
    let mut input = punch("in", &Value::Null);
    input["workplace"] = selection(&site);
    input["note"] = json!("Private note");
    let start = call(&a, &user, CLOCK, input.clone(), 201).await;
    assert_eq!(call(&a, &user, CLOCK, input, 200).await, start);
    assert_eq!(start["workplace"]["id"], site["id"]);
    let mut pause = punch("break", &start);
    pause["paid"] = json!(false);
    pause["workplace"] = Value::Null;
    call(&a, &user, CLOCK, pause.clone(), 422).await;
    pause.as_object_mut().unwrap().remove("workplace");
    let stop = call(&a, &user, CLOCK, pause, 201).await;
    let resume = call(&a, &user, CLOCK, punch("resume", &stop), 201).await;
    assert_eq!(stop["workplace"], start["workplace"]);
    let other = demo_staff(&a, &t, "receptionist").await;
    let overview = call(&a, &other, VIEW, Value::Null, 200).await;
    assert!(!overview.to_string().contains("Private note"));
    assert_eq!(overview["attendance"][0]["workplace"]["id"], site["id"]);
    let end = call(&a, &user, CLOCK, punch("out", &resume), 201).await;
    assert_eq!(end["workplace"], start["workplace"]);
    for token in [
        user,
        other,
        demo_staff(&a, &t, "read_only").await,
        demo_staff(&a, &t, "billing").await,
    ] {
        call(&a, &token, REPORT, report(), 403).await;
    }
    assert!(state(&a, &t).await.get("time_entries").is_none());
}
#[tokio::test]
async fn work_offices_split_scheduled_work_breaks_and_leave_by_site_and_recheck_approval() {
    let (a, t, _) = demo_with_admin().await;
    let first = office(&a, &t, "WEST").await;
    let second = office(&a, &t, "EAST").await;
    let user = demo_staff(&a, &t, "clinician").await;
    let id = call(&a, &user, "/api/auth/me", Value::Null, 200).await["id"].clone();
    let mut add = correction(&id);
    add["workplace"] = selection(&first);
    let proposed = call(&a, &user, CHANGE, add, 201).await;
    approve(&a, &t, "corrections", &proposed, 200).await;
    let leave=call(&a,&user,"/api/workforce/leave",json!({"staff_id":id,"request_id":"clock-leave-office-0201","from":"2021-01-05","to":"2021-01-06","category":"sick","paid_minutes_per_day":360,"workplace":selection(&second),"reason":"Private reason"}),201).await;
    approve(&a, &t, "leave", &leave, 200).await;
    call(&a,&t,"/api/workforce/shifts",json!({"staff_id":id,"request_id":"clock-shifts-office-0101","start":"2021-01-04T07:00","end":"2021-01-04T17:00","repeats":1,"job":"Reception","location":"Front desk","workplace":selection(&first)}),201).await;
    let summary = call(&a, &user, VIEW, Value::Null, 200).await["summary"].clone();
    assert_eq!(summary["entries"][0]["workplace"]["name"], first["name"]);
    assert_eq!(summary["leave"][0]["workplace"]["name"], second["name"]);
    let unapproved = call(&a, &t, REPORT, report(), 200).await;
    let rows = unapproved["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let actual = &rows[0];
    assert_eq!(actual["scheduled_seconds"], 36000);
    assert_eq!(actual["work_seconds"], 28800);
    assert_eq!(actual["unpaid_seconds"], 3600);
    assert_eq!(actual["paid_break_seconds"], 900);
    assert_eq!(actual["difference_seconds"], -7200);
    assert_eq!(actual["approved_seconds"], 0);
    assert_eq!(actual["unapproved_seconds"], 28800);
    assert_eq!(rows[1]["site_id"], second["id"]);
    assert_eq!(rows[2]["leave_seconds"], 21600);
    assert!(!unapproved.to_string().contains("Private"));
    assert!(!unapproved.to_string().contains("sick"));
    let card=call(&a,&user,SAVE,json!({"staff_id":id,"from":"2021-01-04","to":"2021-01-10","snapshot":summary,"confirm":true,"request_id":"clock-office-submit-2101"}),201).await;
    let path = format!("/api/workforce/periods/{}/review", card["id"]);
    call(&a,&t,&path,json!({"status":"approved","revision":1,"rate_cents":2200,"premium_rate_cents":3000,"premium_minutes":30,"confirm":true,"note":"Approve"}),200).await;
    let approved = call(&a, &t, REPORT, report(), 200).await;
    assert_eq!(approved["rows"][0]["approved_seconds"], 28800);
    assert_eq!(approved["rows"][2]["approved_seconds"], 21600);
    assert_eq!(approved["rows"][1]["unapproved_seconds"], 0);
    assert!(!approved.to_string().contains("rate_cents"));
    call(
        &a,
        &t,
        &path,
        json!({"status":"reopened","revision":2,"note":"Needs review"}),
        200,
    )
    .await;
    assert_eq!(call(&a, &t, REPORT, report(), 200).await, unapproved);
}
#[tokio::test]
async fn work_offices_corrections_keep_the_old_site_until_review_and_refuse_a_changed_destination()
{
    let (a, t, _) = demo_with_admin().await;
    let site = office(&a, &t, "NORTH").await;
    let id = call(&a, &t, "/api/auth/me", Value::Null, 200).await["id"].clone();
    let mut q = correction(&id);
    let first = call(&a, &t, CHANGE, q.clone(), 201).await;
    let entry = approve(&a, &t, "corrections", &first, 200).await;
    let older = call(&a, &t, VIEW, Value::Null, 200).await;
    assert!(older["summary"]["entries"][0].get("workplace").is_none());
    q["kind"] = json!("correct");
    q["revision"] = json!(1);
    q["entry_id"] = entry["result_entry_id"].clone();
    q["workplace"] = selection(&site);
    q["request_id"] = json!("clock-office-correction-102");
    let move_to = call(&a, &t, CHANGE, q.clone(), 201).await;
    assert_eq!(move_to["prior"]["workplace"], Value::Null);
    assert_eq!(
        call(&a, &t, REPORT, report(), 200).await["rows"][0]["site_id"],
        0
    );
    let leave=call(&a,&t,"/api/workforce/leave",json!({"staff_id":id,"request_id":"clock-leave-office-0201","from":"2021-01-05","to":"2021-01-06","category":"sick","paid_minutes_per_day":360,"workplace":selection(&site),"reason":"Private reason"}),201).await;
    let newer=call(&a,&t,"/api/office/sites",json!({"id":site["id"],"revision":site["revision"],"code":site["code"],"name":"Renamed North","active":true}),200).await;
    approve(&a, &t, "leave", &leave, 409).await;
    approve(&a, &t, "corrections", &move_to, 409).await;
    call(
        &a,
        &t,
        &format!("/api/workforce/corrections/{}/review", move_to["id"]),
        json!({"revision":1,"status":"declined","note":"Out of date"}),
        200,
    )
    .await;
    q["workplace"] = selection(&newer);
    q["request_id"] = json!("clock-office-correction-103");
    let final_change = call(&a, &t, CHANGE, q.clone(), 201).await;
    approve(&a, &t, "corrections", &final_change, 200).await;
    assert_eq!(
        call(&a, &t, REPORT, report(), 200).await["rows"][0]["site_id"],
        site["id"]
    );
    q["request_id"] = json!("clock-office-correction-104");
    q["revision"] = json!(2);
    q.as_object_mut().unwrap().remove("workplace");
    let keep = call(&a, &t, CHANGE, q.clone(), 201).await;
    assert_eq!(keep["proposed"]["workplace"]["name"], "Renamed North");
    approve(&a, &t, "corrections", &keep, 200).await;
    q["request_id"] = json!("clock-office-correction-105");
    q["revision"] = json!(3);
    q["workplace"] = Value::Null;
    let remove = call(&a, &t, CHANGE, q, 201).await;
    approve(&a, &t, "corrections", &remove, 200).await;
    assert_eq!(
        call(&a, &t, REPORT, report(), 200).await["rows"][0]["site_id"],
        0
    );
}
#[tokio::test]
async fn work_offices_cannot_inject_a_location_via_a_name_or_stale_office_revision() {
    let (a, t, _) = demo_with_admin().await;
    let site = office(&a, &t, "WEST").await;
    let mut p = punch("in", &Value::Null);
    p["workplace"] = json!({"id":site["id"],"revision":0});
    call(&a, &t, CLOCK, p.clone(), 409).await;
    p["workplace"] = json!({"name":"Fictional site","id":site["id"],"revision":site["revision"]});
    call(&a, &t, CLOCK, p, 422).await;
    let view = call(&a, &t, VIEW, Value::Null, 200).await;
    assert_eq!(view["current"], Value::Null);
    call(
        &a,
        &t,
        REPORT,
        json!({"from":"2021-01-04","to":"2021-05-01"}),
        422,
    )
    .await;
}
