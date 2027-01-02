use super::{implants::state, ortho::call, *};
const OPTIONS: &str = "/api/patient-forms/prefill-options";
const COPY: &str = "/api/patient-forms/prefill";
const RESET: &str = "/api/patient-forms/reset-prefill";

pub(super) fn schema() -> Value {
    json!({"kind":"intake","title":"Welcome back","body":"Review current information.","fields":[
       {"key":"contact","type":"select","label":"Contact method","options":["Phone","In person"],"required":true},
       {"key":"timing","type":"text","label":"Best time","required":false,"show_if":{"field":"contact","values":["Phone"]}},
       {"key":"evening","type":"checkbox","label":"May call late","required":false},
       {"key":"details","type":"text","label":"Other questions","required":false},
       {"key":"consent","type":"checkbox","label":"Acknowledge","required":true},
       {"key":"reason","type":"text","label":"About this statement","required":false,"show_if":{"field":"consent","values":[true]}}
    ]})
}
pub(super) async fn blank(a: &Router, t: &str, tpl: &Value, pid: i64) -> Value {
    call(
        a,
        t,
        "/api/patient-forms/create",
        json!({"patient_id":pid,"template_id":tpl["id"]}),
        201,
    )
    .await
}
pub(super) async fn put(a: &Router, t: &str, form: &Value, answers: Value) -> Value {
    let (code, out) = authenticated_request(
        a,
        t,
        "PUT",
        &format!("/api/patient-forms/{}", form["id"]),
        json!({"revision":form["revision"],"answers":answers}),
    )
    .await;
    assert_eq!(code, 200, "{out}");
    out
}
pub(super) async fn sign(a: &Router, t: &str, f: &Value, status: u16) -> Value {
    call(a,t,&format!("/api/patient-forms/{}/finalize",f["id"]),
     json!({"revision":f["revision"],"signer_name":"Example Signer","signer_role":"patient","signature_method":"typed","strokes":[],"acknowledged":true}),status).await
}
pub(super) async fn prior(a: &Router, t: &str, tpl: &Value, pid: i64, remark: &str) -> Value {
    let f = blank(a, t, tpl, pid).await;
    let f=put(a,t,&f,json!({"contact":"Phone","timing":"Before noon","evening":false,"details":remark,"consent":true,"reason":"Do not reuse"})).await;
    sign(a, t, &f, 200).await
}
pub(super) fn query(f: &Value) -> Value {
    json!({"patient_id":f["patient_id"],"form_id":f["id"],"revision":f["revision"]})
}
pub(super) async fn proposal(a: &Router, t: &str, f: &Value) -> Value {
    call(a, t, OPTIONS, query(f), 200).await["proposal"].clone()
}
fn accept(f: &Value, doc: &Value, keys: Value) -> Value {
    let mut v = query(f);
    v["digest"] = doc["digest"].clone();
    v["fields"] = keys;
    v["confirm"] = json!(true);
    v
}
pub(super) async fn fixture(a: &Router, t: &str) -> (Value, Value, Value) {
    let tpl = call(a, t, "/api/form-templates/create", schema(), 201).await;
    let first = prior(a, t, &tpl, 1, "Patient specific").await;
    let target = blank(a, t, &tpl, 1).await;
    (tpl, first, target)
}
pub(super) async fn correct(a: &Router, t: &str, src: &Value) -> Value {
    call(
        a,
        t,
        &format!("/api/patient-forms/{}/correct", src["id"]),
        json!({"revision":src["revision"],"reason":"New example correction"}),
        201,
    )
    .await
}
#[tokio::test]
async fn prefill_only_proposes_current_answers_without_acknowledgements_and_binds_provenance_to_a_new_signature()
 {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, original, draft) = fixture(&a, &t).await;
    prior(&a, &t, &tpl, 4, "Another chart private reply").await;
    let doc = proposal(&a, &t, &draft).await;
    assert_eq!(doc["source_id"], original["id"]);
    assert_eq!(doc["items"].as_array().unwrap().len(), 4);
    for needle in [
        "Example Signer",
        "Another chart",
        "Acknowledge",
        "Do not reuse",
        "signature",
        "strokes",
        "captured_actor",
    ] {
        assert!(!doc.to_string().contains(needle));
    }
    for fields in [
        json!([]),
        json!(["consent"]),
        json!(["timing"]),
        json!(["contact", "contact"]),
        json!(["missing"]),
        json!(["consent", "reason"]),
    ] {
        call(&a, &t, COPY, accept(&draft, &doc, fields), 422).await;
    }
    let input = accept(&draft, &doc, json!(["contact", "timing", "evening"]));
    let loaded = call(&a, &t, COPY, input.clone(), 200).await;
    assert_eq!(loaded["status"], "draft");
    assert_eq!(
        loaded["answers"],
        json!({"contact":"Phone","timing":"Before noon","evening":false})
    );
    assert_eq!(loaded["prefill"]["source_id"], original["id"]);
    assert!(loaded.get("signature").is_none());
    let empty = put(&a, &t, &loaded, json!({})).await;
    call(
        &a,
        &t,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[draft["id"]],"show_balance":false}),
        409,
    )
    .await;
    let loaded = put(&a, &t, &empty, loaded["answers"].clone()).await;
    assert_eq!(proposal(&a, &t, &loaded).await, Value::Null);
    call(&a, &t, COPY, input, 409).await;
    sign(&a, &t, &loaded, 422).await;
    let edited=put(&a,&t,&loaded,json!({"contact":"In person","consent":true,"details":"Updated during review","evening":false})).await;
    let mut signed = sign(&a, &t, &edited, 200).await;
    assert!(forms::verify(&signed).is_ok());
    signed["prefill"]["fields"] = json!(["contact"]);
    assert!(forms::verify(&signed).is_err());
    let s = state(&a, &t).await;
    assert_eq!(s["patient_forms"][0], original);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn prefill_stops_after_a_correction_and_staff_can_reset_an_outdated_unsigned_copy() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, source, draft) = fixture(&a, &t).await;
    let other = blank(&a, &t, &tpl, 1).await;
    let doc = proposal(&a, &t, &draft).await;
    let copy = call(
        &a,
        &t,
        COPY,
        accept(&draft, &doc, json!(["contact", "evening"])),
        200,
    )
    .await;
    let edits = put(
        &a,
        &t,
        &copy,
        json!({"consent":true,"contact":"In person","evening":true}),
    )
    .await;
    let change = correct(&a, &t, &source).await;
    assert!(proposal(&a, &t, &other).await.is_null());
    assert!(proposal(&a, &t, &change).await.is_null());
    sign(&a, &t, &edits, 409).await;
    let revised = sign(&a, &t, &change, 200).await;
    assert_eq!(proposal(&a, &t, &other).await["source_id"], revised["id"]);
    sign(&a, &t, &edits, 409).await;
    let mut reset = query(&edits);
    call(&a, &t, RESET, reset.clone(), 422).await;
    reset["confirm"] = json!(true);
    let fresh = call(&a, &t, RESET, reset.clone(), 200).await;
    assert_eq!(fresh["answers"], json!({}));
    assert!(fresh.get("prefill").is_none());
    call(&a, &t, RESET, reset, 409).await;
    call(&a, &t, COPY, accept(&fresh, &doc, json!(["contact"])), 409).await;
}
#[tokio::test]
async fn prefill_respects_the_latest_original_intake_and_never_imports_across_a_template_change() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, older, draft) = fixture(&a, &t).await;
    let stale = proposal(&a, &t, &draft).await;
    let newest = prior(&a, &t, &tpl, 1, "Recent information").await;
    let older_edit = correct(&a, &t, &older).await;
    sign(&a, &t, &older_edit, 200).await;
    let doc = proposal(&a, &t, &draft).await;
    assert_eq!(doc["source_id"], newest["id"]);
    assert!(doc.to_string().contains("Recent information"));
    call(
        &a,
        &t,
        COPY,
        accept(&draft, &stale, json!(["details"])),
        409,
    )
    .await;
    let mut v = schema();
    v["body"] = json!("Different wording");
    v["revision"] = json!(1);
    call(
        &a,
        &t,
        &format!("/api/form-templates/{}/versions", tpl["id"]),
        v,
        200,
    )
    .await;
    assert!(proposal(&a, &t, &draft).await.is_null());
    assert!(
        proposal(&a, &t, &blank(&a, &t, &tpl, 1).await)
            .await
            .is_null()
    );
    call(&a, &t, COPY, accept(&draft, &doc, json!(["details"])), 409).await;
}
#[tokio::test]
async fn prefill_checks_chart_scope_permissions_identity_and_draft_content() {
    let (a, t, db) = demo_with_admin().await;
    let (_, _, draft) = fixture(&a, &t).await;
    let doc = proposal(&a, &t, &draft).await;
    let input = accept(&draft, &doc, json!(["contact"]));
    let mut wrong = query(&draft);
    wrong["patient_id"] = json!(4);
    call(&a, &t, OPTIONS, wrong, 422).await;
    let mut forged = input.clone();
    forged["answers"] = json!({"contact":"In person"});
    call(&a, &t, COPY, forged, 422).await;
    for role in ["read_only", "billing", "receptionist"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, OPTIONS, query(&draft), 403).await;
        call(&a, &staff, COPY, input.clone(), 403).await;
    }
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["forms"])).await;
    call(&a, &restricted, COPY, input.clone(), 403).await;
    let mut p = record(&db.lock().unwrap(), "patients", 1).unwrap_or_else(|e| panic!("{}", e.1));
    p["name"] = json!("Updated fictional patient");
    save(&db.lock().unwrap(), "patients", 1, &p).unwrap_or_else(|e| panic!("{}", e.1));
    assert!(proposal(&a, &t, &draft).await.is_null());
    call(&a, &t, COPY, input, 409).await;
    p["name"] = draft["patient_snapshot"]["name"].clone();
    save(&db.lock().unwrap(), "patients", 1, &p).unwrap_or_else(|e| panic!("{}", e.1));
    let edited = put(&a, &t, &draft, json!({"details":"Already saved"})).await;
    assert!(proposal(&a, &t, &edited).await.is_null());
    call(&a, &t, COPY, accept(&edited, &doc, json!(["contact"])), 409).await;
    assert_eq!(
        state(&a, &t).await["patient_forms"][1]["answers"],
        edited["answers"]
    );
}
