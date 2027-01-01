use super::implants::state;
use super::ortho::{call, date_at};
use super::portal::{act, enter};
use super::*;
const WORK: &str = "/api/representatives/work";
const GRANT: &str = "/api/representatives/grant";
const REVOKE: &str = "/api/representatives/revoke";
const PREVIEW: &str = "/api/representatives/preview";
const ISSUE: &str = "/api/representatives/issue";
const CONTACT: &str = "/api/people/contacts";

async fn contact(a: &Router, t: &str, p: i64, permissions: Value) -> Value {
    let contact=call(a,t,CONTACT,json!({"patient_id":p,"name":"Jamie Chen","relative_id":4,"relationship":"Caregiver","phone":"555-0114","permissions":permissions,
 "starts_on":date_at(-1),"ends_on":date_at(60),"source":"Verified by staff","notes":"Private contact note","attest":true}),201).await;
    call(a, t, WORK, Value::Null, 200).await["contacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["contact_id"] == contact["id"])
        .unwrap()
        .clone()
}
fn approval(r: &Value, scopes: Value) -> Value {
    json!({"patient_id":r["patient_id"],"contact_id":r["contact_id"],"identity":r["identity"],"through":date_at(20),
 "scopes":scopes,"reference":"Private office verification","confirm":true,"request_id":format!("portal-grant-review-{}",r["contact_id"])})
}
async fn allow(a: &Router, t: &str, p: i64, scopes: Value) -> Value {
    let r = contact(a, t, p, json!(["billing", "scheduling", "guardian"])).await;
    let q = approval(&r, scopes);
    let saved = call(a, t, GRANT, q.clone(), 200).await;
    assert_eq!(saved, call(a, t, GRANT, q, 200).await);
    saved
}
fn visit(g: &Value) -> Value {
    json!({"grant_id":g["id"],"scopes":g["scopes"],"visit_ids":[g["patient_id"].as_i64().unwrap()+1]})
}
fn invite(choices: Value) -> Value {
    json!({"people":choices,"representative_id":4})
}
async fn prepare(a: &Router, t: &str, q: &Value) -> Value {
    let p = call(a, t, PREVIEW, q.clone(), 200).await;
    json!({"request":q,"digest":p["digest"],"confirm":true})
}
async fn issue(a: &Router, t: &str, q: &Value) -> Value {
    let p = call(a, t, ISSUE, prepare(a, t, q).await, 200).await;
    json!({"pass":p["pass"]})
}
fn choose(view: &Value, index: usize) -> Value {
    json!({"action":"representative_select","key":view["representatives"][index]["key"]})
}
fn confirmation(v: &Value) -> Value {
    json!({"action":"representative_confirm","key":v["selected"]["key"],"visit_key":v["selected"]["visits"][0]["key"],"confirm":true})
}
fn private(v: &Value) {
    for key in [
        "patient_id",
        "contact_id",
        "medical_alerts",
        "penicillin",
        "grant_id",
        "private",
        "dob",
        "mailbox",
        "Jamie C. note",
        "procedure",
        "billing_type",
        "payment_history",
        "demo0@example.com",
        "signature",
        "555-0114",
        "subscribers",
        "clinical_history",
        "appointment_id",
        "Room 1",
        "visit_ids",
        "instruction_ids",
        "representative_id",
        "messages",
        "offers",
        "internal notes",
        "\"id\":",
    ] {
        assert!(
            !v.to_string().to_lowercase().contains(&key.to_lowercase()),
            "Found {key} in {v}"
        );
    }
}
#[tokio::test]
async fn representatives_compartmentalize_patient_selections_and_do_not_inherit_personal_pass_features()
 {
    let (a, t, _) = demo_with_admin().await;
    let alex = allow(&a, &t, 1, json!(["visits", "confirm"])).await;
    let sam = allow(&a, &t, 7, json!(["balance", "visits"])).await;
    super::cycles::line(&a, &t, 7, 4312).await;
    let q = invite(json!([visit(&alex), visit(&sam)]));
    let pass = issue(&a, &t, &q).await;
    let (u, first) = enter(&a, pass.clone()).await;
    assert_eq!(request(&a, "POST", "/api/portal/enter", pass).await.0, 401);
    assert_eq!(first["name"], "Jamie Chen");
    assert_eq!(first["representatives"].as_array().unwrap().len(), 2);
    assert!(first["selected"].is_null());
    assert!(!first.to_string().contains("4312"));
    private(&first);
    for body in [
        json!({"action":"arrive","id":2}),
        json!({"action":"message","body":"Trying"}),
        json!({"action":"open_file","id":1}),
        json!({"action":"confirm","id":2}),
        json!({"action":"sign"}),
        json!({"action":"stop_reminders"}),
    ] {
        act(&a, &u, body, 422).await;
    }
    let one = act(&a, &u, choose(&first, 0), 200).await;
    private(&one);
    assert_eq!(one["selected"]["name"], "Alex Rivera");
    assert_eq!(one["selected"]["visits"][0]["can_confirm"], true);
    assert!(!one.to_string().contains("balance_cents"));
    let two = act(&a, &u, choose(&first, 1), 200).await;
    private(&two);
    assert_eq!(two["selected"]["name"], "Sam Taylor");
    assert_eq!(two["selected"]["balance_cents"], 4312);
    assert_eq!(two["selected"]["visits"][0]["can_confirm"], false);
    act(&a, &u, confirmation(&one), 422).await;
    act(&a, &u, confirmation(&two), 422).await;
    act(&a, &u, choose(&first, 0), 200).await;
    let mut cross = confirmation(&one);
    cross["visit_key"] = two["selected"]["visits"][0]["key"].clone();
    act(&a, &u, cross, 422).await;
    let done = act(&a, &u, confirmation(&one), 200).await;
    assert_eq!(done["selected"]["visits"][0]["confirmed"], true);
    act(&a, &u, confirmation(&one), 409).await;
    let snapshot = state(&a, &t).await;
    assert_eq!(snapshot["appointments"][0]["confirmation"], "confirmed");
    assert!(
        snapshot["confirmation_events"][0]["note"]
            .as_str()
            .is_some_and(|note| note.contains("representative"))
    );
    assert_ne!(snapshot["appointments"][2]["confirmation"], "confirmed");
    let list = act(
        &a,
        &u,
        json!({"action":"representative_select","key":null}),
        200,
    )
    .await;
    assert_eq!(list, first);
    act(&a, &u, json!({"action":"exit"}), 200).await;
    act(&a, &u, json!({"action":"refresh"}), 401).await;
}
#[tokio::test]
async fn representatives_validate_contacts_dates_permissions_and_visibility_for_all_roles() {
    let (a, t, _) = demo_with_admin().await;
    super::cycles::edit(&a, &t, 1, json!({"guarantor_id":4})).await;
    assert_eq!(
        call(&a, &t, WORK, Value::Null, 200).await["contacts"],
        json!([])
    );
    let r = contact(&a, &t, 1, json!(["scheduling"])).await;
    for scopes in [
        json!(["confirm"]),
        json!(["balance"]),
        json!(["visits", "billing"]),
        json!(["instructions"]),
        json!([]),
    ] {
        call(&a, &t, GRANT, approval(&r, scopes), 422).await;
    }
    let mut q = approval(&r, json!(["visits"]));
    for d in [-1, 61] {
        q["through"] = date_at(d);
        call(&a, &t, GRANT, q.clone(), 422).await;
    }
    q["through"] = date_at(60);
    let g = call(&a, &t, GRANT, q, 200).await;
    let mut req = invite(json!([visit(&g)]));
    req["people"][0]["scopes"] = json!(["visits", "balance"]);
    call(&a, &t, PREVIEW, req.clone(), 422).await;
    req["people"][0]["scopes"] = json!(["visits"]);
    req["representative_id"] = json!(7);
    call(&a, &t, PREVIEW, req.clone(), 409).await;
    req["representative_id"] = json!(4);
    req["people"][0]["visit_ids"] = json!([8]);
    call(&a, &t, PREVIEW, req, 422).await;
    for role in ["read_only", "clinician", "receptionist", "billing"] {
        let u = demo_staff(&a, &t, role).await;
        assert!(
            state(&a, &u)
                .await
                .get("representative_access")
                .is_none_or(|v| v == &json!([]))
        );
        call(&a, &u, WORK, Value::Null, 403).await;
        for path in [GRANT, ISSUE, REVOKE, PREVIEW] {
            call(&a, &u, path, json!({}), 403).await;
        }
    }
}
#[tokio::test]
async fn representatives_revocation_replacement_and_holds_invalidate_the_right_pass() {
    let (a, t, _) = demo_with_admin().await;
    let g = allow(&a, &t, 1, json!(["visits"])).await;
    let q = invite(json!([visit(&g)]));
    let (u, view) = enter(&a, issue(&a, &t, &q).await).await;
    call(&a, &t, "/api/portal/revoke", json!({"patient_id":1}), 200).await;
    act(&a, &u, choose(&view, 0), 401).await;
    let (u, _) = enter(&a, issue(&a, &t, &q).await).await;
    let individual = call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":4,"form_ids":[],"show_balance":false}),
        200,
    )
    .await;
    act(&a, &u, json!({"action":"refresh"}), 401).await;
    let (normal, _) = enter(&a, json!({"pass":individual["pass"]})).await;
    act(&a, &normal, choose(&view, 0), 422).await;
    let (u, _) = enter(&a, issue(&a, &t, &q).await).await;
    act(&a, &normal, json!({"action":"refresh"}), 401).await;
    let withdraw =
        json!({"patient_id":1,"id":g["id"],"revision":1,"confirm":true,"reference":"Access ended"});
    call(&a, &t, REVOKE, withdraw.clone(), 200).await;
    call(&a, &t, REVOKE, withdraw, 409).await;
    act(&a, &u, json!({"action":"refresh"}), 401).await;
    call(&a, &t, PREVIEW, q, 409).await;
    let g = allow(&a, &t, 7, json!(["balance"])).await;
    let q = invite(json!([{"grant_id":g["id"],"scopes":["balance"]}]));
    let draft = prepare(&a, &t, &q).await;
    super::cycles::line(&a, &t, 7, 1000).await;
    call(&a, &t, ISSUE, draft, 409).await;
    let (u, _) = enter(&a, issue(&a, &t, &q).await).await;
    super::cycles::hold(&a, &t, 7, 1000).await;
    act(&a, &u, json!({"action":"refresh"}), 401).await;
    call(&a, &t, PREVIEW, q, 409).await;
}
#[tokio::test]
async fn representatives_only_share_selected_signed_instructions_and_stop_on_withdrawal_or_contact_change()
 {
    let (a, t, _) = demo_with_admin().await;
    let g = allow(&a, &t, 1, json!(["instructions"])).await;
    let sheet = super::aftercare::signed(&a, &t).await;
    let q = invite(
        json!([{"grant_id":g["id"],"scopes":["instructions"],"instruction_ids":[sheet["id"]]}]),
    );
    let (u, v) = enter(&a, issue(&a, &t, &q).await).await;
    let details = act(&a, &u, choose(&v, 0), 200).await;
    assert_eq!(
        details["selected"]["instructions"][0]["title"],
        "About your visit"
    );
    assert!(details["selected"]["instructions"][0].get("id").is_none());
    assert!(!details.to_string().contains("acknowledged_at"));
    act(
        &a,
        &u,
        json!({"action":"acknowledge-instructions","id":sheet["id"],"received":true}),
        422,
    )
    .await;
    call(&a,&t,&format!("/api/aftercare/letters/{}",sheet["id"]),json!({"action":"withdrawn","revision":1,"patient_id":1,"confirm":true,"note":"Correct handout"}),200).await;
    act(&a, &u, json!({"action":"refresh"}), 401).await;
    let b = allow(&a, &t, 7, json!(["visits"])).await;
    let second = invite(json!([visit(&b)]));
    let (u, _) = enter(&a, issue(&a, &t, &second).await).await;
    call(
        &a,
        &t,
        &format!("/api/people/contacts/{}/revoke", b["contact_id"]),
        json!({"revision":1,"patient_id":7,"reason":"Changed contact"}),
        200,
    )
    .await;
    act(&a, &u, json!({"action":"refresh"}), 401).await;
}
#[tokio::test]
async fn representatives_reject_ambiguous_names_and_invalidate_changed_visit_details() {
    let (a, t, _) = demo_with_admin().await;
    super::cycles::edit(&a, &t, 7, json!({"name":"Alex Rivera"})).await;
    let first = allow(&a, &t, 1, json!(["visits", "confirm"])).await;
    let other = allow(&a, &t, 7, json!(["visits"])).await;
    call(
        &a,
        &t,
        PREVIEW,
        invite(json!([visit(&first), visit(&other)])),
        422,
    )
    .await;
    let q = invite(json!([visit(&first)]));
    let (u, v) = enter(&a, issue(&a, &t, &q).await).await;
    let selected = act(&a, &u, choose(&v, 0), 200).await;
    let (s, after) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/appointments/2",
        json!({"expected_appointment":state(&a,&t).await["appointments"][0],"provider":"Dr. Test"}),
    )
    .await;
    assert_eq!(s, 200, "{after}");
    act(&a, &u, confirmation(&selected), 401).await;
    let (u, _) = enter(&a, issue(&a, &t, &q).await).await;
    super::cycles::edit(&a, &t, 1, json!({"guarantor_id":4})).await;
    act(&a, &u, json!({"action":"refresh"}), 401).await;
}
