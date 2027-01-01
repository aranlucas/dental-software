use super::*;
use chrono::Duration;

const RULE: &str = "/api/reminders/rules";
const PREVIEW: &str = "/api/reminders/preview";
const PREPARE: &str = "/api/reminders/prepare";
const PROCESS: &str = "/api/reminders/process";
const REVIEW: &str = "/api/reminders/review";
const SETTINGS: &str = "/api/reminders/settings";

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
fn stamp(hours: i64) -> String {
    (Local::now().naive_local() + Duration::hours(hours))
        .format("%Y-%m-%dT%H:%M")
        .to_string()
}
fn rule(channel: &str) -> Value {
    json!({"request_id":"first-reminder-rule-001","name":"Upcoming visits","channel":channel,"event":"confirmation","subject":"Your appointment at {practice}","body":"Hello {first}, please confirm your visit on {date} at {time} with {provider}.","offset_hours":-96,"window_hours":48,"skip_confirmed":false})
}
async fn two_visits(app: &Router, t: &str) {
    for (pid, h) in [(1, 72), (4, 74)] {
        post(app,t,"/api/appointments",json!({"patient_id":pid,"start":stamp(h),"end":stamp(h+1),"reason":"Do not include this reason"}),201).await;
    }
}
fn batch(result: &Value) -> Value {
    json!({"request_id":"first-reminder-batch-001","drafts":result["matched"],"confirm":true})
}
fn outcome(pending: &Value, outcome: &str) -> Value {
    let items: Vec<_> = pending["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| json!({"id":a["id"],"patient_id":a["patient_id"],"revision":a["revision"]}))
        .collect();
    json!({"items":items,"outcome":outcome,"note":"Internal outcome note","confirm":true})
}
async fn portal(app: &Router, t: &str) -> (String, Value) {
    let issued = post(
        app,
        t,
        "/api/portal/issue",
        json!({"patient_id":1,"show_balance":false,"form_ids":[]}),
        200,
    )
    .await;
    let (s, out) = request(
        app,
        "POST",
        "/api/portal/enter",
        json!({"pass":issued["pass"]}),
    )
    .await;
    assert_eq!(s, 200, "{out}");
    (out["token"].as_str().unwrap().into(), out["view"].clone())
}
#[tokio::test]
async fn reminder_rules_reject_unknown_tags_bad_windows_duplicates_and_unprivileged_edits() {
    let (app, t, _) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let bill = demo_staff(&app, &t, "billing").await;
    let read = demo_staff(&app, &t, "read_only").await;
    post(&app, &desk, RULE, rule("portal"), 403).await;
    post(&app, &bill, PREVIEW, json!({}), 403).await;
    post(&app, &read, PREPARE, json!({}), 403).await;
    for (key, bad) in [
        ("body", json!("{medical_alerts}")),
        ("subject", json!("Invalid {when")),
        ("channel", json!("other")),
        ("offset_hours", json!(2)),
        ("window_hours", json!(0)),
        ("event", json!("recall")),
        ("override", json!(true)),
    ] {
        let mut v = rule("phone");
        v[key] = bad;
        post(&app, &t, RULE, v, 422).await;
    }
    let mut payload = rule("phone");
    let first = post(&app, &t, RULE, payload.clone(), 200).await;
    assert_eq!(first, post(&app, &t, RULE, payload.clone(), 200).await);
    payload["request_id"] = json!("edited-rule-002-unique");
    post(&app, &t, RULE, payload.clone(), 409).await;
    payload["previous_id"] = first["id"].clone();
    payload["revision"] = json!(1);
    let edited = post(&app, &t, RULE, payload, 200).await;
    assert_eq!(edited["family_id"], first["id"]);
    assert_eq!(
        state(&app, &t).await["reminder_rules"][0]["status"],
        "replaced"
    );
    let archive = format!("{RULE}/{}/archive", edited["id"]);
    post(
        &app,
        &desk,
        &archive,
        json!({"revision":1,"reason":"No longer used"}),
        403,
    )
    .await;
    post(
        &app,
        &t,
        &archive,
        json!({"revision":1,"reason":"No longer used"}),
        200,
    )
    .await;
}
#[tokio::test]
async fn portal_messages_are_delivered_once_to_the_correct_patient_and_do_not_confirm_on_their_behalf()
 {
    let (app, t, _) = demo_with_admin().await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    two_visits(&app, &t).await;
    let first = post(&app, &t, RULE, rule("portal"), 200).await;
    let rows = post(&app, &desk, PREVIEW, json!({}), 200).await;
    assert_eq!(rows["matched"].as_array().unwrap().len(), 2);
    assert!(
        rows["matched"][0]["body"]
            .as_str()
            .unwrap()
            .contains("Hello Alex,")
    );
    let mut wrong = batch(&rows);
    wrong["drafts"][1]["destination"] = json!("Someone else");
    post(&app, &desk, PREPARE, wrong, 409).await;
    assert_eq!(state(&app, &t).await["reminder_items"], json!([]));
    let b = post(&app, &desk, PREPARE, batch(&rows), 200).await;
    assert_eq!(post(&app, &desk, PREPARE, batch(&rows), 200).await, b);
    let mut copy = batch(&rows);
    copy["request_id"] = json!("repeat-new-submission");
    post(&app, &t, PREPARE, copy, 409).await;
    let pending = post(&app, &desk, REVIEW, json!({}), 200).await;
    post(&app, &desk, PROCESS, outcome(&pending, "recorded"), 422).await;
    post(&app, &desk, PROCESS, outcome(&pending, "portal"), 200).await;
    post(&app, &desk, PROCESS, outcome(&pending, "portal"), 409).await;
    let s = state(&app, &t).await;
    assert_eq!(s["communications"].as_array().unwrap().len(), 2);
    assert_eq!(s["appointments"][4]["confirmation"], "unconfirmed");
    assert!(s["ledger"].as_array().unwrap().is_empty());
    let (_, view) = portal(&app, &t).await;
    assert_eq!(view["messages"].as_array().unwrap().len(), 1);
    for hidden in [
        "Internal outcome",
        "Do not include this",
        "Jamie",
        "penicillin",
    ] {
        assert!(!view.to_string().contains(hidden));
    }
    let mut update = rule("portal");
    update["previous_id"] = first["id"].clone();
    update["revision"] = json!(1);
    update["request_id"] = json!("revised-reminder-version");
    post(&app, &t, RULE, update, 200).await;
    let refreshed = post(&app, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(refreshed["matched"], json!([]));
    assert_eq!(refreshed["excluded"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn patient_opt_out_or_changed_confirmation_stops_the_entire_batch_even_after_preparation() {
    let (app, t, _) = demo_with_admin().await;
    two_visits(&app, &t).await;
    post(&app, &t, RULE, rule("phone"), 200).await;
    let rows = post(&app, &t, PREVIEW, json!({}), 200).await;
    post(&app, &t, PREPARE, batch(&rows), 200).await;
    let pending = post(&app, &t, REVIEW, json!({}), 200).await;
    let (token, view) = portal(&app, &t).await;
    assert_eq!(view["reminders"]["stopped"], false);
    let stop = json!({"action":"stop_reminders","prior_id":null,"confirm":true});
    let stopped = post(&app, &token, "/api/portal/action", stop.clone(), 200).await;
    assert_eq!(stopped["reminders"]["stopped"], true);
    post(&app, &token, "/api/portal/action", stop, 409).await;
    let a = state(&app, &t).await["appointments"][5].clone();
    post(
        &app,
        &t,
        &format!("/api/appointments/{}/edit", a["id"]),
        json!({"expected_appointment":a,"confirmation":"confirmed"}),
        200,
    )
    .await;
    post(&app, &t, PROCESS, outcome(&pending, "recorded"), 409).await;
    let review = post(&app, &t, REVIEW, json!({}), 200).await;
    assert!(
        review["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["blocked"].is_string())
    );
    assert_eq!(state(&app, &t).await["communications"], json!([]));
    post(&app, &t, PROCESS, outcome(&pending, "discarded"), 200).await;
    let attempts = post(&app, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(attempts["matched"], json!([]));
    assert_eq!(attempts["excluded"].as_array().unwrap().len(), 1);
    let choices = json!({"patient_id":1,"blocked_channels":[],"blocked_events":[],"pause_through":"","confirm":true,"note":"Patient requested reactivation"});
    post(&app, &t, SETTINGS, choices, 409).await;
}
#[tokio::test]
async fn recall_rules_honor_text_consent_missing_destinations_and_preference_changes() {
    let (app, t, _) = demo_with_admin().await;
    post(
        &app,
        &t,
        "/api/recalls",
        json!({"patient_id":1,"kind":"Hygiene","due_date":Local::now().date_naive()}),
        201,
    )
    .await;
    let mut rule = rule("text");
    rule["body"] = json!("Dear {name}, a recall is due on {date}.");
    rule["event"] = json!("recall");
    rule["offset_hours"] = json!(-24);
    rule["window_hours"] = json!(72);
    post(&app, &t, RULE, rule, 200).await;
    let result = post(&app, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(result["excluded"][0]["reason"], "No current text consent");
    let (s, _) = authenticated_request(
        &app,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"consent_text":"yes"}),
    )
    .await;
    assert_eq!(s, 200);
    let choice = json!({"patient_id":1,"confirm":true,"blocked_channels":["phone"],"blocked_events":[],"note":"Confirmed choices"});
    let pref = post(&app, &t, SETTINGS, choice.clone(), 200).await;
    post(&app, &t, SETTINGS, choice, 409).await;
    assert_eq!(pref["patient_id"], 1);
    let result = post(&app, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(result["matched"][0]["destination"], "202-555-0110");
    post(&app, &t, PREPARE, batch(&result), 200).await;
    let pending = post(&app, &t, REVIEW, json!({}), 200).await;
    post(&app, &t, PROCESS, outcome(&pending, "recorded"), 200).await;
    assert_eq!(
        state(&app, &t).await["communications"][0]["delivery"],
        "staff_recorded"
    );
}
#[tokio::test]
async fn followups_use_visit_end_and_are_suppressed_by_a_pause_or_changed_destination() {
    let (app, t, _) = demo_with_admin().await;
    for (pid, h, status) in [
        (1, -72, "completed"),
        (1, -80, "broken"),
        (4, -68, "cancelled"),
        (7, -63, "scheduled"),
    ] {
        let visit=post(&app,&t,"/api/appointments",json!({"patient_id":pid,"start":stamp(h),"end":stamp(h+1),"operatory":"Followup Room","provider":"An Example"}),201).await;
        if status != "scheduled" {
            post(
                &app,
                &t,
                &format!("/api/appointments/{}/edit", visit["id"]),
                json!({"expected_appointment":visit,"status":status}),
                200,
            )
            .await;
        }
    }
    for event in ["followup", "missed"] {
        let mut payload = rule("phone");
        payload["name"] = json!(event);
        payload["event"] = json!(event);
        payload["offset_hours"] = json!(60);
        payload["request_id"] = json!(format!("followup-unique-request-{event}"));
        post(&app, &t, RULE, payload, 200).await;
    }
    let due = post(&app, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(due["matched"].as_array().unwrap().len(), 2);
    assert_eq!(due["matched"][0]["event"], "missed");
    assert_eq!(due["matched"][1]["event"], "followup");
    let (s, _) = authenticated_request(
        &app,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"mobile_phone":"202-555-0179"}),
    )
    .await;
    assert_eq!(s, 200);
    post(&app, &t, PREPARE, batch(&due), 409).await;
    let changed = post(&app, &t, PREVIEW, json!({}), 200).await;
    post(&app, &t, PREPARE, batch(&changed), 200).await;
    let pending = post(&app, &t, REVIEW, json!({}), 200).await;
    post(&app,&t,SETTINGS,json!({"patient_id":1,"blocked_events":[],"blocked_channels":[],"pause_through":Local::now().date_naive(),"confirm":true,"note":"Out of town"}),200).await;
    post(&app, &t, PROCESS, outcome(&pending, "no_answer"), 409).await;
    assert_eq!(state(&app, &t).await["communications"], json!([]));
}
