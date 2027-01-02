use super::{
    implants::state,
    ortho::{call, date_at},
    portal::{act, enter},
    *,
};
const PREVIEW: &str = "/api/consents/preview";
const PREPARE: &str = "/api/consents/prepare";
const CANCEL: &str = "/api/consents/cancel";
async fn selection(a: &Router, t: &str) -> Value {
    let tpl=call(a,t,"/api/form-templates/create",json!({"kind":"consent","title":"Care consent","body":"Fictional example only.","fields":[]}),201).await;
    json!({"patient_id":1,"template_id":tpl["id"],"sign_by":date_at(10),"witness_required":true,"procedure_ids":[3]})
}
async fn review(a: &Router, t: &str, v: Value) -> Value {
    let shown = call(a, t, PREVIEW, v.clone(), 200).await;
    json!({"selection":v,"digest":shown["digest"],"confirm":true,"request_id":"consent-prepare-test-1"})
}
async fn draft(a: &Router, t: &str) -> Value {
    let v = review(a, t, selection(a, t).await).await;
    call(a, t, PREPARE, v, 200).await
}
fn attest(f: &Value) -> Value {
    json!({"revision":f["revision"],"signer_name":"Alex Rivera","signer_role":"patient","signature_method":"typed","strokes":[],"acknowledged":true})
}
async fn sign(a: &Router, t: &str, f: &Value, status: u16) -> Value {
    call(
        a,
        t,
        &format!("/api/patient-forms/{}/finalize", f["id"]),
        attest(f),
        status,
    )
    .await
}
#[tokio::test]
async fn consent_preview_rechecks_template_services_patient_and_roles() {
    let (a, t, db) = demo_with_admin().await;
    let v = selection(&a, &t).await;
    for (k, val) in [
        ("procedure_ids", json!([])),
        ("procedure_ids", json!([3, 3])),
        ("procedure_ids", json!([6])),
        ("patient_id", json!(4)),
        ("witness_required", json!(1)),
        ("appointment_id", json!(2)),
        ("appointment_id", json!(5)),
        ("case_id", json!("x")),
        ("notes", json!("No")),
    ] {
        let mut bad = v.clone();
        bad[k] = val;
        call(&a, &t, PREVIEW, bad, 422).await;
    }
    for d in [-1, 367] {
        let mut past = v.clone();
        past["sign_by"] = date_at(d);
        call(&a, &t, PREVIEW, past, 409).await;
    }
    let r = review(&a, &t, v.clone()).await;
    for role in ["receptionist", "billing", "read_only"] {
        let x = demo_staff(&a, &t, role).await;
        call(&a, &x, PREVIEW, v.clone(), 403).await;
        call(&a, &x, PREPARE, r.clone(), 403).await;
    }
    let mut missing = r.clone();
    missing["confirm"] = json!(false);
    call(&a, &t, PREPARE, missing, 422).await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.tooth','12','$.surfaces','MO') WHERE kind='procedures' AND id=3",[]).unwrap();
    call(&a, &t, PREPARE, r, 409).await;
    let r = review(&a, &t, v.clone()).await;
    let f = call(&a, &t, PREPARE, r.clone(), 200).await;
    assert_eq!(call(&a, &t, PREPARE, r, 200).await, f);
    assert_eq!(f["consent"]["services"][0]["tooth"], "12");
    assert_eq!(
        state(&a, &t).await["patient_forms"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    call(
        &a,
        &t,
        &format!("/api/form-templates/{}/versions", v["template_id"]),
        json!({"kind":"consent","title":"Care consent","body":"Revision","fields":[],"revision":1}),
        200,
    )
    .await;
    sign(&a, &t, &f, 409).await;
    call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[f["id"]],"show_balance":false}),
        409,
    )
    .await;
}
#[tokio::test]
async fn accepted_option_limits_scope_and_portal_records_exact_services_without_charging() {
    let (a, t, _) = demo_with_admin().await;
    let case=call(&a,&t,"/api/care/cases",json!({"patient_id":1,"name":"Visit plan","follow_up":date_at(5),"options":[{"name":"Single visit","notes":"Private office discussion","insurance_cents":4500,"lines":[{"procedure_id":3,"phase":1,"fee_cents":8500}]}]}),201).await;
    let mut v = selection(&a, &t).await;
    v["case_id"] = case["id"].clone();
    call(&a, &t, PREVIEW, v.clone(), 409).await;
    call(&a,&t,&format!("/api/care/cases/{}/decision",case["id"]),json!({"patient_id":1,"revision":1,"status":"accepted","option_index":0,"signer":"Alex Rivera","attest":true}),200).await;
    let r = review(&a, &t, v).await;
    let f = call(&a, &t, PREPARE, r, 200).await;
    let pass = call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[f["id"]],"show_balance":false}),
        200,
    )
    .await;
    let (token, view) = enter(&a, json!({"pass":pass["pass"]})).await;
    let shown = &view["forms"][0]["consent"];
    assert_eq!(shown["case"]["option"], "Single visit");
    assert_eq!(shown["services"][0]["code"], "DEMO-EXAM");
    for needle in [
        "Private office",
        "fee_cents",
        "insurance_cents",
        "\"id\"",
        "recorded_by",
    ] {
        assert!(!shown.to_string().contains(needle));
    }
    act(&a,&token,json!({"action":"sign","id":f["id"],"answers":{},"signer_name":"Alex Rivera","signer_role":"patient","signature_method":"typed","strokes":[],"acknowledged":true}),200).await;
    let copy = act(&a, &token, json!({"action":"open_form","id":f["id"]}), 200).await;
    assert_eq!(copy["consent"], *shown);
    let s = state(&a, &t).await;
    assert_eq!(s["procedures"][0]["status"], "accepted");
    assert_eq!(s["ledger"], json!([]));
    let mut signed = s["patient_forms"][0].clone();
    assert!(forms::verify(&signed).is_ok());
    let correction = call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/correct", f["id"]),
        json!({"revision":2,"reason":"New attestation requested"}),
        201,
    )
    .await;
    assert_eq!(correction["consent"], signed["consent"]);
    signed["consent"]["services"][0]["tooth"] = json!("22");
    assert!(forms::verify(&signed).is_err());
}

