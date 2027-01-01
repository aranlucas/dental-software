use super::*;
use chrono::Duration;
const PREVIEW: &str = "/api/booking/preview";
const ISSUE: &str = "/api/portal/issue";
const RESPOND: &str = "/api/portal/action";
fn date_in(days: i64) -> String {
    (Local::now().date_naive() + Duration::days(days)).to_string()
}
fn plan() -> Value {
    json!({"mode":"new","provider":"Dr. Morgan","operatory":"Room 1","from":date_in(4),"through":date_in(5),"daily_start":"08:00","daily_end":"10:00","duration":30,"step":30,"lead_hours":1,"weekdays":[0,1,2,3,4,5,6],"cancel":false,"label":"Continuing care"})
}
async fn post(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
async fn state(app: &Router, t: &str) -> Value {
    authenticated_request(app, t, "GET", "/api/state", Value::Null)
        .await
        .1
}
async fn package(app: &Router, t: &str, plan: Value, selected: Value) -> Value {
    let summary = post(app, t, PREVIEW, json!({"patient_id":1,"plan":plan}), 200).await;
    json!({"patient_id":1,"form_ids":[],"show_balance":false,"booking":{"plan":plan,"expected":summary,"selected":selected,"confirm":true}})
}
async fn session(app: &Router, t: &str, plan: Value, selected: Value) -> (String, Value) {
    let invite = package(app, t, plan, selected).await;
    let pass = post(app, t, ISSUE, invite, 200).await;
    let (s, v) = request(
        app,
        "POST",
        "/api/portal/enter",
        json!({"pass":pass["pass"]}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    (v["token"].as_str().unwrap().into(), v["view"].clone())
}
fn choose(view: &Value, n: usize) -> Value {
    let slot = &view["booking"]["slots"][n];
    json!({"action":"booking","choice":view["booking"]["mode"],"index":slot["index"],"start":slot["start"],"confirm":true})
}
async fn block(app: &Router, t: &str, start: &str, end: &str) {
    post(app,t,"/api/appointments",json!({"patient_id":4,"start":start,"end":end,"provider":"Dr. Morgan","operatory":"Room 1","reason":"Staff only"}),201).await;
}
#[tokio::test]
async fn staff_choices_are_scoped_and_rechecked_and_taken_times_do_not_consume_invitation() {
    let (app, t, _) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let bill = demo_staff(&app, &t, "billing").await;
    post(
        &app,
        &bill,
        PREVIEW,
        json!({"patient_id":1,"plan":plan()}),
        403,
    )
    .await;
    let mut pass = package(&app, &desk, plan(), json!([0, 5])).await;
    assert_eq!(
        pass["booking"]["expected"]["slots"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    pass["booking"]["expected"]["slots"][0]["start"] = json!("2099-01-01T01:00");
    post(&app, &desk, ISSUE, pass, 409).await;
    let (token, view) = session(&app, &desk, plan(), json!([0, 5])).await;
    let choices = &view["booking"]["slots"];
    assert_eq!(choices.as_array().unwrap().len(), 2);
    for hidden in [
        "patient_id",
        "procedure_ids",
        "operatory",
        "revision",
        "source_id",
        "Jamie",
    ] {
        assert!(!view["booking"].to_string().contains(hidden));
    }
    let mut invalid = choose(&view, 0);
    invalid["index"] = json!(7);
    post(&app, &token, RESPOND, invalid, 409).await;
    block(
        &app,
        &t,
        choices[0]["start"].as_str().unwrap(),
        choices[0]["end"].as_str().unwrap(),
    )
    .await;
    post(&app, &token, RESPOND, choose(&view, 0), 409).await;
    let fresh = post(&app, &token, RESPOND, json!({"action":"refresh"}), 200).await;
    assert_eq!(fresh["booking"]["slots"].as_array().unwrap().len(), 1);
    assert_eq!(fresh["booking"]["slots"][0]["index"], 1);
    let result = post(&app, &token, RESPOND, choose(&fresh, 0), 200).await;
    assert!(result["booking"].is_null());
    post(&app, &token, RESPOND, choose(&view, 1), 409).await;
    let s = state(&app, &t).await;
    assert_eq!(s["appointments"][5]["confirmation"], "confirmed");
    assert_eq!(s["appointments"][5]["start"], choices[1]["start"]);
    let messages = s["communications"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        s["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|task| task["patient_id"] == 1 && task["id"] == messages[0]["task_id"])
            .count(),
        1
    );

    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn patient_recall_booking_moves_and_cancellation_preserve_attached_services_and_return_recall()
 {
    let (app, t, _) = demo_with_admin().await;
    let r=post(&app,&t,"/api/recalls",json!({"kind":"Private recall type","patient_id":1,"procedure_ids":[3],"due_date":date_in(4)}),201).await;
    let mut p = plan();
    p["mode"] = json!("recall");
    p["source_id"] = r["id"].clone();
    post(&app, &t, PREVIEW, json!({"patient_id":4,"plan":p}), 422).await;
    let (token, view) = session(&app, &t, p, json!([1, 2])).await;
    assert!(!view.to_string().contains("Private recall type"));
    post(&app, &token, RESPOND, choose(&view, 0), 200).await;
    let s = state(&app, &t).await;
    let a = &s["appointments"][4];
    assert_eq!(a["recall_id"], r["id"]);
    assert_eq!(a["procedure_ids"], json!([3]));
    assert_eq!(s["recalls"][0]["appointment_id"], a["id"]);
    let mut change = plan();
    change["mode"] = json!("move");
    change["source_id"] = a["id"].clone();
    let (token, view) = session(&app, &t, change.clone(), json!([0, 1])).await;
    assert_eq!(view["booking"]["current"]["start"], a["start"]);
    let mut cancel =
        json!({"action":"booking","choice":"cancel","start":a["start"],"confirm":true});
    post(&app, &token, RESPOND, cancel.clone(), 409).await;
    post(&app, &token, RESPOND, choose(&view, 0), 200).await;
    let s = state(&app, &t).await;
    let moved = &s["appointments"][4];
    assert_eq!(moved["id"], a["id"]);
    assert_eq!(moved["start"], view["booking"]["slots"][0]["start"]);
    assert_eq!(moved["confirmation"], "confirmed");
    assert_eq!(moved["procedure_ids"], a["procedure_ids"]);
    change["mode"] = json!("cancel");
    change["cancel"] = json!(true);
    let (token, _) = session(&app, &t, change, json!([])).await;
    post(&app, &token, RESPOND, cancel.clone(), 409).await;
    cancel["start"] = moved["start"].clone();
    post(&app, &token, RESPOND, cancel, 200).await;
    let final_state = state(&app, &t).await;
    assert_eq!(final_state["appointments"][4]["status"], "cancelled");
    assert_eq!(final_state["recalls"][0]["status"], "due");
    assert!(final_state["recalls"][0]["appointment_id"].is_null());
    assert_eq!(final_state["recalls"][0]["procedure_ids"], json!([3]));
    assert_eq!(final_state["procedures"][0]["status"], "planned");
    assert_eq!(final_state["ledger"], json!([]));
    assert_eq!(final_state["communications"].as_array().unwrap().len(), 3);
}
#[tokio::test]
async fn protected_notice_period_stale_recall_and_staff_changes_suppress_out_of_date_offers() {
    let (app, t, _) = demo_with_admin().await;
    let r = post(
        &app,
        &t,
        "/api/recalls",
        json!({"kind":"Maintenance","patient_id":1,"due_date":date_in(4)}),
        201,
    )
    .await;
    let mut p = plan();
    p["mode"] = json!("recall");
    p["source_id"] = r["id"].clone();
    p["from"] = json!(date_in(3));
    post(&app, &t, PREVIEW, json!({"patient_id":1,"plan":p}), 409).await;
    p["from"] = json!(date_in(4));
    let (token, view) = session(&app, &t, p, json!([0, 2])).await;
    let (s, _) = authenticated_request(
        &app,
        &t,
        "PUT",
        &format!("/api/recalls/{}", r["id"]),
        json!({"revision":1,"status":"disabled"}),
    )
    .await;
    assert_eq!(s, 200);
    post(&app, &token, RESPOND, choose(&view, 0), 409).await;
    let refresh = post(&app, &token, RESPOND, json!({"action":"refresh"}), 200).await;
    assert_eq!(refresh["booking"]["unavailable"], true);
    let a=post(&app,&t,"/api/appointments",json!({"patient_id":1,"start":format!("{}T15:00",date_in(2)),"end":format!("{}T15:30",date_in(2))}),201).await;
    let mut change = plan();
    change["mode"] = json!("move");
    change["source_id"] = a["id"].clone();
    change["lead_hours"] = json!(96);
    post(
        &app,
        &t,
        PREVIEW,
        json!({"patient_id":1,"plan":change}),
        409,
    )
    .await;
    change["lead_hours"] = json!(0);
    let (token, view) = session(&app, &t, change, json!([1, 2])).await;
    post(
        &app,
        &t,
        &format!("/api/appointments/{}/edit", a["id"]),
        json!({"expected_appointment":a,"reason":"Revised by staff"}),
        200,
    )
    .await;
    post(&app, &token, RESPOND, choose(&view, 1), 409).await;
    let s = state(&app, &t).await;
    assert_eq!(s["appointments"][4]["start"], a["start"]);
    assert_eq!(s["communications"], json!([]));
}
