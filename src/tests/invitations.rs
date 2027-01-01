use super::departures::{card, finish, step};
use super::feedback::*;
use super::implants::state;
use super::ortho::call;
use super::portal::act;
use super::portal_accounts::open;
use super::*;

const RULE: &str = "/api/feedback/rule";
const CHOICE: &str = "/api/feedback/preference";
const REPORT: &str = "/api/feedback/invitations";
fn policy(f: &Value) -> Value {
    json!({"edition_id":f["id"],"last_id":null,"enabled":true,"delay_minutes":0,"interval_days":60,"days_open":7,"reason":"Fictional visits","request_id":"invitation-rules-test","confirm":true})
}
fn preference() -> Value {
    json!({"patient_id":1,"name":"Alex Rivera","status":"allowed","note":"Patient requested this","confirm":true})
}
async fn checkout(a: &Router, t: &str) -> Value {
    let visit = attended(a, t).await;
    step(a, t, "take").await;
    let input = finish(&card(a, t).await);
    let result = call(a, t, "/api/departures/update", input.clone(), 200).await;
    assert_eq!(
        result,
        call(a, t, "/api/departures/update", input, 200).await
    );
    visit
}
async fn setup(a: &Router, t: &str, delay: i64) -> (Value, Value) {
    let f = call(a, t, EDITION, template("visit"), 200).await;
    let mut input = policy(&f);
    input["delay_minutes"] = json!(delay);
    let r = call(a, t, RULE, input, 200).await;
    call(a, t, CHOICE, preference(), 200).await;
    (f, r)
}
async fn patient(a: &Router, t: &str, pid: i64) -> (String, Value) {
    open(
        a,
        t,
        json!({"patient_id":pid,"form_ids":[],"show_balance":false}),
    )
    .await
}
fn submit(v: &Value) -> Value {
    let mut data = answers();
    data["action"] = json!("answer_survey");
    data["followup"] = json!(true);
    data["key"] = v["surveys"]["entries"][0]["key"].clone();
    data
}
#[tokio::test]
async fn invitations_use_selected_personal_pass_cannot_cross_charts_or_duplicate_responses() {
    let (a, t, _) = demo_with_admin().await;
    let (f, _) = setup(&a, &t, 0).await;
    let (early, _) = patient(&a, &t, 1).await;
    let visit = checkout(&a, &t).await;
    let before = act(&a, &early, json!({"action":"refresh"}), 200).await;
    assert_eq!(before["surveys"]["entries"], json!([]));
    assert_eq!(
        state(&a, &t).await["survey_invitations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let (u, v) = patient(&a, &t, 1).await;
    let entry = &v["surveys"]["entries"][0];
    assert_eq!(entry["name"], f["name"]);
    for k in [
        "visit",
        "id",
        "rule_id",
        "appointment_id",
        "survey_id",
        "patient_id",
        "note",
        "settings",
    ] {
        assert!(entry.get(k).is_none())
    }
    let post = submit(&v);
    let (other, x) = patient(&a, &t, 4).await;
    assert!(x["surveys"].is_null());
    act(&a, &other, post.clone(), 409).await;
    let mut bad = post.clone();
    bad["answers"][0] = json!(7);
    act(&a, &u, bad, 422).await;
    let (manual, _, _) = start(&a, &t, linked(&f, &visit)).await;
    let saved = act(&a, &u, post.clone(), 200).await;
    assert_eq!(saved["surveys"]["entries"], json!([]));
    call(&a, &manual, ACT, json!({"action":"refresh"}), 401).await;
    act(&a, &u, post, 409).await;
    call(&a, &t, ISSUE, linked(&f, &visit), 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["visit_feedback"][0]["followup"], true);
    assert_eq!(s["survey_decisions"][0]["choice"], "answered");
    assert_eq!(
        call(&a, &t, REPORT, Value::Null, 200).await["entries"][0]["stage"],
        "completed"
    );
}
#[tokio::test]
async fn invitations_decline_or_permanent_stop_ends_other_pass_and_blocks_future_linked_access() {
    let (a, t, _) = demo_with_admin().await;
    let (f, _) = setup(&a, &t, 0).await;
    let visit = checkout(&a, &t).await;
    let (u, v) = patient(&a, &t, 1).await;
    let mut additional = template("visit");
    additional["name"] = json!("A different survey");
    additional["request_id"] = json!("new-survey-name-for-manual");
    let second = call(&a, &t, EDITION, additional, 200).await;
    let (manual, _, _) = start(&a, &t, linked(&second, &visit)).await;
    let decline =
        json!({"action":"decline_survey","key":v["surveys"]["entries"][0]["key"],"confirm":true});
    act(&a, &u, decline, 200).await;
    call(&a, &t, ISSUE, linked(&f, &visit), 409).await;
    act(&a, &u, submit(&v), 409).await;
    let stop = json!({"action":"stop_surveys","key":v["surveys"]["key"],"confirm":true});
    let result = act(&a, &u, stop.clone(), 200).await;
    assert_eq!(result["surveys"]["status"], "stopped");
    act(&a, &u, stop, 409).await;
    call(&a, &manual, ACT, json!({"action":"refresh"}), 401).await;
    call(&a, &t, ISSUE, linked(&second, &visit), 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["visit_feedback"], json!([]));
    let desk = demo_staff(&a, &t, "receptionist").await;
    assert_eq!(state(&a, &desk).await["survey_preferences"], json!([]));
    call(&a, &desk, REPORT, Value::Null, 403).await;
    call(&a, &desk, CHOICE, preference(), 403).await;
    assert_eq!(
        call(&a, &desk, WORK, Value::Null, 200).await["stopped"],
        json!([1])
    );
}
#[tokio::test]
async fn invitations_respect_delay_fresh_rule_and_reopened_checkout() {
    let (a, t, _) = demo_with_admin().await;
    let (f, r) = setup(&a, &t, 60).await;
    checkout(&a, &t).await;
    let (_, v) = patient(&a, &t, 1).await;
    assert_eq!(v["surveys"]["entries"], json!([]));
    assert_eq!(
        call(&a, &t, REPORT, Value::Null, 200).await["entries"][0]["stage"],
        "scheduled"
    );
    let mut q = policy(&f);
    q["request_id"] = json!("later-invitation-policy");
    call(&a, &t, RULE, q.clone(), 409).await;
    q["last_id"] = r["id"].clone();
    call(&a, &t, RULE, q, 200).await;
    assert_eq!(
        call(&a, &t, REPORT, Value::Null, 200).await["entries"][0]["stage"],
        "superseded"
    );
    let (a, t, _) = demo_with_admin().await;
    setup(&a, &t, 0).await;
    checkout(&a, &t).await;
    let (u, v) = patient(&a, &t, 1).await;
    let mut q = super::departures::action(&card(&a, &t).await, "reopen");
    q["reason"] = json!("correction");
    call(&a, &t, "/api/departures/update", q, 200).await;
    act(&a, &u, submit(&v), 409).await;
    assert_eq!(
        call(&a, &t, REPORT, Value::Null, 200).await["entries"][0]["stage"],
        "reopened"
    );
}
#[tokio::test]
async fn invitations_require_opt_in_and_published_linked_form() {
    let (a, t, _) = demo_with_admin().await;
    let mut template1 = template("unlinked");
    template1["name"] = json!("Independent");
    let aggregate = call(&a, &t, EDITION, template1, 200).await;
    call(&a, &t, RULE, policy(&aggregate), 409).await;
    let f = call(&a, &t, EDITION, template("visit"), 200).await;
    let mut bad = policy(&f);
    bad["delay_minutes"] = json!(-1);
    call(&a, &t, RULE, bad, 422).await;
    call(&a, &t, RULE, policy(&f), 200).await;
    checkout(&a, &t).await;
    assert_eq!(state(&a, &t).await["survey_invitations"], json!([]));
}
#[tokio::test]
async fn invitations_recheck_portal_permissions_at_checkout_and_before_submission() {
    let (a, t, _) = demo_with_admin().await;
    setup(&a, &t, 0).await;
    let settings = json!({"patient_id":1,"confirm":true,"blocked_channels":["portal"],"blocked_events":[],"note":"Patient choice"});
    call(&a, &t, "/api/reminders/settings", settings.clone(), 200).await;
    checkout(&a, &t).await;
    assert_eq!(state(&a, &t).await["survey_invitations"], json!([]));
    let (a, t, _) = demo_with_admin().await;
    setup(&a, &t, 0).await;
    checkout(&a, &t).await;
    let (u, v) = patient(&a, &t, 1).await;
    call(&a, &t, "/api/reminders/settings", settings, 200).await;
    act(&a, &u, submit(&v), 409).await;
    let latest = act(&a, &u, json!({"action":"refresh"}), 200).await;
    assert_eq!(latest["surveys"]["entries"], json!([]));
    assert_eq!(
        call(&a, &t, REPORT, Value::Null, 200).await["entries"][0]["stage"],
        "blocked"
    );
    let (a, t, _) = demo_with_admin().await;
    setup(&a, &t, 0).await;
    let desk = super::permissions::setup(&a, &t, "receptionist", json!(["outreach"])).await;
    attended(&a, &t).await;
    step(&a, &desk, "take").await;
    let finish = finish(&card(&a, &desk).await);
    call(&a, &desk, "/api/departures/update", finish, 200).await;
    assert_eq!(state(&a, &t).await["survey_invitations"], json!([]));
}