#[tokio::test]
async fn changed_visit_rejects_released_consent_and_retiring_an_unsigned_draft_prevents_signing() {
    let (a, t, db) = demo_with_admin().await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.procedure_ids',json('[3]')) WHERE kind='appointments' AND id=2",[]).unwrap();
    let mut v = selection(&a, &t).await;
    v["appointment_id"] = json!(2);
    let r = review(&a, &t, v).await;
    let f = call(&a, &t, PREPARE, r, 200).await;
    let pass = call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[f["id"]],"show_balance":false}),
        200,
    )
    .await;
    let (token, view) = enter(&a, json!({"pass":pass["pass"]})).await;
    assert_eq!(
        view["forms"][0]["consent"]["visit"]["provider"],
        "Dr. Morgan"
    );
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.provider','Another Example') WHERE kind='appointments' AND id=2",[]).unwrap();
    act(&a,&token,json!({"action":"sign","id":f["id"],"answers":{},"signer_name":"Alex Rivera","signer_role":"patient","signature_method":"typed","strokes":[],"acknowledged":true}),409).await;
    assert_eq!(
        act(&a, &token, json!({"action":"refresh"}), 200).await["forms"],
        json!([])
    );
    sign(&a, &t, &f, 409).await;
    let mut close = json!({"patient_id":1,"form_id":f["id"],"revision":2,"reason":"Visit reassigned","confirm":true,"request_id":"procedure-consent-close-1"});
    call(&a, &t, CANCEL, close.clone(), 409).await;
    close["revision"] = json!(1);
    let done = call(&a, &t, CANCEL, close.clone(), 200).await;
    assert_eq!(call(&a, &t, CANCEL, close, 200).await, done);
    let updated = state(&a, &t).await["patient_forms"][0].clone();
    assert_eq!(updated["status"], "cancelled");
    sign(&a, &t, &updated, 409).await;
}

