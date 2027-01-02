use super::campaigns::{entry, grant, read};
use super::cycles::edit;
use super::implants::state;
use super::ortho::call;
use super::*;
const PREVIEW: &str = "/api/households/contact/preview";
const APPLY: &str = "/api/households/contact";
const LOG: &str = "/api/households/contact/log";
fn submit(f: &Value, p: &Value, key: &str) -> Value {
    json!({"form":f,"reason":"Confirmed new household details","digest":p["digest"],"request_id":key,"confirm":true})
}
fn changes() -> Value {
    json!({"guarantor_id":1,"shared":{"address":"24 River Street","address2":"","city":"Fictional","region":"TX","postal_code":"12345","phone":"2025550105","email":"house@fictional.example"},
 "selection":[{"patient_id":1,"groups":["address","phone"]},{"patient_id":4,"groups":["email","phone"]}]})
}
fn person(s: &Value, id: i64) -> &Value {
    s["patients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap()
}
#[tokio::test]
async fn shared_contacts_apply_only_selected_values_and_revoke_text_and_channel_grants() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    edit(&a,&t,1,json!({"consent_text":"yes","email":"private@fictional.example","notes":"Do not put this note on contacts"})).await;
    edit(&a,&t,4,json!({"guarantor_id":1,"consent_text":"no","address":"Keep this address","email":"prior@fictional.example"})).await;
    grant(&a, &desk, 1, json!(["email", "text"])).await;
    grant(&a, &desk, 4, json!(["email"])).await;
    let form = changes();
    let p = call(&a, &desk, PREVIEW, form.clone(), 200).await;
    assert_eq!(p["members"].as_array().unwrap().len(), 2);
    for s in [
        "private@fictional.example",
        "Keep this address",
        "Do not put this note",
    ] {
        assert!(!p.to_string().contains(s));
    }
    let (pass, _) = super::portal_accounts::open(
        &a,
        &t,
        json!({"patient_id":4,"form_ids":[],"show_balance":false}),
    )
    .await;
    let data = submit(&form, &p, "shared-contact-address");
    let saved = call(&a, &desk, APPLY, data.clone(), 201).await;
    assert_eq!(call(&a, &desk, APPLY, data, 200).await, saved);
    let s = state(&a, &t).await;
    assert!(s["household_contact_changes"].is_null());
    assert_eq!(person(&s, 1)["address"], "24 River Street");
    assert_eq!(person(&s, 1)["consent_text"], "unknown");
    assert_eq!(person(&s, 1)["email"], "private@fictional.example");
    assert_eq!(person(&s, 4)["address"], "Keep this address");
    assert_eq!(person(&s, 4)["consent_text"], "no");
    assert_eq!(person(&s, 4)["email"], "house@fictional.example");
    assert_eq!(person(&s, 4)["phone"], "2025550105");
    assert_eq!(person(&s, 1)["notes"], "Do not put this note on contacts");
    let prefs = read(&a, &t, 1).await;
    assert_eq!(entry(&prefs, "text")["opted"], false);
    assert_eq!(entry(&prefs, "email")["opted"], true);
    assert_eq!(entry(&read(&a, &t, 4).await, "email")["opted"], false);
    super::portal::act(&a, &pass, json!({"action":"refresh"}), 401).await;
    let log = call(&a, &t, LOG, json!({"patient_id":4}), 200).await;
    assert_eq!(log["entries"][0]["id"], saved["id"]);
    assert!(!log.to_string().contains("24 River Street"));
    assert!(log.to_string().contains("prior@fictional.example"));
}
#[tokio::test]
async fn shared_contacts_saved_member_cannot_grant_permissions_and_a_blank_needs_confirmation() {
    let (a, t, _) = demo_with_admin().await;
    edit(
        &a,
        &t,
        1,
        json!({"email":"","mobile_phone":"2025550192","consent_text":"yes"}),
    )
    .await;
    edit(
        &a,
        &t,
        4,
        json!({"guarantor_id":1,"email":"old@fictional.example"}),
    )
    .await;
    let mut form = json!({"guarantor_id":1,"source_id":1,"selection":[{"patient_id":4,"groups":["mobile_phone","email"]}]});
    let p = call(&a, &t, PREVIEW, form.clone(), 200).await;
    assert_eq!(p["clears"], 1);
    let mut r = submit(&form, &p, "copy-source-and-clear-1");
    call(&a, &t, APPLY, r.clone(), 422).await;
    let before = state(&a, &t).await;
    assert_eq!(person(&before, 4)["email"], "old@fictional.example");
    edit(&a, &t, 1, json!({"mobile_phone":"2025550193"})).await;
    r["confirm_clear"] = json!(true);
    call(&a, &t, APPLY, r, 409).await;
    let p = call(&a, &t, PREVIEW, form.clone(), 200).await;
    let mut r = submit(&form, &p, "copy-source-and-clear-2");
    r["confirm_clear"] = json!(true);
    call(&a, &t, APPLY, r, 201).await;
    let s = state(&a, &t).await;
    assert_eq!(person(&s, 4)["email"], "");
    assert_eq!(person(&s, 4)["mobile_phone"], "2025550193");
    assert_eq!(person(&s, 4)["consent_text"], "unknown");
    call(&a, &t, PREVIEW, form.clone(), 422).await;
    form["selection"][0]["groups"] = json!(["consent_text"]);
    call(&a, &t, PREVIEW, form.clone(), 422).await;
    form["source_id"] = json!(7);
    call(&a, &t, PREVIEW, form, 409).await;
}
#[tokio::test]
async fn shared_contacts_recheck_membership_and_access_without_partial_changes() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 4, json!({"guarantor_id":1})).await;
    let before = state(&a, &t).await;
    let desk = super::permissions::setup(&a, &t, "receptionist", json!(["patient"])).await;
    let locked = demo_staff(&a, &t, "read_only").await;
    let office = demo_staff(&a, &t, "clinician").await;
    let form = changes();
    call(&a, &office, PREVIEW, form.clone(), 403).await;
    call(&a, &locked, PREVIEW, form.clone(), 403).await;
    call(&a, &office, LOG, json!({"patient_id":1}), 403).await;
    let p = call(&a, &desk, PREVIEW, form.clone(), 200).await;
    let data = submit(&form, &p, "blocked-household-update");
    call(&a, &desk, APPLY, data, 403).await;
    let p = call(&a, &t, PREVIEW, form.clone(), 200).await;
    edit(&a, &t, 4, json!({"guarantor_id":7})).await;
    call(
        &a,
        &t,
        APPLY,
        submit(&form, &p, "household-split-before-apply"),
        409,
    )
    .await;
    assert_eq!(person(&state(&a, &t).await, 1), person(&before, 1));
    assert_eq!(
        call(&a, &locked, LOG, json!({"patient_id":1}), 200).await["entries"],
        json!([])
    );
}
#[tokio::test]
async fn shared_contacts_keep_current_text_opt_in_when_unchanged_mobile_overrides_house_phone() {
    let (a, t, _) = demo_with_admin().await;
    edit(
        &a,
        &t,
        1,
        json!({"consent_text":"yes","mobile_phone":"2025550129"}),
    )
    .await;
    let f = json!({"guarantor_id":1,"shared":{"phone":"2025550134"},"selection":[{"patient_id":1,"groups":["phone"]}]});
    let p = call(&a, &t, PREVIEW, f.clone(), 200).await;
    call(
        &a,
        &t,
        APPLY,
        submit(&f, &p, "mobile-target-stable-01"),
        201,
    )
    .await;
    assert_eq!(person(&state(&a, &t).await, 1)["consent_text"], "yes");
}
