use super::implants::state;
use super::ortho::{call, date_at};
use super::prospects::{REGISTER, UPDATE, edit, go, inquiry, review};
use super::*;
const PRE: &str = "/api/prospects/prepare";
const ISSUE: &str = "/api/prospects/issue";
const REVOKE: &str = "/api/prospects/revoke";
const ENTER: &str = "/api/welcome/enter";
pub(super) const ACT: &str = "/api/welcome/respond";
fn when(time: &str) -> String {
    format!("{}T{time}", date_at(8).as_str().unwrap())
}
pub(super) fn plan() -> Value {
    json!({"label":"First dental visit","assignee_id":1,"hold_minutes":30,"windows":[{"provider":"Dr. Morgan","operatory":"Room 1","start":when("09:00"),"minutes":30,"count":3}]})
}
pub(super) async fn issue(a: &Router, t: &str, p: Value) -> Value {
    let s = call(a, t, PRE, p.clone(), 200).await;
    let starts = s["times"]
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .map(|r| &r["start"])
        .collect::<Vec<_>>();
    call(
        a,
        t,
        ISSUE,
        json!({"plan":p,"digest":s["digest"],"starts":starts,"confirm":true}),
        200,
    )
    .await
}
pub(super) async fn enter(a: &Router, r: &Value) -> (String, Value) {
    let (s, v) = request(a, "POST", ENTER, json!({"pass":r["pass"]})).await;
    assert_eq!(s, 200, "{v}");
    (v["token"].as_str().unwrap().to_string(), v["view"].clone())
}
pub(super) fn submit() -> Value {
    json!({"action":"submit","contact":inquiry()["details"]["contact"],"start":when("09:00"),"preference":"Morning only","confirm":true})
}
fn visit() -> Value {
    json!({"provider":"Dr. Morgan","operatory":"Room 1","start":when("09:00"),"end":when("09:30"),"reason":"Check availability","patient_id":1})
}
async fn reserve(a: &Router, t: &str) -> Value {
    let (u, _) = enter(a, &issue(a, t, plan()).await).await;
    call(a, &u, ACT, submit(), 200).await;
    state(a, t).await["prospect_inquiries"][0].clone()
}
#[tokio::test]
async fn welcome_visitors_never_see_charts_sources_tokens_or_internal_staff_and_get_one_receipt() {
    let (a, t, db) = demo_with_admin().await;
    let mut p = plan();
    p["source_version_id"] =
        call(&a, &t, super::sources::DIR, super::sources::doctor(), 200).await["id"].clone();
    let release = issue(&a, &t, p).await;
    let raw = release["pass"].as_str().unwrap();
    let s = state(&a, &t).await;
    assert!(!s.to_string().contains(raw));
    let (u, v) = enter(&a, &release).await;
    assert_ne!(raw, u);
    assert_eq!(v["times"].as_array().unwrap().len(), 2);
    for secret in [
        "Dr. Sample",
        "Morgan",
        "Alex",
        "Room 1",
        "patient",
        "staff",
        "owner",
        "assignee",
        "source",
        "operatory",
        "admin",
        "digest",
        "provider",
        "penicillin",
        "Practice Admin",
        raw,
        &u,
    ] {
        assert!(!v.to_string().contains(secret), "{secret}: {v}");
    }
    let old = json!({"pass":raw});
    assert_eq!(request(&a, "POST", ENTER, old.clone()).await.0, 401);
    assert_eq!(request(&a, "POST", "/api/portal/enter", old).await.0, 401);
    call(&a, &t, ACT, json!({"action":"refresh"}), 401).await;
    call(
        &a,
        &u,
        "/api/portal/action",
        json!({"action":"refresh"}),
        401,
    )
    .await;
    call(&a, &u, "/api/state", Value::Null, 401).await;
    call(&a, &u, PRE, plan(), 401).await;
    let mut body = submit();
    body["start"] = json!(when("10:00"));
    call(&a, &u, ACT, body, 422).await;
    let mut body = submit();
    body["patient_id"] = json!(1);
    call(&a, &u, ACT, body, 422).await;
    let mut body = submit();
    body["contact"]["permission"] = json!(false);
    call(&a, &u, ACT, body, 422).await;
    let mut body = submit();
    body["contact"]["name"] = json!("Alex Rivera");
    body["contact"]["dob"] = json!("1990-04-12");
    assert_eq!(
        call(&a, &u, ACT, body.clone(), 200).await,
        json!({"received":true})
    );
    call(&a, &u, ACT, body, 401).await;
    let s = state(&a, &t).await;
    assert_eq!(s["first_visit_access"], json!([]));
    assert_eq!(s["first_visit_times"].as_array().unwrap().len(), 1);
    assert_eq!(s["patients"].as_array().unwrap().len(), 4);
    assert_eq!(s["appointments"].as_array().unwrap().len(), 4);
    assert_eq!(
        s["prospect_inquiries"][0]["details"]["source"]["name"],
        "Dr. Sample"
    );
    assert_eq!(s["prospect_inquiries"][0]["recorded_by"]["role"], "visitor");
    assert_eq!(s["prospect_inquiries"][0]["channel"], "kiosk");
    assert_eq!(s["prospect_registrations"], json!([]));
    let log:i64=db.lock().unwrap().query_row("SELECT count(*) FROM audit WHERE action='welcome_request' AND actor_role='visitor' AND patient_id IS NULL",[],|r|r.get(0)).unwrap();
    assert_eq!(log, 1);
    let read = demo_staff(&a, &t, "read_only").await;
    let view = state(&a, &read).await;
    assert!(!view.to_string().contains("Morning only"));
    assert_eq!(view["first_visit_holds"], json!([]));
    assert_eq!(view["first_visit_times"], s["first_visit_times"]);
    assert!(view.get("first_visit_access").is_none());
}
#[tokio::test]
async fn welcome_hold_blocks_booking_and_working_hour_changes_until_the_same_transaction_registers()
{
    let (a, t, _) = demo_with_admin().await;
    let r = reserve(&a, &t).await;
    call(&a, &t, "/api/appointments", visit(), 409).await;
    let mut concurrent = visit();
    concurrent["operatory"] = json!("Room 2");
    call(&a, &t, "/api/appointments", concurrent, 409).await;
    let block = json!({"kind":"block","start":when("09:00"),"end":when("09:15"),"provider":"Dr. Morgan","operatory":"Room 1"});
    call(&a, &t, "/api/schedules", block, 409).await;
    let proof = review(&a, &t, &r).await;
    assert_eq!(proof["hold"]["held"], true);
    let mut command = go(&proof);
    command["hold_action"] = json!("book");
    command["appointment"] = json!({"provider":"Dr. Morgan","operatory":"Room 1","start":when("09:00"),"minutes":60,"reason":"First appointment"});
    call(&a, &t, REGISTER, command.clone(), 422).await;
    command["appointment"]["minutes"] = json!(30);
    command["appointment"]["reason"] = json!("");
    call(&a, &t, REGISTER, command.clone(), 422).await;
    assert_eq!(
        state(&a, &t).await["first_visit_holds"][0]["status"],
        "held"
    );
    command["appointment"]["reason"] = json!("First appointment");
    let saved = call(&a, &t, REGISTER, command.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, REGISTER, command, 200).await);
    let after = state(&a, &t).await;
    assert_eq!(after["first_visit_times"], json!([]));
    assert_eq!(after["first_visit_holds"][0]["status"], "booked");
    assert_eq!(after["appointments"][4]["start"], when("09:00"));
    assert_eq!(after["appointments"][4]["patient_id"], saved["patient_id"]);
    assert_eq!(after["ledger"], json!([]));
}
#[tokio::test]
async fn welcome_concurrent_requests_and_nonselected_times_are_held_only_on_submit() {
    let (a, t, _) = demo_with_admin().await;
    let first = issue(&a, &t, plan()).await;
    let other = issue(&a, &t, plan()).await;
    let (x, _) = enter(&a, &first).await;
    let (y, _) = enter(&a, &other).await;
    let pre = call(&a, &t, PRE, plan(), 200).await;
    assert_eq!(state(&a, &t).await["first_visit_times"], json!([]));
    call(&a, &x, ACT, submit(), 200).await;
    call(&a, &y, ACT, submit(), 409).await;
    let left = call(&a, &y, ACT, json!({"action":"refresh"}), 200).await;
    assert_eq!(left["times"].as_array().unwrap().len(), 1);
    assert_eq!(left["times"][0]["start"], when("09:30"));
    call(
        &a,
        &t,
        ISSUE,
        json!({"plan":plan(),"digest":pre["digest"],"starts":[when("09:00")],"confirm":true}),
        409,
    )
    .await;
    let mut next = submit();
    next["start"] = json!(when("09:30"));
    call(&a, &y, ACT, next, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["first_visit_times"].as_array().unwrap().len(), 2);
    assert_eq!(s["prospect_inquiries"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn welcome_desk_can_release_or_close_without_an_appointment_and_reopening_does_not_reactivate()
 {
    for action in ["release", "close", "register"] {
        let (a, t, _) = demo_with_admin().await;
        let r = reserve(&a, &t).await;
        if action == "register" {
            let mut q = go(&review(&a, &t, &r).await);
            call(&a, &t, REGISTER, q.clone(), 422).await;
            q["hold_action"] = json!("release");
            call(&a, &t, REGISTER, q, 200).await;
        } else {
            let mut q = edit(&r, action);
            if action == "close" {
                q["next_on"] = Value::Null;
                q["outcome"] = json!("declined");
            }
            let next = call(&a, &t, UPDATE, q, 200).await;
            if action == "close" {
                call(&a, &t, UPDATE, edit(&next, "reopen"), 200).await;
            }
        }
        let s = state(&a, &t).await;
        assert_eq!(s["first_visit_holds"][0]["status"], "released");
        assert_eq!(s["first_visit_times"], json!([]));
        call(&a, &t, "/api/appointments", visit(), 201).await;
    }
}
#[tokio::test]
async fn welcome_expired_reservations_do_not_block_the_schedule_or_allow_a_stale_decision() {
    let (a, t, db) = demo_with_admin().await;
    let r = reserve(&a, &t).await;
    let v = go(&review(&a, &t, &r).await);
    db.lock()
        .unwrap()
        .execute(
            "UPDATE records SET data=json_set(data,'$.expires',0) WHERE kind='first_visit_holds'",
            [],
        )
        .unwrap();
    call(&a, &t, REGISTER, v, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["first_visit_times"], json!([]));
    call(&a, &t, "/api/appointments", visit(), 201).await;
    let p = review(&a, &t, &r).await;
    assert_eq!(p["hold"]["held"], false);
    call(&a, &t, REGISTER, go(&p), 200).await;
    assert_eq!(
        state(&a, &t).await["first_visit_holds"][0]["status"],
        "expired"
    );
}
#[tokio::test]
async fn welcome_session_release_rechecks_active_issuer_at_entry_and_submit_and_revocation_never_creates_a_chart()
 {
    let (a, t, db) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let staff = issue(&a, &t, plan()).await;
    let (u, _) = enter(&a, &staff).await;
    let cancel = json!({"ref":staff["ref"],"confirm":true});
    call(&a, &desk, REVOKE, cancel.clone(), 403).await;
    call(&a, &t, REVOKE, cancel, 200).await;
    call(&a, &u, ACT, submit(), 401).await;
    let visitor = issue(&a, &desk, plan()).await;
    let (x, _) = enter(&a, &visitor).await;
    let visitor2 = issue(&a, &desk, plan()).await;
    db.lock()
        .unwrap()
        .execute("UPDATE staff SET active=0 WHERE role='receptionist'", [])
        .unwrap();
    call(&a, &x, ACT, submit(), 401).await;
    assert_eq!(
        request(&a, "POST", ENTER, json!({"pass":visitor2["pass"]}))
            .await
            .0,
        401
    );
    let (y, _) = enter(&a, &issue(&a, &t, plan()).await).await;
    db.lock()
        .unwrap()
        .execute("UPDATE temp.welcome_access SET expires=0", [])
        .unwrap();
    call(&a, &y, ACT, submit(), 401).await;
    let s = state(&a, &t).await;
    assert_eq!(s["first_visit_access"], json!([]));
    assert_eq!(s["prospect_inquiries"], json!([]));
}
#[tokio::test]
async fn welcome_permissions_cover_issue_and_permit_contact_only_requests_without_booking() {
    for key in ["outreach", "portal", "book"] {
        let (a, t, _) = demo_with_admin().await;
        let desk = super::permissions::setup(&a, &t, "receptionist", json!([key])).await;
        call(&a, &desk, PRE, plan(), 403).await;
        let initial = call(&a, &t, PRE, plan(), 200).await;
        call(&a,&desk,ISSUE,json!({"plan":plan(),"digest":initial["digest"],"starts":[when("09:00")],"confirm":true}),403).await;
        if key != "book" {
            continue;
        }
        let mut p = plan();
        p["windows"] = json!([]);
        let (u, view) = enter(&a, &issue(&a, &desk, p).await).await;
        assert_eq!(view["times"], json!([]));
        call(&a, &u, ACT, submit(), 422).await;
        let mut body = submit();
        body["start"] = Value::Null;
        body["contact"]["callback"] = json!("none");
        call(&a, &u, ACT, body, 200).await;
        let s = state(&a, &t).await;
        assert_eq!(
            s["prospect_inquiries"][0]["details"]["contact"]["permission"],
            false
        );
        assert_eq!(s["first_visit_times"], json!([]));
        assert_eq!(s["first_visit_holds"], json!([]));
    }
}
#[tokio::test]
async fn welcome_staff_cannot_move_a_held_request_to_another_office_or_expose_extra_office_fields()
{
    let (a, t, _) = demo_with_admin().await;
    let s=call(&a,&t,"/api/office/sites",json!({"name":"Practice north","active":true,"code":"NORTH","phone":"555-0110","address":"1 Example Street","email":"private@example.test","directions":"Staff entrance"}),201).await;
    let room =
        json!({"room":"Room 1","site_id":s["id"],"effective":date_at(0),"reason":"Training"});
    let placement = call(&a, &t, "/api/office/rooms", room, 201).await;
    call(&a, &t, PRE, plan(), 409).await;
    let mut q = plan();
    q["site_id"] = s["id"].clone();
    let (u, view) = enter(&a, &issue(&a, &t, q).await).await;
    assert_eq!(
        view["office"],
        json!({"name":"Practice north","phone":"555-0110","address":"1 Example Street"})
    );
    call(&a, &u, ACT, submit(), 200).await;
    let before = state(&a, &t).await;
    let r = &before["prospect_inquiries"][0];
    assert_eq!(r["details"]["site"]["id"], s["id"]);
    let mut change = edit(r, "edit");
    change["details"] = inquiry()["details"].clone();
    call(&a, &t, UPDATE, change, 409).await;
    call(&a,&t,"/api/office/rooms",json!({"room":"Room 1","last_id":placement["id"],"site_id":null,"effective":date_at(2),"reason":"Training"}),409).await;
    assert_eq!(state(&a, &t).await["prospect_inquiries"][0], *r);
}