#[tokio::test]
async fn signed_form_cannot_be_closed_as_an_unsigned_request() {
    let (a, t, _) = demo_with_admin().await;
    let f = sign(&a, &t, &draft(&a, &t).await, 200).await;
    call(&a,&t,CANCEL,json!({"patient_id":1,"form_id":f["id"],"revision":2,"reason":"Cannot cancel signature","confirm":true,"request_id":"procedure-consent-close-2"}),409).await;
    assert_eq!(state(&a, &t).await["patient_forms"][0], f);
}
const DOCUMENT: &str = "/api/consents/document";
const SIGN: &str = "/api/consents/sign";
const ADMIN_PASSWORD: &str = "Fictional-only-passphrase-901!";
const STAFF_PASSWORD: &str = "Example-only-passphrase-111!";
async fn document(a: &Router, t: &str, id: &Value) -> Value {
    call(a, t, DOCUMENT, json!({"form_id":id,"patient_id":1}), 200).await
}
fn signature(d: &Value, status: &str, nonce: &str) -> Value {
    json!({"patient_id":1,"form_id":d["form"]["id"],"digest":d["digest"],"staff_name":"Admin","status":status,"confirm":true,"request_id":format!("consent-action-test-{nonce}"),"password":ADMIN_PASSWORD})
}
#[tokio::test]
async fn staff_signatures_recheck_credentials_keep_different_actors_and_do_not_change_patient_record()
 {
    let (a, t, _) = demo_with_admin().await;
    let clinical = demo_staff(&a, &t, "clinician").await;
    let f = sign(&a, &t, &draft(&a, &t).await, 200).await;
    let d = document(&a, &t, &f["id"]).await;
    let p = signature(&d, "provider", "initial");
    for k in ["password", "staff_name"] {
        let mut bad = p.clone();
        bad[k] = json!("Wrong example");
        call(&a, &t, SIGN, bad, 422).await;
    }
    let first = call(&a, &t, SIGN, p.clone(), 200).await;
    assert_eq!(first["form_sha256"], f["sha256"]);
    assert_eq!(call(&a, &t, SIGN, p, 200).await, first);
    let mut witness = signature(&d, "witness", "different");
    call(&a, &t, SIGN, witness.clone(), 409).await;
    let d = document(&a, &t, &f["id"]).await;
    witness["digest"] = d["digest"].clone();
    call(&a, &t, SIGN, witness.clone(), 409).await;
    witness["staff_name"] = json!("clinician");
    witness["password"] = json!(STAFF_PASSWORD);
    let w = call(&a, &clinical, SIGN, witness, 200).await;
    assert_ne!(w["recorded_by"]["id"], first["recorded_by"]["id"]);
    let d = document(&a, &t, &f["id"]).await;
    assert_eq!(d["events"].as_array().unwrap().len(), 3);
    assert_eq!(d["form"], f);
    for needle in [
        ADMIN_PASSWORD,
        STAFF_PASSWORD,
        "request_id",
        "fingerprint",
        "\"password\"",
    ] {
        assert!(!d.to_string().contains(needle));
    }
    let mut retract = signature(&d, "retracted", "retract");
    retract["retracts"] = w["id"].clone();
    retract["reason"] = json!("Incorrect account");
    call(&a, &t, SIGN, retract.clone(), 409).await;
    retract["retracts"] = first["id"].clone();
    call(&a, &t, SIGN, retract, 200).await;
    let fresh = document(&a, &t, &f["id"]).await;
    call(&a, &t, SIGN, signature(&fresh, "provider", "again"), 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["consent_actions"].as_array().unwrap().len(), 5);
    assert!(!s.to_string().contains(ADMIN_PASSWORD));
    assert_eq!(s["patient_forms"][0], f);
}
#[tokio::test]
async fn corrected_forms_need_fresh_signatures_and_withdrawal_retains_the_whole_history() {
    let (a, t, _) = demo_with_admin().await;
    let prior = sign(&a, &t, &draft(&a, &t).await, 200).await;
    let old = document(&a, &t, &prior["id"]).await;
    call(&a, &t, SIGN, signature(&old, "provider", "signed"), 200).await;
    let correction = call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/correct", prior["id"]),
        json!({"revision":2,"reason":"Revise recorded answer"}),
        201,
    )
    .await;
    let updated = sign(&a, &t, &correction, 200).await;
    let doc = document(&a, &t, &updated["id"]).await;
    assert_eq!(doc["events"], json!([]));
    let mut request = signature(&document(&a, &t, &prior["id"]).await, "withdrawn", "stop");
    request["reason"] = json!("Use a different plan");
    request["person"] = json!("Alex Rivera");
    call(&a, &t, SIGN, request.clone(), 409).await;
    request["digest"] = doc["digest"].clone();
    request["form_id"] = updated["id"].clone();
    let result = call(&a, &t, SIGN, request, 200).await;
    assert_eq!(result["root_id"], prior["id"]);
    for f in [&prior, &updated] {
        let doc = document(&a, &t, &f["id"]).await;
        assert_eq!(
            doc["events"].as_array().unwrap().last().unwrap()["status"],
            "withdrawn"
        );
        assert_eq!(doc["form"], *f);
        call(&a, &t, SIGN, signature(&doc, "provider", "refused"), 409).await;
    }
    call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/correct", updated["id"]),
        json!({"revision":2,"reason":"Reopen"}),
        409,
    )
    .await;
}

