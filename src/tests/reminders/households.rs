use super::super::cycles::edit;
use super::*;
const CHECK: &str = "/api/reminders/household/check";
const RECORD: &str = "/api/reminders/household/record";
const EMAIL: &str = "household@fictional.example";
const MOBILE: &str = "202-555-0110";
fn on_day(n: i64) -> String {
    (Local::now().date_naive() + Duration::days(n)).to_string()
}
fn choice(pid: i64, contact: Value, channel: &str) -> Value {
    json!({"patient_id":pid,"blocked_channels":[],"blocked_events":[],"note":"Demonstration authorizations","confirm":true,
   "household":{"guarantor_id":1,"recipient_name":"Alex Rivera","patient_name":match pid{1=>"Alex Rivera",4=>"Jamie Chen",_=>"Sam Taylor"},"contact_id":contact,"channels":[channel],"through":on_day(4),"destinations":{"email":EMAIL,"text":MOBILE},"confirm":true}})
}
async fn household(a: &Router, t: &str, pid: i64) -> Value {
    edit(a,t,pid,json!({"guarantor_id":if pid==1{Value::Null}else{json!(1)},"email":EMAIL,"phone":MOBILE,"consent_text":"yes"})).await;
    if pid == 1 {
        return Value::Null;
    }
    post(a,t,"/api/people/contacts",json!({"patient_id":pid,"relative_id":1,"name":"Alex Rivera","phone":MOBILE,"email":EMAIL,"relationship":"Family","permissions":["scheduling"],"starts_on":on_day(0),"attest":true,"source":"Fictional contact"}),201).await["id"].clone()
}
async fn permit(a: &Router, t: &str, channel: &str) -> Value {
    let mut prefs = Vec::new();
    for p in [1, 4, 7] {
        let contact = household(a, t, p).await;
        prefs.push(post(a, t, SETTINGS, choice(p, contact, channel), 200).await)
    }
    Value::Array(prefs)
}
async fn prepare_visits(a: &Router, t: &str, r: Value, pids: [i64; 2]) -> Value {
    for (pid, h) in pids.into_iter().zip([11, 10]) {
        let slot = format!("{}T{h}", on_day(3));
        post(a,t,"/api/appointments",json!({"patient_id":pid,"start":format!("{slot}:00"),"end":format!("{slot}:30"),"reason":"Private reason"}),201).await;
    }
    post(a, t, RULE, r, 200).await;
    let rows = post(a, t, PREVIEW, json!({}), 200).await;
    assert_eq!(rows["matched"].as_array().unwrap().len(), 2, "{rows}");
    post(a, t, PREPARE, batch(&rows), 200).await;
    let pending = post(a, t, REVIEW, json!({}), 200).await;
    let mut selection = json!({"items":outcome(&pending,"recorded")["items"]});
    selection["items"]
        .as_array_mut()
        .unwrap()
        .sort_by_key(|i| i["patient_id"].as_i64());
    selection
}
fn submit(selection: &Value, preview: &Value) -> Value {
    json!({"selection":selection,"digest":preview["digest"],"confirm":true,"request_id":"recorded-household-0001","note":"Private outside staff note"})
}
#[tokio::test]
async fn grouped_reminders_separate_charts_preserve_appointments_and_retry_one_receipt() {
    let (a, t, _) = demo_with_admin().await;
    permit(&a, &t, "email").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let bill = demo_staff(&a, &t, "billing").await;
    let read = demo_staff(&a, &t, "read_only").await;
    let selected = prepare_visits(&a, &t, rule("email"), [1, 4]).await;
    post(&a, &bill, CHECK, selected.clone(), 403).await;
    post(&a, &read, CHECK, selected.clone(), 403).await;
    post(
        &a,
        &desk,
        CHECK,
        json!({"items":[selected["items"][0],selected["items"][0]]}),
        422,
    )
    .await;
    let preview = post(&a, &desk, CHECK, selected.clone(), 200).await;
    assert_eq!(preview["recipient"], "Alex Rivera");
    assert!(
        preview["body"]
            .as_str()
            .unwrap()
            .starts_with("Hello Jamie,")
    );
    assert!(
        preview["body"]
            .as_str()
            .unwrap()
            .contains("\n\nHello Alex,")
    );
    assert!(!preview.to_string().contains("Private reason"));
    let request = submit(&selected, &preview);
    let mut stale = request.clone();
    stale["digest"] = json!("other");
    post(&a, &desk, RECORD, stale, 409).await;
    let receipt = post(&a, &desk, RECORD, request.clone(), 200).await;
    assert!(!receipt.to_string().contains("Jamie"));
    assert_eq!(receipt, post(&a, &desk, RECORD, request.clone(), 200).await);
    post(&a, &desk, CHECK, selected, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(
        s["household_reminder_receipts"].as_array().unwrap().len(),
        1
    );
    assert_eq!(s["communications"].as_array().unwrap().len(), 2);
    for msg in s["communications"].as_array().unwrap() {
        let mine = if msg["patient_id"] == 1 {
            "Alex"
        } else {
            "Jamie"
        };
        assert!(
            msg["body"]
                .as_str()
                .unwrap()
                .starts_with(&format!("Hello {mine},"))
        );
        assert!(
            !msg.to_string()
                .contains(if mine == "Alex" { "Jamie" } else { "Alex" })
        );
        assert!(!msg.to_string().contains("Private outside"));
        assert_eq!(msg["delivery"], "staff_recorded");
        assert_eq!(
            s["appointments"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == msg["appointment_id"])
                .unwrap()["confirmation"],
            "unconfirmed"
        );
    }
    assert_eq!(
        state(&a, &bill).await["household_reminder_receipts"],
        json!([])
    );
}
#[tokio::test]
async fn household_authority_requires_linked_permission_separate_opt_ins_and_exact_addresses() {
    let (a, t, _) = demo_with_admin().await;
    household(&a, &t, 1).await;
    let contact = household(&a, &t, 4).await;
    let v = choice(4, contact, "email");
    for (path, bad, status) in [
        ("/contact_id", Value::Null, 422),
        (
            "/destinations/email",
            json!("another@fictional.example"),
            409,
        ),
        ("/through", json!(on_day(-1)), 422),
        ("/confirm", json!(false), 422),
        ("/patient_name", json!("Other"), 409),
        ("/channels", json!(["phone"]), 422),
    ] {
        let mut wrong = v.clone();
        *wrong["household"].pointer_mut(path).unwrap() = bad;
        post(&a, &t, SETTINGS, wrong, status).await;
    }
    post(&a, &t, SETTINGS, v, 200).await;
    let selected = prepare_visits(&a, &t, rule("email"), [1, 4]).await;
    post(&a, &t, CHECK, selected, 409).await;
    assert_eq!(state(&a, &t).await["communications"], json!([]));
}
#[tokio::test]
async fn revoking_contact_between_preview_and_record_keeps_each_reminder_pending() {
    let (a, t, _) = demo_with_admin().await;
    let approvals = permit(&a, &t, "text").await;
    let selected = prepare_visits(&a, &t, rule("text"), [4, 7]).await;
    let preview = post(&a, &t, CHECK, selected.clone(), 200).await;
    assert_eq!(preview["destination"], MOBILE);
    let id = &approvals[1]["household"]["contact_id"];
    post(
        &a,
        &t,
        &format!("/api/people/contacts/{id}/revoke"),
        json!({"patient_id":4,"revision":1,"reason":"Permission withdrawn"}),
        200,
    )
    .await;
    post(&a, &t, CHECK, selected.clone(), 409).await;
    post(&a, &t, RECORD, submit(&selected, &preview), 409).await;
    let s = state(&a, &t).await;
    assert!(
        s["reminder_items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["status"] == "pending")
    );
    assert_eq!(s["communications"], json!([]));
    assert_eq!(s["household_reminder_receipts"], json!([]));
}
#[tokio::test]
async fn guarantor_outside_the_visits_must_still_have_current_consent_and_same_language() {
    let (a, t, _) = demo_with_admin().await;
    permit(&a, &t, "text").await;
    for (p, lang) in [(1, "es"), (4, "Español"), (7, "Spanish")] {
        preference(&a, &t, p, lang).await;
    }
    let mut r = multilingual("default");
    r["channel"] = json!("text");
    let selection = prepare_visits(&a, &t, r, [4, 7]).await;
    let preview = post(&a, &t, CHECK, selection.clone(), 200).await;
    assert_eq!(preview["language"], "es");
    assert!(preview["body"].as_str().unwrap().starts_with("Hola Sam,"));
    preference(&a, &t, 1, "German").await;
    post(&a, &t, CHECK, selection.clone(), 409).await;
    preference(&a, &t, 1, "French").await;
    post(&a, &t, CHECK, selection.clone(), 409).await;
    preference(&a, &t, 1, "Spanish").await;
    edit(&a, &t, 1, json!({"consent_text":"no"})).await;
    post(&a, &t, RECORD, submit(&selection, &preview), 409).await;
}
#[tokio::test]
async fn new_permission_on_an_unbooked_guarantor_invalidates_the_outside_review() {
    let (a, t, _) = demo_with_admin().await;
    let prefs = permit(&a, &t, "email").await;
    let selection = prepare_visits(&a, &t, rule("email"), [4, 7]).await;
    let preview = post(&a, &t, CHECK, selection.clone(), 200).await;
    let mut v = choice(1, Value::Null, "email");
    v["prior_id"] = prefs[0]["id"].clone();
    post(&a, &t, SETTINGS, v, 200).await;
    let after = post(&a, &t, CHECK, selection.clone(), 200).await;
    assert_ne!(preview["digest"], after["digest"]);
    post(&a, &t, RECORD, submit(&selection, &preview), 409).await;
    assert_eq!(state(&a, &t).await["communications"], json!([]));
}
#[tokio::test]
async fn shared_destination_never_overrides_subject_language_or_channel_rules() {
    for (channel, subject, change, status) in [
        ("email", "Appointment for {first}", false, 409),
        ("email", "Shared appointment notice", true, 409),
        ("text", "Appointments", false, 409),
        ("portal", "Appointments", false, 422),
    ] {
        let (a, t, _) = demo_with_admin().await;
        permit(&a, &t, if channel == "text" { "text" } else { "email" }).await;
        if change {
            preference(&a, &t, 4, "French").await;
        }
        let mut r = rule(channel);
        r["subject"] = json!(subject);
        if channel == "text" {
            r["body"] = json!(format!("{} {{time}}", "a".repeat(255)));
        }
        let selection = prepare_visits(&a, &t, r, [1, 4]).await;
        post(&a, &t, CHECK, selection, status).await;
        assert_eq!(state(&a, &t).await["communications"], json!([]));
    }
}
