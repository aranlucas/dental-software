use super::evidence::{EVENT, action, row_for, submit};
use super::exchange::{create, plan};
use super::implants::state;
use super::ortho::{call, date_at};
use super::sharing::add;
use super::*;
use std::io::{Cursor, Read};
use zip::ZipArchive;
pub(super) const PREVIEW: &str = "/api/evidence/preview";
pub(super) const PROPOSE: &str = "/api/evidence/propose";
pub(super) const REVIEW: &str = "/api/evidence/review";
pub(super) const DECIDE: &str = "/api/evidence/decision";
pub(super) fn key(r: &Value) -> Value {
    json!({"patient_id":1,"claim_id":r["claim_id"],"event_id":r["event_id"],"digest":r["digest"]})
}
pub(super) async fn setup(a: &Router, t: &str, owner: i64, needs: Value) -> (Value, Value) {
    let p = plan(a, t).await;
    let claim = create(a, t, &p, 1, "self").await;
    let before = row_for(a, t, &claim).await;
    let mut input = action(&before, "requested", 50);
    input["needs"] = needs;
    input["assignee_id"] = json!(owner);
    call(a, t, EVENT, input, 200).await;
    let row = row_for(a, t, &claim).await;
    (claim, key(&row))
}
pub(super) fn choose(document: &Value) -> Value {
    json!({"documents":[{"document_id":document["document_id"],"revision":document["revision"],"kind":"radiograph"}],"narrative":{"text":"<Report>\nOne reviewed observation."}})
}
pub(super) async fn sign(a: &Router, t: &str, r: &Value, selection: &Value) -> Value {
    let mut input = r.clone();
    input["selection"] = selection.clone();
    let view = call(a, t, PREVIEW, input.clone(), 200).await;
    input["packet_digest"] = view["packet_digest"].clone();
    input["request_id"] = json!("clinical-package-selection-1");
    input["confirm"] = json!(true);
    let signed = call(a, t, PROPOSE, input.clone(), 200).await;
    assert_eq!(signed, call(a, t, PROPOSE, input, 200).await);
    signed
}
pub(super) fn decision(key: &Value, review: &Value, status: &str, seq: i64) -> Value {
    let mut v = key.clone();
    v["request_id"] = json!(format!("package-administrative-review-{seq}"));
    v["confirm"] = json!(true);
    v["note"] = json!("Outside handling note");
    v["status"] = json!(status);
    v["packet_digest"] = review["packet_digest"].clone();
    if status == "approved" {
        v["recipient"] = json!("Test recipient");
    }
    if status == "external" {
        v["reference"] = json!("EXTERNAL-DEMO-09");
    }
    v
}
pub(super) async fn approve(a: &Router, t: &str, claim: &Value) -> (Value, Value) {
    let k = key(&row_for(a, t, claim).await);
    let preview = call(a, t, REVIEW, k.clone(), 200).await;
    let body = decision(&k, &preview, "approved", 1);
    let approved = call(a, t, DECIDE, body.clone(), 200).await;
    assert_eq!(approved, call(a, t, DECIDE, body, 200).await);
    (approved, preview)
}
pub(super) async fn archive(a: &Router, t: &str, id: &Value, status: u16) -> Vec<u8> {
    let res = a
        .clone()
        .oneshot(
            Request::get(format!("/api/evidence/{id}/archive"))
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), status);
    if status == 200 {
        assert_eq!(res.headers()["content-type"], "application/zip");
        assert_eq!(res.headers()["cache-control"], "no-store");
    }
    res.into_body().collect().await.unwrap().to_bytes().to_vec()
}
#[tokio::test]
async fn attachments_only_assigned_clinical_staff_can_propose_and_only_admin_can_release() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let bill = demo_staff(&a, &t, "billing").await;
    let read = demo_staff(&a, &t, "read_only").await;
    let (cl, k) = setup(&a, &t, 2, json!(["radiograph", "narrative"])).await;
    let baseline = state(&a, &t).await;
    let selection = choose(&add(&a, &t, 1, false).await);
    let mut body = k.clone();
    body["selection"] = selection.clone();
    for role in [&bill, &read] {
        call(&a, role, PREVIEW, body.clone(), 403).await;
    }
    let signed = sign(&a, &doc, &k, &selection).await;
    let current = key(&row_for(&a, &t, &cl).await);
    let info = call(&a, &doc, REVIEW, current.clone(), 200).await;
    assert_eq!(info["proof_id"], signed["proof_id"]);
    assert_eq!(info["manifest"]["reviewed_by"], "clinician");
    for role in [&bill, &read] {
        call(&a, role, REVIEW, current.clone(), 403).await;
    }
    for role in [&bill, &read, &doc] {
        let state = state(&a, role).await;
        assert_eq!(state["claim_attachment_proofs"], json!([]));
        assert!(!state.to_string().contains("reviewed observation"));
        call(
            &a,
            role,
            DECIDE,
            decision(&current, &info, "approved", 2),
            403,
        )
        .await;
    }
    submit(&a, &bill, &cl, 409).await;
    let (approved, review) = approve(&a, &t, &cl).await;
    let k = key(&row_for(&a, &t, &cl).await);
    let log = decision(&k, &review, "external", 3);
    call(&a, &t, DECIDE, log.clone(), 409).await;
    for role in [&bill, &read, &doc] {
        archive(&a, role, &approved["id"], 403).await;
    }
    let bytes = archive(&a, &t, &approved["id"], 200).await;
    let mut file = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(file.len(), 3);
    let mut html = String::new();
    file.by_name("packet.html")
        .unwrap()
        .read_to_string(&mut html)
        .unwrap();
    let manifest: Value = serde_json::from_reader(file.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest["intended_recipient"], "Test recipient");
    assert!(html.contains("&lt;Report&gt;"));
    assert!(!html.contains("<Report>"));
    let mut original = Vec::new();
    file.by_name("files/01-radiograph.png")
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();
    assert_eq!(original, b"\x89PNG\r\n\x1a\nfictional patient display");
    for term in [
        "Internal acquisition",
        "EX-1",
        "Outside handling",
        "Private chart",
        "Insurance treatment note",
        "fee_cents",
        "request_id",
        "procedure_id",
        "document_id",
        "patient_id",
    ] {
        assert!(!manifest.to_string().contains(term), "{term}");
        assert!(!html.contains(term), "{term}");
    }
    let sent = call(&a, &t, DECIDE, log.clone(), 200).await;
    assert_eq!(sent, call(&a, &t, DECIDE, log, 200).await);
    assert_eq!(sent["reference"], "EXTERNAL-DEMO-09");
    archive(&a, &t, &approved["id"], 409).await;
    submit(&a, &bill, &cl, 200).await;
    assert_eq!(state(&a, &t).await["ledger"], baseline["ledger"]);
}
#[tokio::test]
async fn attachments_reject_unassigned_clinicians_other_patients_duplicates_and_unrequested_evidence()
 {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let (_, mut k) = setup(&a, &t, 1, json!(["radiograph", "narrative"])).await;
    let d = add(&a, &t, 1, false).await;
    let selection = choose(&d);
    k["selection"] = selection.clone();
    call(&a, &doc, PREVIEW, k.clone(), 403).await;
    let mut other = k.clone();
    other["selection"] = choose(&add(&a, &t, 4, false).await);
    call(&a, &t, PREVIEW, other, 422).await;
    for patch in [
        json!({"documents":[]}),
        json!({"documents":[selection["documents"][0],selection["documents"][0]],"narrative":selection["narrative"]}),
        choose(&add(&a, &t, 1, true).await),
    ] {
        let mut v = k.clone();
        v["selection"] = patch;
        call(&a, &t, PREVIEW, v, 422).await;
    }
    k["packet_digest"] = json!("not-reviewed");
    k["request_id"] = json!("unreviewed-attachment-test");
    k["confirm"] = json!(true);
    call(&a, &t, PROPOSE, k, 409).await;
    assert_eq!(state(&a, &t).await["claim_attachment_proofs"], json!([]));
}
#[tokio::test]
async fn attachments_recheck_raw_bytes_and_admin_can_return_a_stale_proposal() {
    let (a, t, db) = demo_with_admin().await;
    let (cl, k) = setup(&a, &t, 1, json!(["radiograph", "narrative"])).await;
    let d = add(&a, &t, 1, false).await;
    sign(&a, &t, &k, &choose(&d)).await;
    let (approved, review) = approve(&a, &t, &cl).await;
    let key = key(&row_for(&a, &t, &cl).await);
    let id = d["document_id"].as_i64().unwrap();
    db.lock()
        .unwrap()
        .execute(
            "UPDATE files SET content=? WHERE id=?",
            params![b"\x89PNG\r\n\x1a\nfictional patient altered", id],
        )
        .unwrap();
    archive(&a, &t, &approved["id"], 409).await;
    call(&a, &t, REVIEW, key.clone(), 409).await;
    call(&a, &t, DECIDE, decision(&key, &review, "returned", 3), 200).await;
    let r = row_for(&a, &t, &cl).await;
    assert_eq!(r["stage"], "returned");
    assert_eq!(r["assignee"]["id"], 1);
}
#[tokio::test]
async fn attachments_only_final_perio_values_export_and_a_new_correction_invalidates_approval() {
    let (a, t, _) = demo_with_admin().await;
    let (cl, mut k) = setup(&a, &t, 1, json!(["perio"])).await;
    let mut sites=["MB","B","DB","ML","L","DL"].into_iter().map(|s|json!({"site":s,"probing_depth_mm":3,"gingival_margin_mm":null,"bleeding":false,"suppuration":null})).collect::<Vec<_>>();
    sites[0]["mgj_mm"] = json!(0);
    sites[0]["furcation_grade"] = json!(2);
    let exam=call(&a,&t,"/api/perio-exams/create",json!({"patient_id":1,"exam_date":date_at(0),"provider":"Demo","notes":"Private exam note","teeth":[{"tooth":"2","missing":false,"mobility":null,"furcation":null,"sites":sites},{"tooth":"3","missing":false,"mobility":null,"furcation":null,"skip_reason":"Private detail","sites":[]}]}),201).await;
    k["selection"] = json!({"documents":[],"perio":{"id":exam["id"],"revision":exam["revision"]}});
    call(&a, &t, PREVIEW, k.clone(), 409).await;
    let finalized = call(
        &a,
        &t,
        &format!("/api/perio-exams/{}/finalize", exam["id"]),
        json!({"patient_id":1,"revision":exam["revision"]}),
        200,
    )
    .await;
    k["selection"]["perio"]["revision"] = finalized["revision"].clone();
    let view = call(&a, &t, PREVIEW, k.clone(), 200).await;
    assert_eq!(
        view["manifest"]["perio"]["teeth"][0]["sites"][0]["probing_depth_mm"],
        3
    );
    assert_eq!(view["manifest"]["perio"]["teeth"][1]["status"], "skipped");
    assert_eq!(
        view["manifest"]["perio"]["teeth"][0]["sites"][0]["mgj_mm"],
        0
    );
    assert_eq!(
        view["manifest"]["perio"]["teeth"][0]["sites"][0]["furcation_grade"],
        2
    );
    assert!(!view.to_string().contains("Private"));
    sign(&a, &t, &k, &k["selection"]).await;
    let (approved, _) = approve(&a, &t, &cl).await;
    let bytes = archive(&a, &t, &approved["id"], 200).await;
    assert!(String::from_utf8_lossy(&bytes).contains("Periodontal measurements"));
    assert!(
        String::from_utf8_lossy(&bytes).contains("<th>MGJ (mm)</th><th>Site furcation grade</th>")
    );
    assert!(String::from_utf8_lossy(&bytes).contains("<td>0</td><td>2</td></tr>"));
    call(
        &a,
        &t,
        "/api/perio-exams/create",
        json!({"patient_id":1,"corrects_id":exam["id"],"correction_reason":"Rechecking"}),
        201,
    )
    .await;
    archive(&a, &t, &approved["id"], 409).await;
}
#[tokio::test]
async fn attachments_link_signed_notes_without_copying_unselected_text_or_missing_addenda() {
    let (a, t, _) = demo_with_admin().await;
    let (cl, k) = setup(&a, &t, 1, json!(["narrative"])).await;
    let d=call(&a,&t,"/api/care/drafts",json!({"patient_id":1,"request_id":"attachment-progress-001","content":{"title":"Staff detail","body":"For internal review","provider":"Demo","procedure_ids":[3],"service_date":date_at(0),"answers":[]}}),201).await;
    let note = call(
        &a,
        &t,
        &format!("/api/care/drafts/{}/sign", d["id"]),
        json!({"patient_id":1,"revision":1,"attest":true}),
        201,
    )
    .await;
    sign(&a,&t,&k,&json!({"documents":[],"narrative":{"text":"Selected wording","note_id":note["id"],"last_id":null}})).await;
    let (approved, preview) = approve(&a, &t, &cl).await;
    assert_eq!(preview["manifest"]["narrative"], "Selected wording");
    assert!(!preview.to_string().contains("For internal"));
    call(
        &a,
        &t,
        &format!("/api/care/signed-notes/{}/endorse", note["id"]),
        json!({"patient_id":1,"action":"addendum","attest":true,"body":"New evidence"}),
        201,
    )
    .await;
    archive(&a, &t, &approved["id"], 409).await;
}
#[tokio::test]
async fn attachments_expired_approvals_block_download_and_delivery() {
    let (a, t, db) = demo_with_admin().await;
    let (cl, k) = setup(&a, &t, 1, json!(["narrative"])).await;
    sign(
        &a,
        &t,
        &k,
        &json!({"documents":[],"narrative":{"text":"Selected wording"}}),
    )
    .await;
    let (approved, preview) = approve(&a, &t, &cl).await;
    archive(&a, &t, &approved["id"], 200).await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.expires_at','2020-01-01T00:00:00Z') WHERE id=? AND kind='claim_attachment_events'",[approved["id"].as_i64().unwrap()]).unwrap();
    archive(&a, &t, &approved["id"], 409).await;
    let k = key(&row_for(&a, &t, &cl).await);
    call(&a, &t, DECIDE, decision(&k, &preview, "external", 2), 409).await;
}