#[tokio::test]
async fn consent_review_access_is_clinical_and_a_failed_password_is_rate_limited() {
    let (a, t, db) = demo_with_admin().await;
    let f = sign(&a, &t, &draft(&a, &t).await, 200).await;
    let doc = document(&a, &t, &f["id"]).await;
    let data = json!({"form_id":f["id"],"patient_id":1});
    for role in ["billing", "receptionist", "read_only"] {
        let x = demo_staff(&a, &t, role).await;
        call(
            &a,
            &x,
            DOCUMENT,
            data.clone(),
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &x, SIGN, signature(&doc, "provider", "test"), 403).await;
    }
    call(
        &a,
        &t,
        DOCUMENT,
        json!({"form_id":f["id"],"patient_id":4}),
        422,
    )
    .await;
    let mut bad = signature(&doc, "provider", "bad-password");
    bad["password"] = json!("A fictional typo");
    for _ in 0..5 {
        call(&a, &t, SIGN, bad.clone(), 422).await;
    }
    call(&a, &t, SIGN, signature(&doc, "provider", "locked"), 422).await;
    let count: i64 = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT failures FROM auth_attempts WHERE username='admin'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 5);
    assert_eq!(document(&a, &t, &f["id"]).await, doc);
}
#[tokio::test]
async fn withdrawal_removes_the_same_session_receipt_and_blocks_print() {
    let (a, t, _) = demo_with_admin().await;
    let f = draft(&a, &t).await;
    let pass = call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[f["id"]],"show_balance":false,"allow_form_print":true}),
        200,
    )
    .await;
    let (token, _) = enter(&a, json!({"pass":pass["pass"]})).await;
    act(&a,&token,json!({"action":"sign","id":f["id"],"answers":{},"signer_name":"Alex Rivera","signer_role":"patient","signature_method":"typed","strokes":[],"acknowledged":true}),200).await;
    let read = json!({"action":"open_form","id":f["id"]});
    act(&a, &token, read.clone(), 200).await;
    let signed = document(&a, &t, &f["id"]).await;
    let mut request = signature(&signed, "withdrawn", "patient-stop");
    request["reason"] = json!("Changed plans");
    request["person"] = json!("Alex Rivera");
    call(&a, &t, SIGN, request, 200).await;
    act(&a, &token, read, 409).await;
    act(&a, &token, json!({"action":"print_form","id":f["id"]}), 409).await;
    let view = act(&a, &token, json!({"action":"refresh"}), 200).await;
    assert_eq!(view["signed_forms"], json!([]));
    assert!(!view.to_string().contains("Changed plans"));
}
async fn attach(a: &Router, t: &str) {
    let fixed = state(a, t).await["appointments"][0].clone();
    call(
        a,
        t,
        "/api/appointments/2/edit",
        json!({"expected_appointment":fixed,"procedure_ids":[3],"time_locked":true}),
        200,
    )
    .await;
}
#[tokio::test]
async fn visit_checklists_track_provider_witness_retraction_and_withdrawal_without_exposing_signatures()
 {
    use super::preparation::{UPDATE, command, day_board, step};
    let (a, t, _) = demo_with_admin().await;
    let witness = demo_staff(&a, &t, "clinician").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    attach(&a, &t).await;
    let mut v = selection(&a, &t).await;
    v["appointment_id"] = json!(2);
    let r = review(&a, &t, v).await;
    let f = call(&a, &t, PREPARE, r, 200).await;
    let first = step(&a, &t, "consents").await;
    assert!(
        first["observation"]
            .as_str()
            .unwrap()
            .contains("patient signature due")
    );
    assert_eq!(first["warning"], true);
    assert!(
        !day_board(&a, &front)
            .await
            .to_string()
            .contains("Procedure consents")
    );
    let f = sign(&a, &t, &f, 200).await;
    let p = signature(&document(&a, &t, &f["id"]).await, "provider", "visits-1");
    let provider = call(&a, &t, SIGN, p, 200).await;
    let pending = step(&a, &t, "consents").await;
    assert!(
        pending["observation"]
            .as_str()
            .unwrap()
            .contains("witness due")
    );
    let mut w = signature(&document(&a, &t, &f["id"]).await, "witness", "visits-2");
    w["staff_name"] = json!("clinician");
    w["password"] = json!(STAFF_PASSWORD);
    call(&a, &witness, SIGN, w, 200).await;
    let ready = step(&a, &t, "consents").await;
    assert_eq!(ready["warning"], false);
    assert!(
        ready["observation"]
            .as_str()
            .unwrap()
            .contains("signatures recorded")
    );
    assert!(!ready.to_string().contains("signer_name"));
    call(&a, &t, UPDATE, command(&pending, "exception"), 409).await;
    call(&a, &t, UPDATE, command(&ready, "review"), 200).await;
    assert_eq!(step(&a, &t, "consents").await["status"], "review");
    let mut retract = signature(&document(&a, &t, &f["id"]).await, "retracted", "visits-3");
    retract["retracts"] = provider["id"].clone();
    retract["reason"] = json!("Private correction information");
    call(&a, &t, SIGN, retract, 200).await;
    let changed = step(&a, &t, "consents").await;
    assert_eq!(changed["status"], "changed");
    assert_eq!(changed["warning"], true);
    let mut stop = signature(&document(&a, &t, &f["id"]).await, "withdrawn", "visits-4");
    stop["person"] = json!("Alex Rivera");
    stop["reason"] = json!("Example private request");
    call(&a, &t, SIGN, stop, 200).await;
    let after = step(&a, &t, "consents").await;
    assert!(after["observation"].as_str().unwrap().contains("withdrawn"));
    assert!(!after.to_string().contains("private"));
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}

