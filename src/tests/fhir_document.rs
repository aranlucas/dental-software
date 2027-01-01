use super::implants::state;
use super::ortho::call;
use super::summaries::{LOG, check, encounter, event, plan, sign};
use super::*;
use std::collections::BTreeSet;
const EXPORT: &str = "/api/summaries/structured";
pub(super) fn request(s: &Value) -> Value {
    let mut q = check(s);
    q["recipient"] = json!("Private routing label");
    q["purpose"] = json!("Purpose kept in office");
    q["request_id"] = json!("export-fhir-document-v1");
    q["confirm"] = json!(true);
    q
}
fn references(v: &Value, all: &mut BTreeSet<String>) {
    if let Some(o) = v.as_object() {
        if let Some(k) = o.get("reference") {
            all.insert(k.as_str().unwrap().to_owned());
        }
        for x in o.values() {
            references(x, all)
        }
    } else if let Some(a) = v.as_array() {
        for x in a {
            references(x, all)
        }
    }
}
fn assert_valid_links(doc: &Value) {
    assert_eq!(doc["resourceType"], "Bundle");
    assert_eq!(doc["type"], "document");
    assert_eq!(
        doc["identifier"]["value"],
        format!("urn:uuid:{}", doc["id"].as_str().unwrap())
    );
    assert_eq!(doc["timestamp"], doc["meta"]["lastUpdated"]);
    let entries = doc["entry"].as_array().unwrap();
    let mut ids = BTreeSet::new();
    let mut refs = BTreeSet::new();
    references(doc, &mut refs);
    assert_eq!(entries[0]["resource"]["resourceType"], "Composition");
    for (i, e) in entries.iter().enumerate() {
        let id = e["resource"]["id"].as_str().unwrap();
        let url = e["fullUrl"].as_str().unwrap();
        assert_eq!(url, format!("urn:uuid:{id}"));
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(ids.insert(url.to_owned()));
        let text = e["resource"]["text"]["div"].as_str().unwrap();
        assert!(text.starts_with("<div xmlns="));
        assert!(!text.contains("<script"));
        if i > 0 {
            assert!(refs.contains(url), "{url}")
        }
    }
    assert!(refs.is_subset(&ids));
}
#[tokio::test]
async fn fhir_document_has_exact_approved_scope_resolvable_links_and_reproducible_retries() {
    let (a, t, _) = demo_with_admin().await;
    let mut p = encounter(&a, &t).await;
    p["query"]["message"] = json!("First <script>example</script> & line\nSecond");
    let s = sign(&a, &t, p).await;
    let mut q = request(&s);
    let x = call(&a, &t, EXPORT, q.clone(), 200).await;
    assert_valid_links(&x);
    assert_eq!(x, call(&a, &t, EXPORT, q.clone(), 200).await);
    let st = state(&a, &t).await;
    assert_eq!(st["summary_actions"].as_array().unwrap().len(), 1);
    assert_eq!(st["summary_actions"][0]["action"], "structured");
    assert_eq!(st["summary_actions"][0]["recipient"], q["recipient"]);
    let data = x.to_string();
    for ok in [
        "&lt;script&gt;example&lt;/script&gt; &amp; line<br/>Second",
        "Alex Rivera",
        "DEMO-EXAM",
        "A fictional handout",
        "Practitioner",
        "Encounter",
        "Procedure",
    ] {
        assert!(data.contains(ok), "{ok}")
    }
    for private in [
        "request_id",
        "recipient",
        "Private routing label",
        "Purpose kept",
        "patient_id",
        "procedure_id",
        "fee_cents",
        "source_digest",
        "summary_actions",
        "portal_",
        "Jamie",
        "<script>",
        "history_snapshot",
    ] {
        assert!(!data.contains(private), "{private}")
    }
    q["purpose"] = json!("Changed purpose");
    call(&a, &t, EXPORT, q.clone(), 409).await;
    q["request_id"] = json!("export-fhir-document-v2");
    let y = call(&a, &t, EXPORT, q.clone(), 200).await;
    assert_ne!(x["identifier"], y["identifier"]);
    call(&a, &t, LOG, event(&s, "withdraw"), 200).await;
    call(&a, &t, EXPORT, q, 409).await;
    call(&a, &t, EXPORT, request(&s), 409).await;
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn fhir_document_requires_current_sources_and_document_and_clinical_authority() {
    for k in ["clinical", "documents"] {
        let (a, t, _) = demo_with_admin().await;
        let u = super::permissions::setup(&a, &t, "clinician", json!([k])).await;
        let s = sign(&a, &t, plan()).await;
        call(&a, &u, EXPORT, request(&s), 403).await;
        assert_eq!(state(&a, &t).await["summary_actions"], json!([]));
    }
    let (a, t, _) = demo_with_admin().await;
    let s = sign(&a, &t, plan()).await;
    for role in ["read_only", "receptionist", "billing"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, EXPORT, request(&s), 403).await;
    }
    for (k, v, status) in [
        ("recipient", json!(" "), 422),
        ("confirm", json!(false), 422),
        ("source_digest", json!("incorrect"), 409),
        ("patient_id", json!(4), 422),
        ("extra", json!(true), 422),
    ] {
        let mut q = request(&s);
        q[k] = v;
        call(&a, &t, EXPORT, q, status).await;
    }
    call(&a, &t, super::vitals::SUBMIT, super::vitals::example(), 200).await;
    call(&a, &t, EXPORT, request(&s), 409).await;
}
#[tokio::test]
async fn fhir_document_maps_vital_signs_into_observations_and_preserves_original_units() {
    let (a, t, _) = demo_with_admin().await;
    call(&a, &t, super::vitals::SUBMIT, super::vitals::example(), 200).await;
    let s = sign(&a, &t, plan()).await;
    let u = demo_staff(&a, &t, "clinician").await;
    let x = call(&a, &u, EXPORT, request(&s), 200).await;
    assert_valid_links(&x);
    let observations = x["entry"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["resource"])
        .filter(|v| v["resourceType"] == "Observation")
        .collect::<Vec<_>>();
    let lookup = |code: &str| {
        *observations
            .iter()
            .find(|o| o["code"]["coding"][0]["code"] == code)
            .unwrap()
    };
    assert!(observations.iter().all(|r| r.get("performer").is_none()));
    let pressure = lookup("85354-9");
    assert_eq!(pressure["component"].as_array().unwrap().len(), 2);
    assert_eq!(
        pressure["component"][0]["code"]["coding"][0]["code"],
        "8480-6"
    );
    assert_eq!(
        pressure["component"][1]["code"]["coding"][0]["code"],
        "8462-4"
    );
    assert_eq!(pressure["component"][0]["valueQuantity"]["code"], "mm[Hg]");
    assert_eq!(lookup("39156-5")["valueQuantity"]["value"], 23.7);
    assert_eq!(lookup("8310-5")["valueQuantity"]["code"], "[degF]");
    assert_eq!(lookup("8302-2")["valueQuantity"]["unit"], "in");
    assert_eq!(lookup("29463-7")["valueQuantity"]["code"], "[lb_av]");
    assert!(!x.to_string().contains("Example readings only"));
}
#[tokio::test]
async fn fhir_named_performers_require_selected_readings_and_a_fresh_signature() {
    let (a, t, _) = demo_with_admin().await;
    let mut readings = super::vitals::example();
    readings["provider"] = json!("Example reviewer");
    call(&a, &t, super::vitals::SUBMIT, readings, 200).await;
    let mut p = plan();
    let mut review = super::summaries::prepare(&a, &t, p.clone()).await;
    review["plan"]["query"]["performers"] = json!(true);
    call(&a, &t, super::summaries::SIGN, review, 409).await;
    p["query"]["performers"] = json!(true);
    let s = sign(&a, &t, p.clone()).await;
    let x = call(&a, &t, EXPORT, request(&s), 200).await;
    assert!(
        x["entry"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["resource"]["performer"][0]["display"] == "Example reviewer")
    );
    p["query"]["sections"] = json!(["upcoming"]);
    call(&a, &t, super::summaries::PRE, p, 422).await;
}
