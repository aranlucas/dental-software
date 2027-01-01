use super::*;
const GROUPS: &str = "/api/access/groups";
const ASSIGN: &str = "/api/access/assign";
const S: &str = "/api/state";
const PW: &str = "Example-only-passphrase-111!";
async fn call(a: &Router, t: &str, path: &str, v: Value, code: u16) -> Value {
    let (s, out) =
        authenticated_request(a, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, code, "{path} {}", out["error"]);
    out
}
async fn login(a: &Router, role: &str) -> String {
    let (s, v) = request(
        a,
        "POST",
        "/api/auth/login",
        json!({"username":role,"password":PW}),
    )
    .await;
    assert_eq!(s, 200);
    v["token"].as_str().unwrap().to_owned()
}
fn draft(role: &str, blocked: Value) -> Value {
    json!({"name":"Training","role":role,"reason":"Restricted training","blocked":blocked,"archive":false,"confirm":true})
}
fn bind(g: &Value, id: i64) -> Value {
    json!({"role":g["role"],"group_id":g["id"],"revision":g["revision"],"staff":[{"id":id,"assignment_id":0,"active":true}],"reason":"Onboarding","confirm":true})
}
pub(super) async fn setup(a: &Router, t: &str, role: &str, blocked: Value) -> String {
    let first = demo_staff(a, t, role).await;
    let g = call(a, t, GROUPS, draft(role, blocked), 200).await;
    let id = call(a, t, S, Value::Null, 200).await["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["name"] == role && member["role"] == role)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    call(a, t, ASSIGN, bind(&g["group"], id), 200).await;
    call(a, &first, S, Value::Null, 401).await;
    login(a, role).await
}
#[tokio::test]
async fn permissions_membership_is_private_versioned_and_atomic_and_revokes_old_sessions() {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    call(&a, &bill, GROUPS, Value::Null, 403).await;
    call(&a, &desk, GROUPS, draft("billing", json!(["refund"])), 403).await;
    for (role, rights) in [
        ("admin", json!(["tasks"])),
        ("read_only", json!(["tasks"])),
        ("billing", json!(["portal"])),
        ("billing", json!(["tasks", "tasks"])),
        ("billing", json!([])),
    ] {
        call(&a, &t, GROUPS, draft(role, rights), 422).await;
    }
    let group = call(
        &a,
        &t,
        GROUPS,
        draft("billing", json!(["adjust", "refund"])),
        200,
    )
    .await;
    let g = &group["group"];
    let req = bind(g, 2);
    let mut wrong = req.clone();
    wrong["staff"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":3,"assignment_id":0,"active":true}));
    call(&a, &t, ASSIGN, wrong, 409).await;
    assert!(call(&a, &bill, S, Value::Null, 200).await["my_permissions"].is_null());
    call(&a, &t, ASSIGN, req.clone(), 200).await;
    call(&a, &t, ASSIGN, req, 409).await;
    call(&a, &bill, S, Value::Null, 401).await;
    let new = login(&a, "billing").await;
    let st = call(&a, &new, S, Value::Null, 200).await;
    assert_eq!(st["my_permissions"]["blocked"].as_array().unwrap().len(), 2);
    assert!(st.get("permission_groups").is_none() && st.get("permission_memberships").is_none());
    assert!(!st.to_string().contains("Restricted training"));
    assert!(call(&a, &desk, S, Value::Null, 200).await["my_permissions"].is_null());
    let mut change = draft("billing", json!(["refund"]));
    change["id"] = g["id"].clone();
    change["revision"] = json!(1);
    change["member_ids"] = json!([]);
    call(&a, &t, GROUPS, change.clone(), 409).await;
    change["member_ids"] = json!([2]);
    change["archive"] = json!(true);
    call(&a, &t, GROUPS, change.clone(), 409).await;
    change["archive"] = json!(false);
    assert_eq!(call(&a, &t, GROUPS, change.clone(), 200).await["ended"], 1);
    call(&a, &new, S, Value::Null, 401).await;
    call(&a, &t, GROUPS, change.clone(), 409).await;
    let view = call(&a, &t, GROUPS, Value::Null, 200).await;
    assert_eq!(view["groups"][0]["events"].as_array().unwrap().len(), 2);
    assert_eq!(view["history"].as_array().unwrap().len(), 1);
    let remove = json!({"group_id":null,"role":"billing","staff":[{"id":2,"assignment_id":view["history"][0]["id"],"active":true}],"reason":"Training complete","confirm":true});
    call(&a, &t, ASSIGN, remove, 200).await;
    change["archive"] = json!(true);
    change["member_ids"] = json!([]);
    change["revision"] = json!(2);
    let archived = call(&a, &t, GROUPS, change, 200).await;
    let mut old = bind(&archived["group"], 2);
    old["staff"][0]["assignment_id"] =
        call(&a, &t, GROUPS, Value::Null, 200).await["history"][1]["id"].clone();
    call(&a, &t, ASSIGN, old, 409).await;
    assert!(
        call(&a, &login(&a, "billing").await, S, Value::Null, 200).await["my_permissions"]
            .is_null()
    );
}
#[tokio::test]
async fn permissions_restricted_clinician_cannot_complete_a_visit_or_use_an_indirect_recall_write()
{
    let (a, t, _) = demo_with_admin().await;
    let c = setup(&a, &t, "clinician", json!(["recall"])).await;
    let plan = json!({"request_id":"recare-permissions-0001","name":"Preventive","codes":["demo-exam"],"automatic":true,"interval_months":6,"interval_days":1,"duration_minutes":45});
    call(&a, &t, "/api/recare/types", plan, 200).await;
    let before = call(&a, &t, S, Value::Null, 200).await;
    let result = call(&a, &c, "/api/procedures/3/complete", json!({}), 403).await;
    assert!(result["error"].as_str().unwrap().contains("recall"));
    let after = call(&a, &t, S, Value::Null, 200).await;
    for k in [
        "appointments",
        "procedures",
        "ledger",
        "recalls",
        "recare_events",
    ] {
        assert_eq!(before[k], after[k])
    }
    assert_eq!(after["audit"][0]["action"], "denied_operation");
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    assert_eq!(
        call(&a, &t, S, Value::Null, 200).await["ledger"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[tokio::test]
async fn permissions_blocked_allocation_reverts_a_partially_posted_family_credit() {
    let (a, t, db) = demo_with_admin().await;
    let b = setup(&a, &t, "billing", json!(["payments"])).await;
    {
        let c = db.lock().unwrap();
        let mut member = record(&c, "patients", 4).unwrap_or_default();
        member["guarantor_id"] = json!(1);
        save(&c, "patients", 4, &member).unwrap_or_else(|e| panic!("{}", e.1));
    }
    let cash = json!({"patient_id":1,"amount_cents":9600,"kind":"payment","description":"Example payment"});
    let credit = call(&a, &t, "/api/ledger", cash.clone(), 201).await;
    call(&a, &b, "/api/ledger", cash, 403).await;
    let before = call(&a, &t, S, Value::Null, 200).await;
    let transfer = json!({"guarantor_id":1,"from_id":1,"to_id":4,"credit_id":credit["id"],"amount_cents":5000,"reason":"Family request","request_id":"Family-transfer-100","confirm":true});
    call(&a, &b, "/api/cashier/transfer", transfer.clone(), 403).await;
    let after = call(&a, &t, S, Value::Null, 200).await;
    for k in ["allocations", "ledger", "credit_transfers"] {
        assert_eq!(before[k], after[k])
    }
    call(&a, &t, "/api/cashier/transfer", transfer, 201).await;
}
#[tokio::test]
async fn permissions_separate_reception_actions_and_clear_on_base_role_change() {
    let (a, t, _) = demo_with_admin().await;
    let d = setup(
        &a,
        &t,
        "receptionist",
        json!(["new_patient", "cancel", "portal"]),
    )
    .await;
    call(
        &a,
        &d,
        "/api/patients",
        json!({"name":"Fictional person"}),
        403,
    )
    .await;
    call(
        &a,
        &d,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[],"show_balance":false}),
        403,
    )
    .await;
    let created = call(
        &a,
        &d,
        "/api/appointments",
        appointment(1, "Dr. Morgan", "Room 2", "08:00", "08:30"),
        201,
    )
    .await;
    let edits = format!("/api/appointments/{}", created["id"]);
    let (s, v) = authenticated_request(
        &a,
        &d,
        "PUT",
        &edits,
        json!({"expected_appointment":created,"status":"cancelled"}),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    let (s, _) =
        authenticated_request(&a, &t, "PUT", "/api/staff/2", json!({"role":"billing"})).await;
    assert_eq!(s, 200);
    call(&a, &d, S, Value::Null, 401).await;
    let state = call(&a, &login(&a, "receptionist").await, S, Value::Null, 200).await;
    assert!(state["my_permissions"].is_null());
    assert!(call(&a, &t, GROUPS, Value::Null, 200).await["history"][1]["group_id"].is_null());
}
#[tokio::test]
async fn permissions_new_staff_are_restricted_from_first_sign_in_without_partial_accounts() {
    let (a, t, _) = demo_with_admin().await;
    let group = call(&a, &t, GROUPS, draft("billing", json!(["charges"])), 200).await;
    let mut staff = json!({"role":"billing","display_name":"Front counter","username":"trainee","password":PW,"permission_group":{"group_id":group["group"]["id"],"revision":7,"reason":"New hire","confirm":true}});
    call(&a, &t, "/api/staff", staff.clone(), 409).await;
    staff["permission_group"]["revision"] = json!(1);
    staff["role"] = json!("admin");
    call(&a, &t, "/api/staff", staff.clone(), 409).await;
    assert_eq!(
        call(&a, &t, "/api/staff", Value::Null, 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    staff["role"] = json!("billing");
    call(&a, &t, "/api/staff", staff, 201).await;
    let b = login(&a, "trainee").await;
    assert_eq!(
        call(&a, &b, S, Value::Null, 200).await["my_permissions"]["name"],
        "Training"
    );
    let mut row =
        json!({"patient_id":1,"kind":"charge","amount_cents":300,"description":"Desk training"});
    call(&a, &b, "/api/ledger", row.clone(), 403).await;
    row["kind"] = json!("payment");
    call(&a, &b, "/api/ledger", row, 201).await;
}
