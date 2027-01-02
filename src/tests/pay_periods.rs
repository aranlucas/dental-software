use super::implants::state;
use super::ortho::call;
use super::*;
const REVIEW: &str = "/api/workforce/periods/review";
const SAVE: &str = "/api/workforce/periods/publish";
const TEAM: &str = "/api/workforce/periods/team";
const SUBMIT: &str = "/api/workforce/submit";
const VIEW: &str = "/api/workforce/view?from=2021-01-04&to=2021-01-10";
const CHANGE: &str = "/api/workforce/corrections";
fn weekly() -> Value {
    json!({"operation":"publish","from":"2021-01-04","count":3,"cycle":"weekly","after":6,"weekend":"next"})
}
fn remove(p: &Value, rest: bool) -> Value {
    json!({"operation":"withdraw","series_id":p["series_id"],"number":p["number"],"remaining":rest})
}
async fn request(a: &Router, t: &str, d: &Value, id: &str) -> Value {
    let v = call(a, t, REVIEW, d.clone(), 200).await;
    json!({"request_id":format!("pay-calendar-review-{id}"),"draft":d,"stamp":v["stamp"],"reason":"Calendar note for administrators","confirm":true})
}
async fn publish(a: &Router, t: &str, d: &Value, id: &str) -> Value {
    let payload = request(a, t, d, id).await;
    let saved = call(a, t, SAVE, payload.clone(), 201).await;
    assert_eq!(saved, call(a, t, SAVE, payload, 200).await);
    saved
}
async fn roster(a: &Router, t: &str, period: &Value) -> Value {
    call(a, t, TEAM, json!({"period":period}), 200).await
}
async fn entered(a: &Router, t: &str, user: &str) -> (Value, Value) {
    let id = call(a, user, "/api/auth/me", Value::Null, 200).await["id"].clone();
    let change=call(a,user,CHANGE,json!({"staff_id":id,"request_id":"paywork-missed-0110","kind":"add","start":"2021-01-04T08:00","end":"2021-01-04T15:00","breaks":[],"reason":"Private shift note"}),201).await;
    call(
        a,
        t,
        &format!("{CHANGE}/{}/review", change["id"]),
        json!({"status":"approved","revision":1,"note":"Reviewed"}),
        200,
    )
    .await;
    let s = call(a, user, VIEW, Value::Null, 200).await;
    (id, s["summary"].clone())
}
fn submit(id: &Value, s: &Value, part: &Value) -> Value {
    json!({"staff_id":id,"from":"2021-01-04","to":"2021-01-10","request_id":"card-submit-week-0001","snapshot":s,"pay_period":part,"confirm":true})
}
#[tokio::test]
async fn pay_periods_preview_generates_reviewable_weeks_month_boundaries_and_weekend_adjustments() {
    let (a, t, _) = demo_with_admin().await;
    let mut d = weekly();
    let v = call(&a, &t, REVIEW, d.clone(), 200).await;
    assert_eq!(v["dates"][0]["to"], "2021-01-10");
    assert_eq!(v["dates"][0]["pay_date"], "2021-01-18");
    assert_eq!(v["dates"][0]["adjusted"], true);
    d["weekend"] = json!("previous");
    assert_eq!(
        call(&a, &t, REVIEW, d.clone(), 200).await["dates"][0]["pay_date"],
        "2021-01-15"
    );
    d["cycle"] = json!("biweekly");
    assert_eq!(
        call(&a, &t, REVIEW, d.clone(), 200).await["dates"][1]["from"],
        "2021-01-18"
    );
    d["cycle"] = json!("monthly");
    call(&a, &t, REVIEW, d.clone(), 422).await;
    d["from"] = json!("2024-02-01");
    assert_eq!(
        call(&a, &t, REVIEW, d.clone(), 200).await["dates"][0]["to"],
        "2024-02-29"
    );
    d["cycle"] = json!("twice_monthly");
    d["split_day"] = json!(15);
    let twice = call(&a, &t, REVIEW, d.clone(), 200).await;
    assert_eq!(twice["dates"][0]["to"], "2024-02-15");
    assert_eq!(twice["dates"][1]["to"], "2024-02-29");
    assert_eq!(twice["dates"][2]["from"], "2024-03-01");
    assert_eq!(roster(&a, &t, &Value::Null).await["periods"], json!([]));
    d["from"] = json!("2024-02-02");
    call(&a, &t, REVIEW, d, 422).await;
    for (k, v) in [
        ("count", json!(54)),
        ("cycle", json!("unsupported")),
        ("after", json!(-1)),
        ("weekend", json!("bad")),
        ("from", json!("9999-12-31")),
    ] {
        let mut d = weekly();
        d[k] = v;
        call(&a, &t, REVIEW, d, 422).await;
    }
}
#[tokio::test]
async fn pay_periods_show_only_dates_to_staff_and_protect_overlapping_active_cards() {
    let (a, t, _) = demo_with_admin().await;
    let user = demo_staff(&a, &t, "receptionist").await;
    let d = weekly();
    let body = request(&a, &t, &d, "one").await;
    for role in [
        &user,
        &demo_staff(&a, &t, "read_only").await,
        &demo_staff(&a, &t, "billing").await,
        &demo_staff(&a, &t, "clinician").await,
    ] {
        call(&a, role, TEAM, json!({}), 403).await;
        call(&a, role, REVIEW, d.clone(), 403).await;
        call(&a, role, SAVE, body.clone(), 403).await;
    }
    publish(&a, &t, &d, "one").await;
    call(&a, &t, REVIEW, d, 409).await;
    let data = call(&a, &user, VIEW, Value::Null, 200).await;
    let part = &data["pay_calendar"][0];
    assert_eq!(part["pay_date"], "2021-01-18");
    assert!(!data.to_string().contains("Calendar note"));
    assert!(state(&a, &t).await.get("pay_period_series").is_none());
    let (id, s) = entered(&a, &t, &user).await;
    let check = roster(&a, &t, part).await;
    let member = |x: &Value| {
        x["team"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["staff_id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(member(&check)["status"], "ready");
    assert_eq!(member(&check)["work_seconds"], 25200);
    assert!(!check.to_string().contains("Private shift"));
    let stale = request(&a, &t, &remove(part, false), "remove").await;
    let mut wrong = part.clone();
    wrong["pay_date"] = json!("2021-01-19");
    call(&a, &user, SUBMIT, submit(&id, &s, &wrong), 409).await;
    let card = call(&a, &user, SUBMIT, submit(&id, &s, part), 201).await;
    assert_eq!(card["pay_period"], *part);
    let team = roster(&a, &t, part).await;
    assert_eq!(member(&team)["status"], "submitted");
    call(&a, &t, SAVE, stale, 409).await;
    let blocked = request(&a, &t, &remove(part, false), "block").await;
    call(&a, &t, SAVE, blocked, 409).await;
    publish(&a, &t, &remove(&data["pay_calendar"][1], true), "later").await;
    assert_eq!(roster(&a, &t, &Value::Null).await["periods"], json!([part]));
    let reply = format!("/api/workforce/periods/{}/review", card["id"]);
    call(&a,&t,&reply,json!({"status":"approved","revision":1,"rate_cents":2000,"premium_minutes":0,"premium_rate_cents":0,"confirm":true,"note":"Reviewed"}),200).await;
    assert_eq!(member(&roster(&a, &t, part).await)["status"], "approved");
    call(
        &a,
        &t,
        &reply,
        json!({"status":"reopened","revision":2,"note":"Correction"}),
        200,
    )
    .await;
    assert_eq!(member(&roster(&a, &t, part).await)["status"], "reopened");
    publish(&a, &t, &remove(part, false), "unlocked").await;
    let mut invalid = submit(&id, &s, part);
    invalid["request_id"] = json!("submit-stale-00002");
    call(&a, &user, SUBMIT, invalid, 409).await;
}
#[tokio::test]
async fn pay_periods_publish_compares_misaligned_and_new_cards_without_altering_manual_dates() {
    let (a, t, _) = demo_with_admin().await;
    let user = demo_staff(&a, &t, "clinician").await;
    let (id, s) = entered(&a, &t, &user).await;
    let mut d = weekly();
    d["from"] = json!("2021-01-05");
    let stale = request(&a, &t, &d, "stale").await;
    let original = call(&a, &user, SUBMIT, submit(&id, &s, &Value::Null), 201).await;
    call(&a, &t, SAVE, stale, 409).await;
    let mut payload = request(&a, &t, &d, "check").await;
    call(&a, &t, SAVE, payload.clone(), 422).await;
    payload["acknowledge_cards"] = json!(true);
    let saved = call(&a, &t, SAVE, payload, 201).await;
    assert_eq!(saved["overlaps"][0]["id"], original["id"]);
    let dates = call(&a, &user, VIEW, Value::Null, 200).await;
    assert_eq!(dates["periods"][0], original);
    let check = roster(&a, &t, &dates["pay_calendar"][0]).await;
    let member = check["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["staff_id"] == id)
        .unwrap();
    assert_eq!(member["status"], "other_dates");
    assert_eq!(member["cards"][0]["from"], "2021-01-04");
    let remove_one = remove(&dates["pay_calendar"][1], false);
    let later = request(
        &a,
        &t,
        &remove(&dates["pay_calendar"][1], true),
        "stale-remove",
    )
    .await;
    publish(&a, &t, &remove_one, "one").await;
    call(&a, &t, SAVE, later, 409).await;
    assert_eq!(
        roster(&a, &t, &Value::Null).await["periods"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
#[tokio::test]
async fn pay_periods_short_payrolls_use_exact_dates_or_the_first_selected_weekday_after_period_end()
{
    let (a, t, _) = demo_with_admin().await;
    let mut d = weekly();
    d["pay_weekday"] = json!(7);
    call(&a, &t, REVIEW, d.clone(), 422).await;
    d["after"] = json!(0);
    d["weekend"] = json!("keep");
    assert_eq!(
        call(&a, &t, REVIEW, d.clone(), 200).await["dates"][0]["pay_date"],
        "2021-01-17"
    );
    d["pay_weekday"] = json!(1);
    assert_eq!(
        call(&a, &t, REVIEW, d.clone(), 200).await["dates"][0]["pay_date"],
        "2021-01-11"
    );
    d["pay_weekday"] = json!(8);
    call(&a, &t, REVIEW, d, 422).await;
    let mut one = json!({"operation":"publish","cycle":"single","from":"2021-01-03","to":"2021-01-05","pay_date":"2021-01-04"});
    call(&a, &t, REVIEW, one.clone(), 422).await;
    one["pay_date"] = json!("2021-01-08");
    assert_eq!(
        publish(&a, &t, &one, "custom").await["dates"][0]["pay_date"],
        "2021-01-08"
    );
    call(&a, &t, REVIEW, weekly(), 409).await;
}
