use super::implants::state;
use super::ortho::call;
use super::*;
const SET: &str = "/api/workforce/rules/set";
const RULES: &str = "/api/workforce/rules";
const PREVIEW: &str = "/api/workforce/rules/preview";
const CHANGES: &str = "/api/workforce/corrections";
fn rates() -> Value {
    json!({"rate_cents":2000,"daily_minutes":480,"weekly_minutes":1200,"overtime_cents":3000,"week_start":1,
   "early_minutes":420,"late_minutes":1020,"differential_cents":4000,"weekend_cents":3500})
}
fn rule(id: i64, prior: &Value, suffix: &str) -> Value {
    json!({"staff_id":id,"previous_id":prior["id"],"active":true,"request_id":format!("time-rule-request-{suffix}"),"confirm":true,"reason":"Private admin note","rates":rates()})
}
async fn save(a: &Router, t: &str, body: Value) -> Value {
    let row = call(a, t, SET, body.clone(), 201).await;
    assert_eq!(call(a, t, SET, body, 200).await, row);
    row
}
async fn who(a: &Router, t: &str) -> i64 {
    call(a, t, "/api/auth/me", Value::Null, 200).await["id"]
        .as_i64()
        .unwrap()
}
fn request(id: i64, from: &str, to: &str, breaks: Value) -> Value {
    json!({"kind":"add","staff_id":id,"start":from,"end":to,"breaks":breaks,"reason":"Restore shift from written log","request_id":format!("add-shift-{}",from.replace(':',"-"))})
}
async fn work(a: &Router, t: &str, v: Value) {
    let r = call(a, t, CHANGES, v, 201).await;
    call(
        a,
        t,
        &format!("{CHANGES}/{}/review", r["id"]),
        json!({"status":"approved","revision":1,"note":"Checked"}),
        200,
    )
    .await;
}
async fn card(a: &Router, t: &str, from: &str, to: &str) -> Value {
    let view = call(
        a,
        t,
        &format!("/api/workforce/view?from={from}&to={to}"),
        Value::Null,
        200,
    )
    .await;
    call(a,t,"/api/workforce/submit",json!({"from":from,"to":to,"staff_id":view["staff_id"],"request_id":format!("submit-card-{from}"),"snapshot":view["summary"],"confirm":true}),201).await
}
fn review(c: &Value) -> String {
    format!("/api/workforce/periods/{}/review", c["id"])
}
fn approve(q: &Value) -> Value {
    json!({"status":"approved","confirm":true,"note":"Reviewed totals","revision":1,"rule_stamp":q["stamp"]})
}
fn pick(card: &Value) -> Value {
    json!({"id":card["id"],"revision":card["revision"]})
}

