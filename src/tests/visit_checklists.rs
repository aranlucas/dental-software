use super::implants::state;
use super::ortho::{call, date_at};
use super::preparation::{UPDATE, command, day_board, step};
use super::*;
const RULE: &str = "/api/preparation/rule";
fn publish() -> Value {
    json!({"root_id":null,"previous_id":null,"action":"publish","label":"Prepare station","instruction":"Check the tray card","lead_days":2,"area":"care","visit_type_id":null,"type_revision":null,"request_id":"publish-visit-rule-1","confirm":true})
}
#[tokio::test]
async fn checklist_versions_refresh_decisions_keep_old_wording_and_do_not_hide_open_tasks() {
    let (a, t, _) = demo_with_admin().await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let form = publish();
    call(&a, &doc, RULE, form.clone(), 403).await;
    let old = call(&a, &t, RULE, form.clone(), 200).await;
    assert_eq!(old, call(&a, &t, RULE, form.clone(), 200).await);
    let key = format!("office-{}", old["id"]);
    assert!(
        !day_board(&a, &front)
            .await
            .to_string()
            .contains("tray card")
    );
    let s = step(&a, &doc, &key).await;
    assert_eq!(s["due_on"], date_at(-2));
    call(&a, &doc, UPDATE, command(&s, "review"), 200).await;
    let reviewed = step(&a, &doc, &key).await;
    assert_eq!(reviewed["status"], "review");
    let mut change = form.clone();
    change["root_id"] = old["id"].clone();
    change["previous_id"] = old["id"].clone();
    change["request_id"] = json!("visit-rule-edited-1");
    change["instruction"] = json!("Confirm room and supplies");
    let next = call(&a, &t, RULE, change.clone(), 200).await;
    assert_eq!(next["version"], 2);
    call(&a, &doc, UPDATE, command(&reviewed, "reopen"), 409).await;
    change["request_id"] = json!("visit-rule-edited-2");
    call(&a, &t, RULE, change, 409).await;
    let due = step(&a, &doc, &key).await;
    assert_eq!(due["status"], "changed");
    assert_eq!(due["history"][0]["observation"], form["instruction"]);
    let assigned = call(&a, &doc, UPDATE, command(&due, "assign"), 200).await;
    let retire = json!({"action":"retire","root_id":old["id"],"previous_id":next["id"],"reason":"Review elsewhere","request_id":"retire-visit-rule-3","confirm":true});
    let retired = call(&a, &t, RULE, retire, 200).await;
    let retired_board = day_board(&a, &doc).await;
    assert!(
        !retired_board
            .to_string()
            .contains("Confirm room and supplies")
    );
    assert_eq!(
        retired_board["rows"][0]["other_tasks"],
        json!([assigned["task_id"]])
    );
    assert_eq!(state(&a, &doc).await["tasks"][1]["status"], "open");
    let mut restored = form;
    restored["request_id"] = json!("restore-visit-rule-4");
    restored["root_id"] = old["id"].clone();
    restored["previous_id"] = retired["id"].clone();
    call(&a, &t, RULE, restored, 200).await;
    assert_eq!(
        step(&a, &doc, &key).await["task"]["id"],
        assigned["task_id"]
    );
    assert_eq!(state(&a, &doc).await["preparation_rules"], json!([]));
}
#[tokio::test]
async fn visit_checklists_match_the_saved_type_and_validate_scope_and_overlapping_labels() {
    let (a, t, _) = demo_with_admin().await;
    let kind=call(&a,&t,"/api/office/types",json!({"name":"Initial consult","active":true,"reason":"New patient","minutes":45,"color":"teal","priority":"normal","provider":"","room":""}),201).await;
    let mut form = publish();
    form["visit_type_id"] = kind["id"].clone();
    form["type_revision"] = json!(2);
    call(&a, &t, RULE, form.clone(), 409).await;
    form["type_revision"] = kind["revision"].clone();
    let root = call(&a, &t, RULE, form.clone(), 200).await;
    let key = format!("office-{}", root["id"]);
    assert!(!day_board(&a, &t).await.to_string().contains("tray card"));
    let visit = state(&a, &t).await["appointments"][0].clone();
    call(&a,&t,"/api/appointments/2/edit",json!({"expected_appointment":visit,"visit_type_id":kind["id"],"expected_visit_type_revision":kind["revision"]}),200).await;
    let list = day_board(&a, &t).await;
    assert_eq!(
        list["rows"][0]["steps"].as_array().unwrap().last().unwrap()["key"],
        key
    );
    assert!(!list["rows"][1].to_string().contains("tray card"));
    let mut overlap = publish();
    overlap["request_id"] = json!("bad-overlap-visit-9");
    call(&a, &t, RULE, overlap.clone(), 409).await;
    overlap["lead_days"] = json!(180);
    call(&a, &t, RULE, overlap, 422).await;
    form["previous_id"] = root["id"].clone();
    form["root_id"] = root["id"].clone();
    form["area"] = json!("desk");
    form["request_id"] = json!("visit-checklist-changed-area");
    call(&a, &t, RULE, form, 422).await;
}
