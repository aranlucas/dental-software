use super::implants::state;
use super::ortho::{call, date_at};
use super::prospects::{NEW, UPDATE, edit, inquiry};
use super::welcome::{ACT, enter, issue, plan, submit};
use super::*;
const POLICY: &str = "/api/prospects/policy";
const SIM: &str = "/api/prospects/simulate";
fn rule() -> Value {
    json!({"name":"Default inbox","staff_ids":[1],"channel":"","days":2,"weekdays":false,"target_minutes":120})
}
fn policy() -> Value {
    json!({"rules":[rule()],"reason":"Allocate first appointments","confirm":true,"request_id":"reception-route-policy01"})
}
fn incoming(saved: &Value, key: i64) -> Value {
    let mut v = inquiry();
    v["assignee_id"] = Value::Null;
    v["next_on"] = Value::Null;
    v["route"] = json!(true);
    v["policy_id"] = saved["id"].clone();
    v["request_id"] = json!(format!("routed-inquiry-request-{key}"));
    v
}
#[tokio::test]
async fn routing_uses_first_matching_rule_and_fewest_open_inquiries_and_keeps_prior_owners_frozen()
{
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let p = state(&a, &t).await["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["role"] == "receptionist")
        .unwrap()["id"]
        .clone();
    let mut phone = rule();
    phone["channel"] = json!("phone");
    phone["name"] = json!("Incoming call");
    phone["staff_ids"] = json!([p, 1]);
    let mut v = policy();
    v["rules"] = json!([phone, rule()]);
    call(&a, &desk, POLICY, v.clone(), 403).await;
    let saved = call(&a, &t, POLICY, v.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, POLICY, v, 200).await);
    let preview = call(&a, &desk, SIM, json!({"channel":"phone"}), 200).await;
    assert_eq!(preview["assignee"]["id"], p);
    let first = call(&a, &desk, NEW, incoming(&saved, 1), 200).await;
    assert_eq!(first["assignee"]["id"], p);
    assert_eq!(first["routing"], preview);
    assert_eq!(first["next_on"], date_at(2));
    let second = call(&a, &desk, NEW, incoming(&saved, 2), 200).await;
    assert_eq!(second["assignee"]["id"], 1);
    let other = call(&a, &desk, SIM, json!({"channel":"walk_in"}), 200).await;
    assert_eq!(other["rule"], "Default inbox");
    let mut closed = edit(&first, "close");
    closed["next_on"] = Value::Null;
    closed["outcome"] = json!("duplicate");
    call(&a, &desk, UPDATE, closed, 200).await;
    assert_eq!(
        call(&a, &t, NEW, incoming(&saved, 3), 200).await["assignee"]["id"],
        p
    );
    let mut retire = policy();
    retire["rules"] = json!([]);
    retire["request_id"] = json!("routing-archive-prior-release");
    call(&a, &t, POLICY, retire.clone(), 409).await;
    retire["last_id"] = saved["id"].clone();
    let archived = call(&a, &t, POLICY, retire, 200).await;
    assert_eq!(archived["version"], 2);
    call(&a, &desk, NEW, incoming(&saved, 4), 409).await;
    let s = state(&a, &desk).await;
    assert_eq!(s["inquiry_policy"], Value::Null);
    assert_eq!(s["inquiry_routing_versions"], json!([]));
    assert_eq!(s["prospect_inquiries"][1], second);
    assert_eq!(s["prospect_inquiries"].as_array().unwrap().len(), 3);
    assert_eq!(
        call(&a, &desk, NEW, inquiry(), 200).await["routing"]["reason"],
        "manual"
    );
}
#[tokio::test]
async fn routing_protects_versioned_rules_and_excludes_staff_without_current_permissions() {
    let (a, t, db) = demo_with_admin().await;
    let trainee = super::permissions::setup(&a, &t, "receptionist", json!(["outreach"])).await;
    let mut q = policy();
    let s = state(&a, &t).await;
    let r = s["team"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["role"] == "receptionist")
        .unwrap()["id"]
        .clone();
    for ids in [json!([r]), json!([1, 1]), json!([])] {
        q["rules"][0]["staff_ids"] = ids;
        call(&a, &t, POLICY, q.clone(), 422).await;
    }
    let mut other = rule();
    other["name"] = json!("Email inquiries");
    other["channel"] = json!("email");
    q["rules"] = json!([rule(), other]);
    call(&a, &t, POLICY, q.clone(), 422).await;
    q["rules"] = json!([other]);
    let saved = call(&a, &t, POLICY, q, 200).await;
    let default = call(&a, &t, NEW, incoming(&saved, 1), 200).await;
    assert_eq!(default["assignee"], Value::Null);
    assert_eq!(default["routing"]["reason"], "unmatched");
    assert_eq!(default["next_on"], date_at(0));
    let mut manual = incoming(&saved, 2);
    manual["next_on"] = date_at(1);
    call(&a, &t, NEW, manual, 422).await;
    call(&a, &trainee, NEW, incoming(&saved, 3), 403).await;
    db.lock()
        .unwrap()
        .execute("UPDATE staff SET active=0 WHERE id=1", [])
        .unwrap();
    let empty = call(&a, &trainee, SIM, json!({"channel":"email"}), 200).await;
    assert_eq!(empty["assignee"], Value::Null);
    assert_eq!(empty["reason"], "unavailable");
}
#[tokio::test]
async fn routing_visitor_holds_are_due_today_and_policy_replacement_invalidates_live_passes() {
    let (a, t, _) = demo_with_admin().await;
    let saved = call(&a, &t, POLICY, policy(), 200).await;
    let mut p = plan();
    p["assignee_id"] = Value::Null;
    p["route"] = json!(true);
    p["policy_id"] = saved["id"].clone();
    let (x, _) = enter(&a, &issue(&a, &t, p.clone()).await).await;
    call(&a, &x, ACT, submit(), 200).await;
    let (y, _) = enter(&a, &issue(&a, &t, p).await).await;
    let mut q = policy();
    q["last_id"] = saved["id"].clone();
    q["request_id"] = json!("update-follow-up-rules1");
    q["rules"][0]["days"] = json!(3);
    call(&a, &t, POLICY, q, 200).await;
    call(&a, &y, ACT, submit(), 401).await;
    let s = state(&a, &t).await;
    let r = &s["prospect_inquiries"][0];
    assert_eq!(r["routing"]["policy_id"], saved["id"]);
    assert_eq!(r["next_on"], date_at(0));
    assert_eq!(r["assignee"]["id"], 1);
    assert_eq!(s["prospect_inquiries"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn routing_site_and_directory_source_have_to_match_together_and_source_revisions_follow_the_same_root()
 {
    let (a, t, _) = demo_with_admin().await;
    let s = call(
        &a,
        &t,
        "/api/office/sites",
        json!({"name":"South office","active":true,"code":"SOUTH"}),
        201,
    )
    .await;
    let p = call(&a, &t, super::sources::DIR, super::sources::doctor(), 200).await;
    let mut v = policy();
    v["rules"][0]["site_id"] = s["id"].clone();
    v["rules"][0]["source_version_id"] = p["id"].clone();
    let policy = call(&a, &t, POLICY, v, 200).await;
    let mut edit = super::sources::doctor();
    edit["last_id"] = p["id"].clone();
    edit["details"]["organization"] = json!("Revised office");
    edit["reason"] = json!("Changed contact");
    edit["request_id"] = json!("change-office-contact-new01");
    let revised = call(&a, &t, super::sources::DIR, edit, 200).await;
    let mut first = incoming(&policy, 1);
    first["details"]["source_version_id"] = revised["id"].clone();
    let mut second = incoming(&policy, 2);
    second["details"]["site_id"] = s["id"].clone();
    for request in [first, second] {
        let row = call(&a, &t, NEW, request, 200).await;
        assert_eq!(row["routing"]["reason"], "unmatched");
    }
    let mut applied = incoming(&policy, 3);
    applied["details"]["site_id"] = s["id"].clone();
    applied["details"]["source_version_id"] = revised["id"].clone();
    let r = call(&a, &t, NEW, applied, 200).await;
    assert_eq!(r["routing"]["rule"], "Default inbox");
    assert_eq!(r["details"]["source"]["id"], p["id"]);
}
