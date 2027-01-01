use super::cycles::edit;
use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::act;
use super::portal_accounts::open;
use super::*;
pub(super) const SETTINGS: &str = "/api/campaigns/settings";
pub(super) const CHANGE: &str = "/api/campaigns/preference";
pub(super) async fn read(a: &Router, t: &str, pid: i64) -> Value {
    call(a, t, SETTINGS, json!({"patient_id":pid}), 200).await
}
pub(super) fn choices(s: &Value, channels: Value) -> Value {
    json!({"patient_id":s["patient_id"],"digest":s["digest"],"channels":channels,"pause_through":"","source":if channels==json!([]){"opt_out"}else{"written"},
  "note":"Private fictional consent record","confirm":true,"request_id":format!("campaign-preference-{}-{}",s["patient_id"],s["prior_id"])})
}
pub(super) async fn grant(a: &Router, t: &str, pid: i64, channels: Value) -> Value {
    let s = read(a, t, pid).await;
    call(a, t, CHANGE, choices(&s, channels), 200).await
}
pub(super) fn entry(s: &Value, k: &str) -> Value {
    s["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["channel"] == k)
        .unwrap()
        .clone()
}
#[tokio::test]
async fn campaigns_require_grants_for_each_destination_and_remove_stale_permission_after_a_chart_change()
 {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    edit(
        &a,
        &t,
        1,
        json!({"email":"alex@example.test","consent_text":"yes"}),
    )
    .await;
    let s = read(&a, &desk, 1).await;
    for k in ["portal", "text", "email"] {
        let route = entry(&s, k);
        assert_eq!(route["enabled"], true, "{route}");
        assert_eq!(route["opted"], false);
    }
    let q = choices(&s, json!(["email", "text", "portal"]));
    let pref = call(&a, &desk, CHANGE, q.clone(), 200).await;
    assert_eq!(call(&a, &desk, CHANGE, q.clone(), 200).await, pref);
    let s = read(&a, &desk, 1).await;
    let ask = choices(&s, json!(["email"]));
    edit(
        &a,
        &t,
        1,
        json!({"email":"new@example.test","consent_text":"no"}),
    )
    .await;
    call(&a, &desk, CHANGE, ask, 409).await;
    edit(
        &a,
        &t,
        1,
        json!({"email":"alex@example.test","consent_text":"yes"}),
    )
    .await;
    let s = read(&a, &t, 1).await;
    assert_eq!(entry(&s, "email")["opted"], false);
    assert_eq!(entry(&s, "text")["opted"], false);
    assert_eq!(entry(&s, "portal")["opted"], true);
    assert_eq!(s["history"][0]["origin"], "chart");
    edit(&a, &t, 1, json!({"dob":"1990-05-11"})).await;
    assert_eq!(entry(&read(&a, &t, 1).await, "portal")["opted"], false);
    assert_eq!(state(&a, &desk).await["campaign_consents"], json!([]));
    for r in ["billing", "clinician", "read_only"] {
        let user = demo_staff(&a, &t, r).await;
        call(&a, &user, SETTINGS, json!({"patient_id":1}), 403).await;
        call(&a, &user, CHANGE, q.clone(), 403).await;
        assert_eq!(state(&a, &user).await["campaign_consents"], json!([]));
    }
}
#[tokio::test]
async fn campaigns_hold_duplicate_addresses_and_require_text_consent_and_outreach_permission() {
    let (a, t, _) = demo_with_admin().await;
    edit(
        &a,
        &t,
        1,
        json!({"email":"alex@example.test","consent_text":"no"}),
    )
    .await;
    let s = read(&a, &t, 1).await;
    call(&a, &t, CHANGE, choices(&s, json!(["text"])), 409).await;
    call(
        &a,
        &t,
        CHANGE,
        choices(&s, json!(["portal", "portal"])),
        422,
    )
    .await;
    let denied = super::permissions::setup(&a, &t, "receptionist", json!(["outreach"])).await;
    call(&a, &denied, CHANGE, choices(&s, json!(["portal"])), 403).await;
    edit(&a, &t, 1, json!({"consent_text":"yes"})).await;
    grant(&a, &t, 1, json!(["text", "email"])).await;
    edit(
        &a,
        &t,
        4,
        json!({"email":"Alex@EXAMPLE.test","mobile_phone":"+1 202 555 0110"}),
    )
    .await;
    let s = read(&a, &t, 1).await;
    for k in ["email", "text"] {
        assert_eq!(
            entry(&s, k)["blocked"],
            "Destination shared by active charts",
            "{s}"
        );
    }
    let mut paused = choices(&s, json!(["portal"]));
    paused["pause_through"] = date_at(1);
    call(&a, &t, CHANGE, paused, 200).await;
    let s = read(&a, &t, 1).await;
    assert_eq!(entry(&s, "portal")["blocked"], "Campaigns paused");
    grant(&a, &t, 1, json!([])).await;
    assert_eq!(entry(&read(&a, &t, 1).await, "portal")["opted"], false);
}
#[tokio::test]
async fn campaigns_patient_can_remove_one_or_all_but_never_add_more_channels() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 1, json!({"email":"alex@example.test"})).await;
    grant(&a, &t, 1, json!(["portal", "email"])).await;
    let (u, v) = open(
        &a,
        &t,
        json!({"patient_id":1,"form_ids":[],"show_balance":false}),
    )
    .await;
    let s = &v["campaigns"];
    for secret in ["@", "Alex", "patient_id", "Private", "origin", "grants"] {
        assert!(!s.to_string().contains(secret), "{s}")
    }
    let mut q = json!({"action":"stop_campaigns","channel":"text","key":s["key"],"confirm":true});
    act(&a, &u, q.clone(), 409).await;
    q["channel"] = json!("email");
    let r = act(&a, &u, q.clone(), 200).await;
    assert_eq!(r["campaigns"]["channels"], json!(["portal"]));
    q["channel"] = json!("all");
    act(&a, &u, q.clone(), 409).await;
    q["key"] = r["campaigns"]["key"].clone();
    assert_eq!(
        act(&a, &u, q, 200).await["campaigns"]["channels"],
        json!([])
    );
    assert_eq!(read(&a, &t, 1).await["history"][0]["origin"], "portal");
    assert_eq!(state(&a, &t).await["reminder_settings"], json!([]));
}
