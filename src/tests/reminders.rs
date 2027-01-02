use super::*;
mod households;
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
fn multilingual(policy: &str) -> Value {
    let mut r = rule("portal");
    r["language_profile"] = json!({"primary":{"language":"en","name":"English","alias":"English"},
         "alternatives":[
         {"language":"es","name":"Español","alias":"Spanish","subject":"Su cita en {practice}","body":"Hola {first}, el {date} a las {time}."},
         {"language":"fr-CA","name":"Français","alias":"French","subject":"Votre rendez-vous","body":"Bonjour {first}, le {date} à {time}."}
         ],"unmatched":policy,"confirm":true});
    r
}
async fn preference(a: &Router, t: &str, pid: i64, language: &str) {
    let (s, out) = authenticated_request(
        a,
        t,
        "PUT",
        &format!("/api/patients/{pid}"),
        json!({"language":language}),
    )
    .await;
    assert_eq!(s, 200, "{out}");
}
#[tokio::test]
async fn reminder_languages_choose_each_person_even_if_they_share_an_address_and_publish_only_their_message()
 {
    let (a, t, _) = demo_with_admin().await;
    two_visits(&a, &t).await;
    for (pid, lang) in [(1, "Spanish"), (4, "fr-CA")] {
        let (s, _) = authenticated_request(
            &a,
            &t,
            "PUT",
            &format!("/api/patients/{pid}"),
            json!({"language":lang,"email":"shared@example.invalid"}),
        )
        .await;
        assert_eq!(s, 200);
    }
    let rule = multilingual("hold");
    let published = post(&a, &t, RULE, rule.clone(), 200).await;
    assert_eq!(post(&a, &t, RULE, rule.clone(), 200).await, published);
    let result = post(&a, &t, PREVIEW, json!({}), 200).await;
    let drafts = result["matched"].as_array().unwrap();
    assert_eq!(drafts.len(), 2);
    assert_eq!(
        drafts[0]["language"],
        json!({"code":"es","name":"Español","mode":"translation","requested":"Spanish"})
    );
    assert_eq!(drafts[1]["language"]["code"], "fr-CA");
    let spanish = text(&drafts[0], "body").unwrap_or_default();
    let french = text(&drafts[1], "body").unwrap_or_default();
    assert!(
        spanish.contains("Hola Alex, el ")
            && spanish.contains(" de ")
            && spanish.contains(" a las ")
    );
    assert!(spanish.contains(&drafts[0]["source_date"].as_str().unwrap()[11..]));
    assert!(
        french.contains("Bonjour Jamie")
            && french.contains(&drafts[1]["source_date"].as_str().unwrap()[0..10])
    );
    for d in drafts {
        assert!(!d.to_string().contains("alternatives"));
    }
    let desk = demo_staff(&a, &t, "receptionist").await;
    let mut forged = batch(&result);
    forged["drafts"][1]["language"] = drafts[0]["language"].clone();
    post(&a, &desk, PREPARE, forged, 409).await;
    post(&a, &desk, PREPARE, batch(&result), 200).await;
    let pending = post(&a, &desk, REVIEW, json!({}), 200).await;
    post(&a, &desk, PROCESS, outcome(&pending, "portal"), 200).await;
    let (_, view) = portal(&a, &t).await;
    assert!(view.to_string().contains("Hola Alex"));
    for hidden in [
        "Bonjour",
        "Jamie",
        "Spanish",
        "language_profile",
        "Internal outcome",
    ] {
        assert!(!view.to_string().contains(hidden), "{hidden}");
    }
    let mut v = rule;
    v["previous_id"] = published["id"].clone();
    v["revision"] = published["revision"].clone();
    v["request_id"] = json!("reminder-language-new-002");
    post(&a, &t, RULE, v, 200).await;
    let repeated = post(&a, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(repeated["matched"], json!([]));
    assert_eq!(repeated["excluded"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn reminder_languages_distinguish_empty_unknown_and_matched_preferences_and_block_stale_batches()
 {
    let (a, t, _) = demo_with_admin().await;
    two_visits(&a, &t).await;
    preference(&a, &t, 1, "de").await;
    preference(&a, &t, 4, "").await;
    let original = post(&a, &t, RULE, multilingual("hold"), 200).await;
    let held = post(&a, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(held["matched"].as_array().unwrap().len(), 1);
    assert_eq!(held["matched"][0]["language"]["mode"], "unspecified");
    assert_eq!(held["excluded"][0]["patient_id"], 1);
    assert!(
        held["excluded"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("language")
    );
    let mut changed = multilingual("default");
    changed["request_id"] = json!("reminders-another-language-choice");
    changed["previous_id"] = original["id"].clone();
    changed["revision"] = original["revision"].clone();
    post(&a, &t, RULE, changed, 200).await;
    let fallback = post(&a, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(fallback["matched"].as_array().unwrap().len(), 2);
    assert_eq!(fallback["matched"][0]["language"]["mode"], "fallback");
    assert_eq!(fallback["matched"][0]["language"]["code"], "en");
    preference(&a, &t, 1, "ENGLISH").await;
    post(&a, &t, PREPARE, batch(&fallback), 409).await;
    let fresh = post(&a, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(fresh["matched"][0]["language"]["mode"], "primary");
    post(&a, &t, PREPARE, batch(&fresh), 200).await;
    let pending = post(&a, &t, REVIEW, json!({}), 200).await;
    preference(&a, &t, 4, "eSPAÑOL").await;
    post(&a, &t, PROCESS, outcome(&pending, "portal"), 409).await;
    assert_eq!(state(&a, &t).await["communications"], json!([]));
    let changed = post(&a, &t, REVIEW, json!({}), 200).await;
    assert_eq!(
        changed["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| !i["blocked"].is_null())
            .count(),
        1
    );
    post(&a, &t, PROCESS, outcome(&pending, "discarded"), 200).await;
    let next = post(&a, &t, PREVIEW, json!({}), 200).await;
    assert_eq!(next["matched"][1]["language"]["code"], "es");
}

#[tokio::test]
async fn reminder_languages_validate_every_language_including_unsent_alternatives() {
    let (a, t, _) = demo_with_admin().await;
    let cfg = multilingual("hold");
    let desk = demo_staff(&a, &t, "receptionist").await;
    post(&a, &desk, RULE, cfg.clone(), 403).await;
    for pointer in [
        "/primary/language",
        "/alternatives/0/alias",
        "/alternatives/1/body",
        "/alternatives/1/subject",
    ] {
        let mut v = cfg.clone();
        *v["language_profile"].pointer_mut(pointer).unwrap() = json!("");
        post(&a, &t, RULE, v, 422).await;
    }
    for (key, value) in [
        ("/confirm", json!(false)),
        ("/unmatched", json!("translate")),
        ("/unmatched", json!(" hold ")),
        ("/primary/language", json!("en-us")),
        ("/alternatives/0/language", json!("en")),
        ("/alternatives/0/name", json!("english")),
        ("/alternatives/1/alias", json!("SPANISH")),
        ("/alternatives/1/subject", json!("Line\nbreak")),
        ("/alternatives/1/body", json!("{unknown}")),
        ("/alternatives/0/alias", json!("a\nb")),
        ("/alternatives/0/language", json!(" es")),
        ("/alternatives/1/body", json!("x".repeat(2401))),
    ] {
        let mut v = cfg.clone();
        *v["language_profile"].pointer_mut(key).unwrap() = value;
        post(&a, &t, RULE, v, 422).await;
    }
    let mut v = cfg.clone();
    v["event"] = json!("recall");
    v["body"] = json!("Please contact us.");
    post(&a, &t, RULE, v, 422).await;
    let mut v = cfg.clone();
    v["channel"] = json!("text");
    v["language_profile"]["alternatives"][0]["body"] = json!("x".repeat(481));
    post(&a, &t, RULE, v, 422).await;
    let mut v = cfg;
    v["language_profile"]["primary"]["patient_id"] = json!(1);
    post(&a, &t, RULE, v, 422).await;
    assert_eq!(state(&a, &t).await["reminder_rules"], json!([]));
}
