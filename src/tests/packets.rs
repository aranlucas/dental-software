use super::*;
use chrono::Months;
const CREATE: &str = "/api/packets/create";
const PREPARE: &str = "/api/packets/prepare";
async fn send(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
pub(super) async fn read(app: &Router, t: &str, date: NaiveDate, status: u16) -> Value {
    let (s, out) = authenticated_request(
        app,
        t,
        "GET",
        &format!("/api/packets/due?day={date}&patient_id=1"),
        Value::Null,
    )
    .await;
    assert_eq!(s, status, "{out}");
    out["rows"].clone()
}
pub(super) async fn template(app: &Router, t: &str, label: &str) -> Value {
    send(
        app,
        t,
        "/api/form-templates/create",
        json!({"title":label,"kind":"consent","body":"Please read","fields":[]}),
        201,
    )
    .await
}
pub(super) async fn sign(app: &Router, t: &str, id: &Value) -> Value {
    send(app,t,&format!("/api/patient-forms/{id}/finalize"),json!({"revision":1,"signer_name":"Alex Rivera","signer_role":"patient","guardian_relationship":"",
    "acknowledged":true,"signature_method":"typed","strokes":[]}),200).await
}
pub(super) fn packet(template: &Value) -> Value {
    json!({"name":"First visit","audience":"new","frequency":"visit","interval":0,"on_update":true,"template_ids":[template["id"]]})
}
pub(super) fn request_forms(q: &Value) -> Value {
    json!({"request_id":"test-enamel-prepare-1","preview":q})
}
fn today() -> NaiveDate {
    Local::now().date_naive()
}

#[tokio::test]
async fn packets_are_scoped_to_visits_and_refuse_replays_against_newer_forms() {
    let (app, t, _) = demo_with_admin().await;
    let doctor = demo_staff(&app, &t, "clinician").await;
    let front = demo_staff(&app, &t, "receptionist").await;
    let reader = demo_staff(&app, &t, "read_only").await;
    let a = template(&app, &t, "First visit").await;
    let b = template(&app, &t, "Second consent").await;
    let mut input = packet(&a);
    input["template_ids"] = json!([a["id"], b["id"]]);
    send(&app, &doctor, CREATE, input.clone(), 403).await;
    send(&app, &t, CREATE, input, 201).await;
    read(&app, &front, today(), 403).await;
    let rows = read(&app, &doctor, today(), 200).await;
    assert_eq!(rows.as_array().unwrap().len(), 1);
    let q = &rows[0];
    assert_eq!(q["appointment_id"], 2);
    assert_eq!(q["lines"][1]["status"], "due");
    let mut stale = request_forms(q);
    stale["preview"]["patient_id"] = json!(4);
    send(&app, &t, PREPARE, stale, 409).await;
    let v = request_forms(q);
    send(&app, &reader, PREPARE, v.clone(), 403).await;
    let prepared = send(&app, &doctor, PREPARE, v.clone(), 200).await;
    assert_eq!(prepared["form_ids"].as_array().unwrap().len(), 2);
    assert_eq!(send(&app, &doctor, PREPARE, v.clone(), 200).await, prepared);
    let mut again = v.clone();
    again["request_id"] = json!("another-unique-key");
    send(&app, &doctor, PREPARE, again, 409).await;
    sign(&app, &doctor, &prepared["form_ids"][1]).await;
    let due = read(&app, &reader, today(), 200).await;
    assert_eq!(due[0]["lines"][1]["status"], "current");
    assert_eq!(due[0]["lines"][0]["status"], "ready");
    let (s, hidden) = authenticated_request(&app, &front, "GET", "/api/state", Value::Null).await;
    assert_eq!(s, 200);
    assert_eq!(hidden["form_packets"], json!([]));
    assert_eq!(hidden["form_dispatches"], json!([]));
    send(&app, &t, "/api/form_packets", json!({}), 404).await;
}

#[tokio::test]
async fn calendar_renewals_exclude_corrections_and_template_changes_are_explicit() {
    let (app, t, db) = demo_with_admin().await;
    let a = template(&app, &t, "Check-in consent").await;
    let mut input = packet(&a);
    input["frequency"] = json!("months");
    input["interval"] = json!(3);
    let created = send(&app, &t, CREATE, input.clone(), 201).await;
    let q = read(&app, &t, today(), 200).await;
    let prepared = send(&app, &t, PREPARE, request_forms(&q[0]), 200).await;
    let id = &prepared["form_ids"][0];
    let signed = sign(&app, &t, id).await;
    let next = today().checked_add_months(Months::new(3)).unwrap();
    let before = read(&app, &t, next.pred_opt().unwrap(), 200).await;
    assert_eq!(before[0]["lines"][0]["status"], "current");
    assert_eq!(before[0]["lines"][0]["next"], next.to_string());
    let correction = send(
        &app,
        &t,
        &format!("/api/patient-forms/{id}/correct"),
        json!({"revision":signed["revision"],"reason":"Confirm detail"}),
        201,
    )
    .await;
    assert_ne!(correction["id"], *id);
    let due = read(&app, &t, next, 200).await;
    assert_eq!(due[0]["lines"][0]["status"], "due");
    send(&app,&t,&format!("/api/form-templates/{}/versions",a["id"]),json!({"title":"Revised consent","body":"Please review","kind":"consent","fields":[],"revision":1}),200).await;
    let after = read(&app, &t, today(), 200).await;
    assert_eq!(after[0]["lines"][0]["status"], "due");
    let mut req = request_forms(&due[0]);
    req["request_id"] = json!("request-newer-vers-2");
    send(&app, &t, PREPARE, req, 409).await;
    input["previous_id"] = created["id"].clone();
    input["revision"] = json!(1);
    input["on_update"] = json!(false);
    let version2 = send(&app, &t, CREATE, input.clone(), 201).await;
    assert_eq!(version2["version"], 2);
    send(&app, &t, CREATE, input, 409).await;
    let rows = read(&app, &t, today(), 200).await;
    assert_eq!(rows[0]["lines"][0]["status"], "current");
    let c = db.lock().unwrap();
    assert_eq!(
        record(&c, "patient_forms", id.as_i64().unwrap()).unwrap_or_default(),
        signed
    );
}

#[tokio::test]
async fn disabled_templates_stop_a_partial_packet_and_its_audit_trail() {
    let (app, t, db) = demo_with_admin().await;
    let a = template(&app, &t, "First consent").await;
    let b = template(&app, &t, "Disable me").await;
    let mut input = packet(&a);
    input["template_ids"] = json!([a["id"], a["id"]]);
    send(&app, &t, CREATE, input.clone(), 422).await;
    input["template_ids"] = json!([a["id"], b["id"]]);
    let enabled = send(&app, &t, CREATE, input, 201).await;
    let (s, _) = authenticated_request(
        &app,
        &t,
        "PUT",
        &format!("/api/form-templates/{}", b["id"]),
        json!({"active":false,"revision":1}),
    )
    .await;
    assert_eq!(s, 200);
    let q = read(&app, &t, today(), 200).await;
    assert_eq!(q[0]["lines"][1]["status"], "unavailable");
    let count = || {
        db.lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let prior = count();
    send(&app, &t, PREPARE, request_forms(&q[0]), 409).await;
    assert_eq!(count(), prior);
    assert!(list(&db.lock().unwrap(), "patient_forms").is_ok_and(|f| f.is_empty()));
    send(
        &app,
        &t,
        &format!("/api/packets/{}/archive", enabled["id"]),
        json!({"revision":1,"reason":"Use a different form"}),
        200,
    )
    .await;
    assert_eq!(read(&app, &t, today(), 200).await, json!([]));
}
#[tokio::test]
async fn packets_match_inclusive_age_on_the_review_date_and_exclude_unknown_birthdays() {
    let (a, t, db) = demo_with_admin().await;
    let mut v = packet(&template(&a, &t, "Fictional intake").await);
    v["frequency"] = json!("once");
    v["criteria"] = json!({"min_age":18,"max_age":18});
    send(&a, &t, CREATE, v, 201).await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.dob','2060-07-10') WHERE kind='patients' AND id=1",[]).unwrap();
    let birthday = NaiveDate::from_ymd_opt(2078, 7, 10).unwrap();
    for (delta, due) in [(-1, false), (0, true), (364, true), (365, false)] {
        let out = read(&a, &t, birthday + chrono::Duration::days(delta), 200).await;
        assert_eq!(!out.as_array().unwrap().is_empty(), due);
        if due {
            assert_eq!(out[0]["qualification"]["matched"], json!({"age":18}));
            assert_eq!(out[0]["appointment_id"], Value::Null);
        }
    }
    let old = read(&a, &t, birthday, 200).await;
    db.lock()
        .unwrap()
        .execute(
            "UPDATE records SET data=json_set(data,'$.dob',null) WHERE kind='patients' AND id=1",
            [],
        )
        .unwrap();
    assert_eq!(read(&a, &t, birthday, 200).await, json!([]));
    send(&a, &t, PREPARE, request_forms(&old[0]), 409).await;
}

#[tokio::test]
async fn packet_filters_match_any_choice_within_a_group_and_require_every_configured_group() {
    use super::preparation::step;
    let (a, t, db) = demo_with_admin().await;
    let mut v = packet(&template(&a, &t, "Visit check-in").await);
    v["frequency"] = json!("once");
    let west = send(
        &a,
        &t,
        "/api/office/sites",
        json!({"name":"West","active":true,"code":"WEST"}),
        201,
    )
    .await;
    send(
        &a,
        &t,
        "/api/office/rooms",
        json!({"room":"Room 1","site_id":west["id"],"effective":today(),"reason":"Test setup"}),
        201,
    )
    .await;
    let kind=send(&a,&t,"/api/office/types",json!({"name":"Intake","active":true,"reason":"New patient","minutes":45,"color":"teal","priority":"normal"}),201).await;
    v["criteria"] = json!({"min_age":0,"max_age":130,"providers":["Dr. Morgan"],"codes":["demo-alt"," demo-exam "],"visit_type_ids":[kind["id"]],"office_ids":[west["id"]]});
    let cfg = send(&a, &t, CREATE, v, 201).await;
    assert_eq!(cfg["criteria"]["codes"], json!(["DEMO-ALT", "DEMO-EXAM"]));
    assert_eq!(read(&a, &t, today(), 200).await, json!([]));
    let set = |key: &str, value: Value| {
        db.lock().unwrap().execute("UPDATE records SET data=json_set(data,?1,json(?2)) WHERE kind='appointments' AND id=2",params![format!("$.{key}"),value.to_string()]).unwrap();
    };
    set("procedure_ids", json!([3]));
    assert_eq!(read(&a, &t, today(), 200).await, json!([]));
    set("visit_type_id", kind["id"].clone());
    let actual = read(&a, &t, today(), 200).await;
    let matched = &actual[0]["qualification"]["matched"];
    assert_eq!(matched["services"], json!([{"id":3,"code":"DEMO-EXAM"}]));
    assert_eq!(matched["office_id"], west["id"]);
    assert_eq!(matched["visit_type_id"], kind["id"]);
    assert_eq!(matched["providers"], json!(["Dr. Morgan"]));
    assert_eq!(step(&a, &t, "forms").await["warning"], true);
    let request = request_forms(&actual[0]);
    for (k, value, reset) in [
        ("provider", json!("Another provider"), json!("Dr. Morgan")),
        ("operatory", json!("Room 2"), json!("Room 1")),
        ("procedure_ids", json!([6]), json!([3])),
        ("visit_type_id", Value::Null, kind["id"].clone()),
    ] {
        set(k, value);
        assert_eq!(read(&a, &t, today(), 200).await, json!([]), "{k}");
        send(&a, &t, PREPARE, request.clone(), 409).await;
        set(k, reset);
    }
    set("provider", json!("Another provider"));
    set("secondary_provider", json!("Dr. Morgan"));
    let again = read(&a, &t, today(), 200).await;
    assert_eq!(again[0]["qualification"]["matched"], *matched);
    send(&a, &t, PREPARE, request, 409).await;
    let saved = send(&a, &t, PREPARE, request_forms(&again[0]), 200).await;
    assert_eq!(saved["appointment_id"], 2);
    sign(&a, &t, &saved["form_ids"][0]).await;
    assert_eq!(step(&a, &t, "forms").await["warning"], false);
}

#[tokio::test]
async fn packet_filters_reject_malformed_values_and_invalid_revisions_leave_the_prior_version_live()
{
    let (a, t, _) = demo_with_admin().await;
    let mut v = packet(&template(&a, &t, "Template").await);
    let first = send(&a, &t, CREATE, v.clone(), 201).await;
    v["previous_id"] = first["id"].clone();
    v["revision"] = first["revision"].clone();
    for bad in [
        json!({"min_age":2,"max_age":1}),
        json!({"min_age":-1}),
        json!({"max_age":151}),
        json!({"min_age":2.5}),
        json!({"office_ids":["1"]}),
        json!({"codes":["P","p"]}),
        json!({"codes":[""]}),
        json!({"codes":["a b"]}),
        json!({"codes":vec!["ANY";101]}),
        json!({"providers":["Dr. Morgan","Dr. Morgan"]}),
        json!({"providers":["Unavailable doctor"]}),
        json!({"include_private":true}),
        Value::Null,
    ] {
        v["criteria"] = bad;
        send(&a, &t, CREATE, v.clone(), 422).await;
    }
    let out = read(&a, &t, today(), 200).await;
    assert_eq!(out[0]["packet_id"], first["id"]);
    v["criteria"] = json!({"codes":["Z1"]});
    send(&a, &t, CREATE, v.clone(), 201).await;
    assert_eq!(read(&a, &t, today(), 200).await, json!([]));
    send(&a, &t, PREPARE, request_forms(&out[0]), 409).await;
}

#[tokio::test]
async fn packet_preparation_rechecks_changed_identity_even_when_the_same_filters_still_match() {
    let (a, t, db) = demo_with_admin().await;
    let mut v = packet(&template(&a, &t, "Form").await);
    v["criteria"] = json!({"min_age":0});
    send(&a, &t, CREATE, v, 201).await;
    let shown = read(&a, &t, today(), 200).await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.name','Alex Updated') WHERE kind='patients' AND id=1",[]).unwrap();
    let fresh = read(&a, &t, today(), 200).await;
    assert_ne!(
        fresh[0]["qualification"]["proof"],
        shown[0]["qualification"]["proof"]
    );
    send(&a, &t, PREPARE, request_forms(&shown[0]), 409).await;
    let d = send(&a, &t, PREPARE, request_forms(&fresh[0]), 200).await;
    assert!(!d.to_string().contains("Alex Updated"));
    assert!(!d.to_string().contains("1990-04-12"));
}
#[tokio::test]
async fn the_selected_day_only_uses_form_dispatches_of_the_patients_under_review() {
    let (a, t, db) = demo_with_admin().await;
    let tpl = template(&a, &t, "Check an appointment").await;
    send(&a, &t, CREATE, packet(&tpl), 201).await;
    let initial = read(&a, &t, today(), 200).await;
    let dispatch = send(&a, &t, PREPARE, request_forms(&initial[0]), 200).await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.form_ids',null) WHERE kind='form_dispatches' AND id=?1",[dispatch["id"].as_i64().unwrap()]).unwrap();
    let path = format!("/api/packets/due?day={}&patient_id=4", today());
    let (status, view) = authenticated_request(&a, &t, "GET", &path, Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(view["rows"][0]["appointment_id"], 5);
    assert_eq!(view["people"].as_object().unwrap().len(), 1);
    assert!(view["people"]["1"].is_null());
    let other = format!("/api/packets/due?day={}", today().succ_opt().unwrap());
    let (status, view) = authenticated_request(&a, &t, "GET", &other, Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(view["people"], json!({}));
    read(&a, &t, today(), 422).await;
}
const GROUP_REVIEW: &str = "/api/packets/batch-preview";
const GROUP_SAVE: &str = "/api/packets/batch";
async fn daily(a: &Router, t: &str) -> Value {
    let o = super::ortho::call(
        a,
        t,
        &format!("/api/packets/due?day={}", today()),
        Value::Null,
        200,
    )
    .await;
    json!({"day":today(),"previews":o["rows"]})
}
async fn prepare_group(a: &Router, t: &str, mut selection: Value) -> Value {
    let preview = send(a, t, GROUP_REVIEW, selection.clone(), 200).await;
    selection["digest"] = preview["digest"].clone();
    selection["confirm"] = json!(true);
    selection["request_id"] = json!("prepare-all-forms-001");
    selection
}
#[tokio::test]
async fn batch_preparation_coalesces_shared_forms_and_preserves_per_visit_links() {
    let (a, t, db) = demo_with_admin().await;
    let doctor = demo_staff(&a, &t, "clinician").await;
    let shared = template(&a, &t, "Policies").await;
    let annual = template(&a, &t, "Update").await;
    let cfg = packet(&shared);
    let one = send(&a, &t, CREATE, cfg.clone(), 201).await;
    let mut once = cfg.clone();
    once["name"] = json!("New patient");
    once["frequency"] = json!("once");
    once["template_ids"] = json!([shared["id"], annual["id"]]);
    send(&a, &t, CREATE, once, 201).await;
    let mut visit = cfg;
    visit["name"] = json!("At check-in");
    send(&a, &t, CREATE, visit, 201).await;
    // Three patients, one with two prompt visits on the same day.
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.patient_id',1) WHERE kind='appointments' AND id=11",[]).unwrap();
    let selected = daily(&a, &doctor).await;
    let result = send(&a, &doctor, GROUP_REVIEW, selected.clone(), 200).await;
    let plan = &result["preview"];
    assert_eq!(plan["people"], 3);
    assert_eq!(plan["packets"], 12);
    assert_eq!(plan["forms"], 7);
    assert_eq!(plan["shared"], 9);
    assert_eq!(plan["visits"].as_array().unwrap().len(), 4);
    assert_eq!(plan["visits"][0]["forms"].as_array().unwrap().len(), 2);
    assert_eq!(plan["visits"][3]["forms"].as_array().unwrap().len(), 1);
    assert_eq!(
        plan["visits"][3]["forms"][0]["sources"][0]["packet_id"],
        one["id"]
    );
    let state = super::implants::state(&a, &t).await;
    assert_eq!(state["patient_forms"], json!([]));
    let v = prepare_group(&a, &doctor, selected).await;
    let posted = send(&a, &doctor, GROUP_SAVE, v.clone(), 200).await;
    assert_eq!(posted["forms"], 7);
    assert_eq!(send(&a, &doctor, GROUP_SAVE, v.clone(), 200).await, posted);
    send(&a, &t, GROUP_SAVE, v.clone(), 409).await;
    let mut stale = v;
    stale["request_id"] = json!("prepare-all-forms-002");
    send(&a, &doctor, GROUP_SAVE, stale, 409).await;
    let rows = daily(&a, &doctor).await;
    for q in rows["previews"].as_array().unwrap() {
        for line in q["lines"].as_array().unwrap() {
            assert_eq!(line["status"], "ready");
        }
    }
    let state = super::implants::state(&a, &t).await;
    assert_eq!(state["patient_forms"].as_array().unwrap().len(), 7);
    assert_eq!(state["form_dispatches"].as_array().unwrap().len(), 4);
    assert_eq!(state["form_preparations"].as_array().unwrap().len(), 1);
    assert_eq!(state["ledger"], json!([]));
    assert!(!posted.to_string().contains("Alex Rivera"));
    for e in state["form_dispatches"].as_array().unwrap() {
        for id in e["form_ids"].as_array().unwrap() {
            let f = state["patient_forms"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["id"] == *id)
                .unwrap();
            assert_eq!(f["patient_id"], e["patient_id"]);
            assert_eq!(f["answers"], json!({}));
        }
    }
}

#[tokio::test]
async fn a_concurrent_signature_or_a_late_storage_error_rolls_back_the_whole_packet_batch() {
    let (a, t, db) = demo_with_admin().await;
    let tpl = template(&a, &t, "Before visit").await;
    send(&a, &t, CREATE, packet(&tpl), 201).await;
    let selection = daily(&a, &t).await;
    let mut req = prepare_group(&a, &t, selection.clone()).await;
    let digest = req["digest"].take();
    req["digest"] = json!("old");
    send(&a, &t, GROUP_SAVE, req.clone(), 409).await;
    req["digest"] = digest;
    req["confirm"] = json!(false);
    send(&a, &t, GROUP_SAVE, req.clone(), 422).await;
    req["confirm"] = json!(true);
    db.lock().unwrap().execute_batch("CREATE TRIGGER block_packet BEFORE INSERT ON records WHEN NEW.kind='form_preparations' BEGIN SELECT RAISE(ABORT,'late error'); END;").unwrap();
    send(&a, &t, GROUP_SAVE, req.clone(), 500).await;
    db.lock()
        .unwrap()
        .execute_batch("DROP TRIGGER block_packet")
        .unwrap();
    let s = super::implants::state(&a, &t).await;
    for k in ["form_dispatches", "form_preparations", "patient_forms"] {
        assert_eq!(s[k], json!([]));
    }
    let row = &selection["previews"][3];
    let dispatched = send(&a, &t, PREPARE, request_forms(row), 200).await;
    let id = &dispatched["form_ids"][0];
    send(&a,&t,&format!("/api/patient-forms/{id}/finalize"),json!({"revision":1,"signer_name":"Robin Patel","signer_role":"patient","acknowledged":true,"signature_method":"typed","strokes":[]}),200).await;
    send(&a, &t, GROUP_SAVE, req, 409).await;
    let s = super::implants::state(&a, &t).await;
    assert_eq!(s["form_dispatches"].as_array().unwrap().len(), 1);
    assert_eq!(s["patient_forms"].as_array().unwrap().len(), 1);
    assert_eq!(s["patient_forms"][0]["status"], "final");
}

#[tokio::test]
async fn packet_batch_limits_roles_duplicate_selections_and_outdated_assignments() {
    let (a, t, _) = demo_with_admin().await;
    let tpl = template(&a, &t, "Group").await;
    send(&a, &t, CREATE, packet(&tpl), 201).await;
    let selection = daily(&a, &t).await;
    let request = prepare_group(&a, &t, selection.clone()).await;
    for role in ["billing", "receptionist", "read_only"] {
        let other = demo_staff(&a, &t, role).await;
        send(&a, &other, GROUP_REVIEW, selection.clone(), 403).await;
        send(&a, &other, GROUP_SAVE, request.clone(), 403).await;
    }
    for n in [0, 2, 51] {
        let mut bad = selection.clone();
        bad["previews"] = json!(vec![&selection["previews"][0]; n]);
        send(&a, &t, GROUP_REVIEW, bad, 422).await;
    }
    let mut mixed = selection.clone();
    mixed["day"] = json!(today().succ_opt().unwrap());
    send(&a, &t, GROUP_REVIEW, mixed, 409).await;
    let mut mixed = selection;
    mixed["previews"][0]["patient_id"] = json!(4);
    send(&a, &t, GROUP_REVIEW, mixed, 409).await;
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["forms"])).await;
    send(&a, &limited, GROUP_SAVE, request, 403).await;
    assert_eq!(
        super::implants::state(&a, &t).await["patient_forms"],
        json!([])
    );
}
