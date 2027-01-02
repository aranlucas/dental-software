use super::implants::state;
use super::ortho::call;
use super::surgery_time::begin;
use super::surgical_agents::{SAVE, administration, end, gas};
use super::*;
const PANEL: &str = "/api/surgery/panels";
fn panel() -> Value {
    json!({"title":"Office list","action":"publish","request_id":"new-surgery-panel-1","confirm":true,"rows":[
  {"name":"Compound F","formulation":"Fictional preparation A","category":"medication","unit":"mg","route":"Example route"},
  {"name":"Gas F","category":"gas","formulation":"Fictional preparation A","unit":"%","route":"Example route"}]})
}
fn status(p: &Value, action: &str) -> Value {
    json!({"action":action,"previous_id":p["id"],"reason":"Review list","confirm":true,"request_id":format!("surgical-panel-{action}-{}",p["id"])})
}
#[tokio::test]
async fn surgical_panels_keep_identifier_only_versions_and_enforce_admin_and_duplicates() {
    let (a, t, _) = demo_with_admin().await;
    for role in ["clinician", "read_only", "receptionist", "billing"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, PANEL, panel(), 403).await;
    }
    for (k, value) in [
        ("amount", json!("10")),
        ("instructions", json!("Other")),
        ("unit", json!("L/min")),
        ("formulation", json!("")),
        ("category", json!("unknown")),
    ] {
        let mut q = panel();
        q["rows"][0][k] = value;
        call(&a, &t, PANEL, q, 422).await;
    }
    let first = call(&a, &t, PANEL, panel(), 200).await;
    assert_eq!(call(&a, &t, PANEL, panel(), 200).await, first);
    let mut next = panel();
    next["request_id"] = json!("new-surgery-panel-2");
    call(&a, &t, PANEL, next.clone(), 409).await;
    next["previous_id"] = first["id"].clone();
    call(&a, &t, PANEL, next.clone(), 422).await;
    next["reason"] = json!("Changed formulation");
    next["rows"][0]["formulation"] = json!("Preparation B");
    let updated = call(&a, &t, PANEL, next, 200).await;
    assert_eq!(updated["version"], 2);
    assert_eq!(updated["panel_id"], first["id"]);
    call(&a, &t, PANEL, status(&first, "retire"), 409).await;
    let retired = call(&a, &t, PANEL, status(&updated, "retire"), 200).await;
    let active = call(&a, &t, PANEL, status(&retired, "restore"), 200).await;
    assert_eq!(active["rows"], updated["rows"]);
    assert_eq!(active["version"], 4);
    assert_eq!(state(&a, &t).await["surgery_panel_versions"][0], first);
}
#[tokio::test]
async fn surgical_panels_require_current_matching_fields_for_new_entries_and_keep_signed_provenance()
 {
    let (a, t, _) = demo_with_admin().await;
    let u = demo_staff(&a, &t, "clinician").await;
    let p = call(&a, &t, PANEL, panel(), 200).await;
    let e = begin(&a, &t).await;
    let mut q = administration(&e, 2, "09:04", "0.4");
    q["panel"] = json!({"version_id":p["id"],"position":2});
    call(&a, &u, SAVE, q.clone(), 409).await;
    q["panel"]["position"] = json!(1);
    let mut changed = q.clone();
    changed["agent"]["unit"] = json!("mcg");
    call(&a, &u, SAVE, changed, 409).await;
    let signed = call(&a, &u, SAVE, q, 200).await;
    let mut next = gas(&e, 3, "09:22");
    next["panel"] = json!({"version_id":p["id"],"position":2});
    let started = call(&a, &u, SAVE, next, 200).await;
    call(&a, &t, PANEL, status(&p, "retire"), 200).await;
    let mut stale = administration(&e, 4, "09:27", "0.1");
    stale["panel"] = json!({"version_id":p["id"],"position":1});
    call(&a, &u, SAVE, stale, 409).await;
    let stopped = call(&a, &u, SAVE, end(&e, 4, &started, "09:33"), 200).await;
    assert_eq!(stopped["panel"], started["panel"]);
    assert_eq!(signed["panel"]["title"], "Office list");
    assert_eq!(signed["panel"]["version"], 1);
    assert_eq!(state(&a, &t).await["surgery_events"][2], signed);
}