#[tokio::test]
async fn clinical_history_uses_frozen_teeth_and_only_the_forms_section_releases_signed_answers() {
    use super::preparation::step;
    let (a, t, db) = demo_with_admin().await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.tooth','13','$.surfaces','MO') WHERE kind='procedures' AND id=3",[]).unwrap();
    let f = sign(&a, &t, &draft(&a, &t).await, 200).await;
    let doc = document(&a, &t, &f["id"]).await;
    let r = signature(&doc, "provider", "clinical-1");
    call(&a, &t, SIGN, r, 200).await;
    attach(&a, &t).await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.tooth','14','$.surfaces','O') WHERE kind='procedures' AND id=3",[]).unwrap();
    let changed = step(&a, &t, "consents").await;
    assert!(
        changed["observation"]
            .as_str()
            .unwrap()
            .contains("procedure changed")
    );
    call(
        &a,
        &t,
        super::preparation::UPDATE,
        super::preparation::command(&changed, "exception"),
        200,
    )
    .await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.surfaces','DO') WHERE kind='procedures' AND id=3",[]).unwrap();
    assert_eq!(step(&a, &t, "consents").await["status"], "changed");
    for suffix in ["", "/print"] {
        let uri =
            format!("/api/patients/1/clinical-history{suffix}?kind=procedure_consents&teeth=13");
        let result = call(&a, &t, &uri, Value::Null, 200).await;
        assert_eq!(result["total"], 2);
        for e in result["events"].as_array().unwrap() {
            assert_eq!(e["matched_teeth"], json!(["13"]));
            assert!(
                e["record"]["service_summary"]
                    .as_str()
                    .unwrap()
                    .contains("MO")
            );
            for key in [
                "signature",
                "answers",
                "template_snapshot",
                "sha256",
                "reason",
                "fingerprint",
            ] {
                assert!(e["record"].get(key).is_none());
            }
        }
        let other = call(
            &a,
            &t,
            &uri.replace("teeth=13", "teeth=14"),
            Value::Null,
            200,
        )
        .await;
        assert_eq!(other["total"], 0);
    }
    let mut scope = json!({"patient_id":1,"purpose":"Copy records","recipient":"Example clinic","sections":["clinical"],"document_ids":[],"exclude":[]});
    let clinical = call(&a, &t, "/api/copies/preview", scope.clone(), 200).await;
    assert!(!clinical.to_string().contains("Care consent"));
    assert!(!clinical.to_string().contains("procedure_consents"));
    scope["sections"] = json!(["forms"]);
    let copies = call(&a, &t, "/api/copies/preview", scope, 200).await;
    let raw = copies.to_string();
    for k in ["consent_history", "Care consent", "provider", "signature"] {
        assert!(raw.contains(k));
    }
    for k in ["request_id", "fingerprint", ADMIN_PASSWORD] {
        assert!(!raw.contains(k));
    }
}
#[tokio::test]
async fn the_latest_correction_controls_the_step_and_history_displays_guardian_role_without_their_identity()
 {
    use super::preparation::step;
    let (a, t, db) = demo_with_admin().await;
    attach(&a, &t).await;
    let mut v = selection(&a, &t).await;
    v["appointment_id"] = json!(2);
    v["witness_required"] = json!(false);
    let r = review(&a, &t, v).await;
    let f = call(&a, &t, PREPARE, r, 200).await;
    let mut g = attest(&f);
    g["signer_role"] = json!("guardian");
    g["signer_name"] = json!("Fictional Guardian");
    g["guardian_relationship"] = json!("Test representative");
    call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/finalize", f["id"]),
        g,
        200,
    )
    .await;
    let p = signature(
        &document(&a, &t, &f["id"]).await,
        "provider",
        "visit-guardian",
    );
    call(&a, &t, SIGN, p, 200).await;
    assert_eq!(step(&a, &t, "consents").await["warning"], false);
    let corrected = call(
        &a,
        &t,
        &format!("/api/patient-forms/{}/correct", f["id"]),
        json!({"revision":2,"reason":"Fictional change"}),
        201,
    )
    .await;
    let obs = step(&a, &t, "consents").await;
    assert_eq!(obs["warning"], true);
    assert_eq!(
        obs["observation"],
        format!("Form #{} · patient signature due", corrected["id"])
    );
    let uri = "/api/patients/1/clinical-history?kind=procedure_consents&q=Guardian";
    let history = call(&a, &t, uri, Value::Null, 200).await;
    assert_eq!(history["total"], 1);
    assert_eq!(
        history["events"][0]["record"]["action"],
        "Guardian signature"
    );
    assert_eq!(
        history["events"][0]["record"]["status"],
        "correction on file"
    );
    assert!(!history.to_string().contains("Test representative"));
    assert!(!history.to_string().contains("Fictional Guardian"));
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.provider','Another Example') WHERE kind='appointments' AND id=2",[]).unwrap();
    assert!(
        step(&a, &t, "consents").await["observation"]
            .as_str()
            .unwrap()
            .contains("visit changed")
    );
}
const POLICY: &str = "/api/consents/requirements";
const REQUESTS: &str = "/api/consents/requests";
fn rule(f: &Value) -> Value {
    json!({"template_id":f["id"],"template_version_id":f["current_version_id"],"status":"active","codes":["demo-exam","EX-2"],
    "visit_type_ids":[],"witness_required":true,"latest_required":true,"visit_required":true,"reason":"Fictional clinical review","confirm":true,"request_id":"consent-requirement-publish"})
}
async fn suggestions(a: &Router, t: &str) -> Value {
    call(a, t, REQUESTS, json!({"patient_id":1}), 200).await["rows"].clone()
}
fn proposed(r: &Value) -> Value {
    json!({"patient_id":1,"appointment_id":r["appointment_id"],"template_id":r["template_id"],"procedure_ids":r["missing"],"witness_required":r["witness_required"],"sign_by":date_at(5),"requirement":{"id":r["rule_id"],"digest":r["digest"]}})
}
#[tokio::test]
async fn the_schedule_flags_a_missing_consent_and_rechecks_suggested_services_when_preparing() {
    use super::preparation::step;
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let read = demo_staff(&a, &t, "read_only").await;
    let front = demo_staff(&a, &t, "receptionist").await;
    let form = super::packets::template(&a, &t, "Exam authorisation").await;
    let input = rule(&form);
    for token in [&doc, &front, &read] {
        call(&a, token, POLICY, input.clone(), 403).await;
    }
    call(&a, &front, REQUESTS, json!({"patient_id":1}), 403).await;
    let policy = call(&a, &t, POLICY, input.clone(), 200).await;
    assert_eq!(call(&a, &t, POLICY, input, 200).await, policy);
    assert_eq!(policy["definition"]["codes"], json!(["DEMO-EXAM", "EX-2"]));
    assert_eq!(suggestions(&a, &doc).await, json!([]));
    attach(&a, &t).await;
    let step1 = step(&a, &doc, "consents").await;
    assert_eq!(step1["warning"], true);
    assert!(
        step1["observation"]
            .as_str()
            .unwrap()
            .contains("request missing")
    );
    assert!(
        !super::preparation::day_board(&a, &front)
            .await
            .to_string()
            .contains("Exam authorisation")
    );
    assert_eq!(state(&a, &front).await["consent_requirements"], json!([]));
    let rows = suggestions(&a, &read).await;
    assert_eq!(rows[0]["missing"], json!([3]));
    let v = proposed(&rows[0]);
    let mut invalid = v.clone();
    invalid["witness_required"] = json!(false);
    call(&a, &doc, PREVIEW, invalid, 409).await;
    let review = review(&a, &doc, v).await;
    let mut other = review.clone();
    other["request_id"] = json!("another-suggestion-test");
    let draft = call(&a, &doc, PREPARE, review.clone(), 200).await;
    assert_eq!(draft["consent"]["visit"]["id"], 2);
    assert_eq!(draft["consent"]["witness_required"], true);
    assert_eq!(call(&a, &doc, PREPARE, review, 200).await, draft);
    call(&a, &doc, PREPARE, other, 409).await;
    let after = suggestions(&a, &t).await;
    assert_eq!(after[0]["missing"], json!([]));
    assert_eq!(after[0]["lines"][0]["status"], "patient signature due");
    let f = sign(&a, &t, &draft, 200).await;
    let signed = signature(
        &document(&a, &t, &f["id"]).await,
        "provider",
        "requirements-review",
    );
    call(&a, &t, SIGN, signed, 200).await;
    let next = suggestions(&a, &t).await;
    assert_eq!(next[0]["lines"][0]["status"], "witness due");
    let mut stop = signature(
        &document(&a, &t, &f["id"]).await,
        "withdrawn",
        "requirements-stop",
    );
    stop["person"] = json!("Alex Rivera");
    stop["reason"] = json!("Private request");
    call(&a, &t, SIGN, stop, 200).await;
    let final_rows = suggestions(&a, &t).await;
    assert_eq!(final_rows[0]["missing"], json!([]));
    assert_eq!(final_rows[0]["lines"][0]["status"], "withdrawn");
    assert!(!final_rows.to_string().contains("Private request"));
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn previous_signed_wording_can_be_grandfathered_without_mutating_the_signature() {
    use super::preparation::step;
    let (a, t, _) = demo_with_admin().await;
    attach(&a, &t).await;
    let v = selection(&a, &t).await;
    let tpl = state(&a, &t).await["form_templates"][0].clone();
    let mut manual = v;
    manual["witness_required"] = json!(false);
    let f = call(&a, &t, PREPARE, review(&a, &t, manual).await, 200).await;
    let f = sign(&a, &t, &f, 200).await;
    let s = signature(&document(&a, &t, &f["id"]).await, "provider", "old-rule");
    call(&a, &t, SIGN, s, 200).await;
    assert_eq!(step(&a, &t, "consents").await["warning"], false);
    let mut def = rule(&tpl);
    let mut last = call(&a, &t, POLICY, def.clone(), 200).await;
    assert_eq!(step(&a, &t, "consents").await["warning"], true);
    assert_eq!(
        suggestions(&a, &t).await[0]["lines"][0]["status"],
        "visit link required"
    );
    for (i, field) in ["visit_required", "witness_required"].iter().enumerate() {
        def[*field] = json!(false);
        def["previous_id"] = last["id"].clone();
        def["request_id"] = json!(format!("adjust-requirements-{i}-01"));
        last = call(&a, &t, POLICY, def.clone(), 200).await;
        assert_eq!(step(&a, &t, "consents").await["warning"], i == 0);
    }
    let revised=call(&a,&t,&format!("/api/form-templates/{}/versions",tpl["id"]),json!({"title":"Current version","kind":"consent","body":"Changed wording","fields":[],"revision":1}),200).await;
    assert_eq!(
        suggestions(&a, &t).await[0]["lines"][0]["status"],
        "template revised"
    );
    def["request_id"] = json!("adjust-requirements-latest-001");
    def["previous_id"] = last["id"].clone();
    def["latest_required"] = json!(false);
    call(&a, &t, POLICY, def.clone(), 409).await;
    def["template_version_id"] = revised["current_version_id"].clone();
    call(&a, &t, POLICY, def, 200).await;
    assert_eq!(step(&a, &t, "consents").await["warning"], false);
    assert_eq!(state(&a, &t).await["patient_forms"][0], f);
}
#[tokio::test]
async fn consent_requirements_respect_visit_type_and_retirement_and_cannot_race_with_a_draft() {
    let (a, t, db) = demo_with_admin().await;
    attach(&a, &t).await;
    let typ=call(&a,&t,"/api/office/types",json!({"name":"Check","active":true,"reason":"New patient","minutes":45,"color":"teal","priority":"normal"}),201).await;
    let tpl = super::packets::template(&a, &t, "Check in").await;
    let mut cfg = rule(&tpl);
    for (key, value) in [
        ("codes", json!([])),
        ("codes", json!(["D1", "d1"])),
        ("visit_type_ids", json!([typ["id"], typ["id"]])),
        ("latest_required", json!(1)),
        ("witness_required", json!(null)),
        ("visit_required", json!("true")),
        ("status", json!("changed")),
        ("reason", json!("")),
    ] {
        let mut bad = cfg.clone();
        bad[key] = value;
        call(&a, &t, POLICY, bad, 422).await;
    }
    cfg["visit_type_ids"] = json!([typ["id"]]);
    let first = call(&a, &t, POLICY, cfg.clone(), 200).await;
    assert_eq!(suggestions(&a, &t).await, json!([]));
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.visit_type_id',?1) WHERE kind='appointments' AND id=2",[typ["id"].as_i64().unwrap()]).unwrap();
    let original = suggestions(&a, &t).await;
    let candidate = review(&a, &t, proposed(&original[0])).await;
    let stop = json!({"template_id":tpl["id"],"previous_id":first["id"],"status":"retired","reason":"Different visit process","confirm":true,"request_id":"end-visit-requirement-01"});
    let second = call(&a, &t, POLICY, stop, 200).await;
    assert_eq!(suggestions(&a, &t).await, json!([]));
    call(&a, &t, PREPARE, candidate.clone(), 409).await;
    cfg["previous_id"] = first["id"].clone();
    cfg["request_id"] = json!("start-rule-again-01");
    call(&a, &t, POLICY, cfg.clone(), 409).await;
    cfg["previous_id"] = second["id"].clone();
    let third = call(&a, &t, POLICY, cfg, 200).await;
    assert_eq!(third["version"], 3);
    call(&a, &t, PREPARE, candidate, 409).await;
    assert_eq!(state(&a, &t).await["patient_forms"], json!([]));
}