#[tokio::test]
async fn time_rules_carry_earlier_week_hours_count_each_second_once_and_lock_the_input_days() {
    let (a, t, _) = demo_with_admin().await;
    let token = demo_staff(&a, &t, "clinician").await;
    let id = who(&a, &token).await;
    let default = save(&a, &t, rule(0, &Value::Null, "default")).await;
    work(
        &a,
        &t,
        request(id, "2021-01-04T08:00", "2021-01-04T16:00", json!([])),
    )
    .await;
    work(
        &a,
        &t,
        request(
            id,
            "2021-01-06T06:00",
            "2021-01-06T19:00",
            json!([
              {"start":"2021-01-06T08:00","end":"2021-01-06T08:15","paid":true},
              {"start":"2021-01-06T12:00","end":"2021-01-06T13:00","paid":false}
            ]),
        ),
    )
    .await;
    work(
        &a,
        &t,
        request(id, "2021-01-09T06:00", "2021-01-09T09:00", json!([])),
    )
    .await;
    let leave=call(&a,&token,"/api/workforce/leave",json!({"staff_id":id,"from":"2021-01-07","to":"2021-01-07","reason":"Time off","category":"holiday","paid_minutes_per_day":120,"request_id":"leave-holiday-2021-1"}),201).await;
    call(
        &a,
        &t,
        &format!("/api/workforce/leave/{}/review", leave["id"]),
        json!({"status":"approved","revision":1,"note":"Checked"}),
        200,
    )
    .await;
    let c = card(&a, &token, "2021-01-06", "2021-01-10").await;
    let first = call(&a, &t, PREVIEW, pick(&c), 200).await;
    assert_eq!(first["prior_work_seconds"], 8 * 3600);
    work(
        &a,
        &t,
        request(id, "2021-01-05T08:00", "2021-01-05T16:00", json!([])),
    )
    .await;
    call(&a, &t, &review(&c), approve(&first), 409).await;
    let q = call(&a, &t, PREVIEW, pick(&c), 200).await;
    assert_eq!(q["rule_id"], default["id"]);
    assert_eq!(q["prior_work_seconds"], 16 * 3600);
    assert_eq!(q["estimated_cents"], 51000);
    assert_eq!(
        q["amounts"],
        json!({
          "ordinary_seconds":3*3600,"overtime_seconds":6*3600,"differential_seconds":4*3600,
          "weekend_seconds":2*3600,"paid_leave_seconds":2*3600,"qualifying_weekly_seconds":11*3600,
          "qualifying_daily_seconds":4*3600,"multiple_seconds":5*3600
        })
    );
    assert_eq!(q["days"][1]["week_work_seconds"], 31 * 3600);
    let mut manual = approve(&q);
    manual["premium_minutes"] = json!(1);
    call(&a, &t, &review(&c), manual, 422).await;
    let confirmed = call(&a, &t, &review(&c), approve(&q), 200).await;
    assert_eq!(confirmed["estimate"], q);
    let extra = request(id, "2021-01-05T17:00", "2021-01-05T18:00", json!([]));
    call(&a, &t, CHANGES, extra.clone(), 409).await;
    let own = call(
        &a,
        &token,
        "/api/workforce/view?from=2021-01-06&to=2021-01-10",
        Value::Null,
        200,
    )
    .await;
    assert!(!own.to_string().contains("Private admin note"));
    let reopened = call(
        &a,
        &t,
        &review(&c),
        json!({"status":"reopened","revision":2,"note":"Additional shift"}),
        200,
    )
    .await;
    assert_eq!(reopened["estimate"], q);
    work(&a, &t, extra).await;
}
#[tokio::test]
async fn time_rules_personal_override_replaces_a_default_and_retires_without_rewriting_cards() {
    let (a, t, _) = demo_with_admin().await;
    let id = who(&a, &t).await;
    let default = save(&a, &t, rule(0, &Value::Null, "base")).await;
    work(
        &a,
        &t,
        request(id, "2021-01-08T16:00", "2021-01-09T08:00", json!([])),
    )
    .await;
    let c = card(&a, &t, "2021-01-08", "2021-01-09").await;
    let q = call(&a, &t, PREVIEW, pick(&c), 200).await;
    assert_eq!(q["amounts"]["differential_seconds"], 14 * 3600);
    assert_eq!(q["amounts"]["weekend_seconds"], 3600);
    assert_eq!(q["amounts"]["ordinary_seconds"], 3600);
    let mut personal = rule(id, &Value::Null, "personal");
    personal["rates"] = json!({"rate_cents":2512,"daily_minutes":0,"weekly_minutes":0,"overtime_cents":0,"week_start":7,"early_minutes":0,"late_minutes":1440,"differential_cents":0,"weekend_cents":0});
    let active = save(&a, &t, personal).await;
    call(&a, &t, &review(&c), approve(&q), 409).await;
    let p = call(&a, &t, PREVIEW, pick(&c), 200).await;
    assert_eq!(p["premium_seconds"], 0);
    assert_eq!(p["estimated_cents"], 16 * 2512);
    let mut retire = rule(id, &active, "retire");
    retire["rates"] = Value::Null;
    retire["active"] = json!(false);
    save(&a, &t, retire).await;
    call(&a, &t, &review(&c), approve(&p), 409).await;
    let actual = call(&a, &t, PREVIEW, pick(&c), 200).await;
    assert_eq!(actual["rule_id"], default["id"]);
    call(&a, &t, &review(&c), approve(&actual), 200).await;
    let mut change = rule(0, &default, "future");
    change["rates"]["weekend_cents"] = json!(4001);
    save(&a, &t, change).await;
    let view = call(
        &a,
        &t,
        "/api/workforce/view?from=2021-01-08&to=2021-01-09",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(view["periods"][0]["estimate"], actual);
}
#[tokio::test]
async fn time_rules_protect_private_rates_validate_limits_and_reject_stale_edits() {
    let (a, t, _) = demo_with_admin().await;
    let v = rule(0, &Value::Null, "demo");
    let user = demo_staff(&a, &t, "receptionist").await;
    for person in [
        user,
        demo_staff(&a, &t, "read_only").await,
        demo_staff(&a, &t, "billing").await,
        demo_staff(&a, &t, "clinician").await,
    ] {
        call(&a, &person, RULES, json!({}), 403).await;
        call(&a, &person, SET, v.clone(), 403).await;
        call(&a, &person, PREVIEW, json!({"id":123,"revision":1}), 403).await;
    }
    for (k, n) in [
        ("rate_cents", 100_000_001),
        ("overtime_cents", 0),
        ("weekly_minutes", 10081),
        ("week_start", 8),
        ("early_minutes", 1030),
        ("late_minutes", 300),
        ("extra", 12),
        ("weekend_cents", 1999),
    ] {
        let mut invalid = v.clone();
        invalid["rates"][k] = json!(n);
        call(&a, &t, SET, invalid, 422).await;
    }
    assert_eq!(
        call(&a, &t, RULES, json!({}), 200).await["history"],
        json!([])
    );
    save(&a, &t, v).await;
    call(&a, &t, SET, rule(0, &Value::Null, "again"), 409).await;
    assert!(state(&a, &t).await.get("staff_time_rules").is_none());
}
#[tokio::test]
async fn time_rules_split_seconds_at_thresholds_week_rollovers_and_rate_ties() {
    let (a, t, _) = demo_with_admin().await;
    let id = who(&a, &t).await;
    let mut body = rule(0, &Value::Null, "seconds");
    body["rates"]["daily_minutes"] = json!(1);
    body["rates"]["weekly_minutes"] = json!(1);
    body["rates"]["weekend_cents"] = json!(3000);
    body["rates"]["differential_cents"] = json!(3000);
    save(&a, &t, body).await;
    work(
        &a,
        &t,
        request(id, "2021-01-10T06:59:30", "2021-01-10T07:00:15", json!([])),
    )
    .await;
    work(
        &a,
        &t,
        request(id, "2021-01-10T07:10:00", "2021-01-10T07:10:45", json!([])),
    )
    .await;
    work(
        &a,
        &t,
        request(id, "2021-01-11T06:59:30", "2021-01-11T07:00:15", json!([])),
    )
    .await;
    let c = card(&a, &t, "2021-01-04", "2021-01-12").await;
    let q = call(&a, &t, PREVIEW, pick(&c), 200).await;
    assert_eq!(q["amounts"]["weekend_seconds"], 60);
    assert_eq!(q["amounts"]["overtime_seconds"], 30);
    assert_eq!(q["amounts"]["differential_seconds"], 30);
    assert_eq!(q["amounts"]["ordinary_seconds"], 15);
    assert_eq!(q["estimated_cents"], 108);
}
