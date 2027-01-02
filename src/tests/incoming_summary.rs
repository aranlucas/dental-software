use super::implants::state;
use super::ortho::call;
use super::summaries::{allergy, plan, sign};
use super::*;
pub(super) const PRE: &str = "/api/summaries/incoming/preview";
pub(super) const RECEIVE: &str = "/api/summaries/incoming/receive";
pub(super) async fn document() -> Value {
    let (a, t, _) = demo_with_admin().await;
    let first = allergy(&a, &t).await;
    let mut ids = vec![first["id"].clone()];
    for category in ["condition", "medication"] {
        let row=call(&a,&t,"/api/care/medical-items",json!({"patient_id":1,"category":category,"title":format!("Sample {category}"),"flag":false,"body":"Private","source":"Patient","attest":true,"status":"active","started_on":"2020-01-05"}),201).await;
        ids.push(row["id"].clone());
    }
    call(&a,&t,"/api/care/list-reviews",json!({"patient_id":1,"medical_snapshot":{"entry_ids":ids,"review_id":null},"notes":"Private staff notes","attest":true,"findings":{"medication":"reviewed","condition":"reviewed","allergy":"reviewed"}}),201).await;
    let mut p = plan();
    p["query"]["sections"] = json!(["allergy", "condition", "medication"]);
    p["query"]["message"] = json!("Ignore this narrative");
    let s = sign(&a, &t, p).await;
    call(
        &a,
        &t,
        "/api/summaries/structured",
        super::fhir_document::request(&s),
        200,
    )
    .await
}
pub(super) fn preview(x: &Value) -> Value {
    json!({"patient_id":1,"document":x.to_string()})
}
pub(super) async fn proposed(a: &Router, t: &str, x: &Value) -> Value {
    let mut p = preview(x);
    let reviewed = call(a, t, PRE, p.clone(), 200).await;
    p["digest"] = reviewed["digest"].clone();
    p["received_from"] = json!("Example transfer office");
    p["confirm"] = json!(true);
    p["request_id"] = json!("receive-example-file");
    p
}
pub(super) async fn stored(a: &Router, t: &str, x: &Value) -> Value {
    call(a, t, RECEIVE, proposed(a, t, x).await, 200).await
}
#[tokio::test]
async fn incoming_summary_roundtrip_between_independent_charts_retains_only_a_review_projection() {
    let doc = document().await;
    let (a, t, _) = demo_with_admin().await;
    let u = demo_staff(&a, &t, "clinician").await;
    let mut q = proposed(&a, &u, &doc).await;
    let before = state(&a, &t).await;
    let saved = stored(&a, &u, &doc).await;
    assert_eq!(saved, call(&a, &u, RECEIVE, q.clone(), 200).await);
    q["request_id"] = json!("receive-again-same-summary");
    call(&a, &u, RECEIVE, q, 409).await;
    let source = &saved["source"];
    assert_eq!(source["format"], "FHIR R4");
    assert_eq!(source["patient"]["name"], "Alex Rivera");
    assert_eq!(source["items"][0]["reaction"], "Example reaction");
    assert_eq!(source["items"][0]["severity"], "Unknown");
    assert_eq!(source["items"][1]["category"], "condition");
    assert_eq!(source["items"][2]["started_on"], "2020-01-05");
    assert_eq!(source["items"][2]["blocked"], "");
    for private in [
        "Ignore this narrative",
        "Private",
        "<div",
        "Practitioner",
        "fee_cents",
        "resourceType",
        "Appointment",
    ] {
        assert!(!saved.to_string().contains(private))
    }
    let after = state(&a, &t).await;
    assert_eq!(after["incoming_summaries"].as_array().unwrap().len(), 1);
    for field in [
        "patients",
        "list_reviews",
        "medical_entries",
        "procedures",
        "ledger",
    ] {
        assert_eq!(before[field], after[field])
    }
    for role in ["receptionist", "billing", "read_only"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, PRE, preview(&doc), 403).await;
        call(&a, &user, RECEIVE, preview(&doc), 403).await;
        if role != "read_only" {
            assert_eq!(state(&a, &user).await["incoming_summaries"], json!([]))
        }
    }
}
#[tokio::test]
async fn incoming_summary_rejects_changed_or_mismatched_people_and_invalid_document_graphs() {
    let (a, t, _) = demo_with_admin().await;
    let doc = document().await;
    let mut other = preview(&doc);
    other["patient_id"] = json!(4);
    call(&a, &t, PRE, other, 409).await;
    for (path, value, status) in [
        ("/entry/1/resource/name/0/text", json!("Other Rivera"), 409),
        ("/entry/1/resource/birthDate", json!("1991-01-02"), 409),
        ("/entry/0/resource/status", json!("preliminary"), 422),
        (
            "/entry/0/resource/subject/reference",
            json!("https://example.invalid/Patient/dummy"),
            422,
        ),
        (
            "/entry/0/resource/author/0/reference",
            doc["entry"][1]["fullUrl"].clone(),
            422,
        ),
        (
            "/entry/4/resource/subject/reference",
            doc["entry"][2]["fullUrl"].clone(),
            422,
        ),
        ("/entry/4/resource/resourceType", json!("Patient"), 422),
        ("/entry/3/fullUrl", doc["entry"][4]["fullUrl"].clone(), 422),
        (
            "/entry/4/resource/code/text",
            json!("Bad\u{202e} text"),
            422,
        ),
        (
            "/entry/5/resource/medicationCodeableConcept/text",
            json!(""),
            422,
        ),
        ("/type", json!("collection"), 422),
    ] {
        let mut v = doc.clone();
        *v.pointer_mut(path).unwrap() = value;
        call(&a, &t, PRE, preview(&v), status).await;
    }
    let mut adjusted = doc.clone();
    let mut q = proposed(&a, &t, &doc).await;
    adjusted["entry"][3]["resource"]["code"]["text"] = json!("Different item");
    q["document"] = json!(adjusted.to_string());
    call(&a, &t, RECEIVE, q, 409).await;
    let mut additional = doc.clone();
    additional["entry"][4]["resource"]["modifierExtension"] =
        json!([{"url":"http://example.invalid"}]);
    call(&a, &t, PRE, preview(&additional), 422).await;
    let mut repeated = preview(&doc);
    repeated["document"] = json!(doc.to_string().replacen(
        "\"birthDate\":",
        "\"birthDate\":\"1991-01-01\",\"birthDate\":",
        1
    ));
    call(&a, &t, PRE, repeated, 422).await;
    assert_eq!(state(&a, &t).await["incoming_summaries"], json!([]));
}
#[tokio::test]
async fn incoming_summary_flags_unconfirmed_or_stopped_items_and_checks_both_permissions() {
    let mut doc = document().await;
    let (a, t, _) = demo_with_admin().await;
    doc["entry"][3]["resource"]["verificationStatus"] = json!({"coding":[{"system":"http://terminology.hl7.org/CodeSystem/allergyintolerance-verification","code":"refuted"}]});
    doc["entry"][4]["resource"]["clinicalStatus"]["coding"][0]["code"] = json!("inactive");
    doc["entry"][5]["resource"]["effectivePeriod"]["end"] = json!("2022-01-01");
    let result = call(&a, &t, PRE, preview(&doc), 200).await;
    assert!(
        result["source"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["blocked"] != "")
    );
    for key in ["clinical", "documents"] {
        let (a, t, _) = demo_with_admin().await;
        let u = super::permissions::setup(&a, &t, "clinician", json!([key])).await;
        call(&a, &u, PRE, preview(&doc), 403).await;
        call(&a, &u, RECEIVE, proposed(&a, &t, &doc).await, 403).await;
    }
}
#[tokio::test]
async fn incoming_summary_preserves_only_recognized_data_and_separates_absence_assertions() {
    let mut doc = document().await;
    let (a, t, _) = demo_with_admin().await;
    doc["entry"][1]["resource"]["name"] = json!([{"given":["Alex"],"family":"Rivera"}]);
    doc["entry"][3]["resource"]["code"] = json!({"coding":[{"system":"http://snomed.info/sct","code":"716186003","display":"No known allergy"}]});
    doc["entry"][4]["resource"]["code"] = json!({"coding":[{"system":"http://hl7.org/fhir/uv/ips/CodeSystem/absent-unknown-uv-ips","code":"no-known-problems","display":"Missing details"}]});
    doc["entry"][5]["resource"]["dosage"] = json!([{"text":"Reported fictional directions"}]);
    let p = call(&a, &t, PRE, preview(&doc), 200).await;
    let items = &p["source"]["items"];
    assert_eq!(items[0]["code"], "716186003");
    for i in [0, 1] {
        assert!(items[i]["blocked"].as_str().unwrap().contains("absence"))
    }
    assert_eq!(items[2]["directions"], "Reported fictional directions");
    assert_eq!(items[2]["blocked"], "");
    doc["entry"][1]["resource"]["name"][0]["text"] = json!("Different person");
    call(&a, &t, PRE, preview(&doc), 422).await;
}
#[tokio::test]
async fn incoming_summary_rejects_unpreserved_labels_ambiguous_status_and_invalid_periods() {
    let (a, t, _) = demo_with_admin().await;
    let doc = document().await;
    for ix in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)] {
        let mut v = doc.clone();
        let r = match ix {
            None => &mut v,
            Some(i) => &mut v["entry"][i]["resource"],
        };
        r["meta"] = json!({"security":[{"system":"http://terminology.hl7.org/CodeSystem/v3-Confidentiality","code":"R"}]});
        let err = call(&a, &t, PRE, preview(&v), 422).await;
        assert!(err["error"].as_str().unwrap().contains("confidentiality"));
    }
    let mut v = doc.clone();
    v["entry"][0]["resource"]["confidentiality"] = json!("V");
    call(&a, &t, PRE, preview(&v), 422).await;
    v["entry"][0]["resource"]["confidentiality"] = json!("N");
    call(&a, &t, PRE, preview(&v), 200).await;
    for (i, key, value) in [
        (
            1,
            "name",
            json!([{"given":["Alex"],"family":"Rivera","suffix":["Jr."],"text":"Alex Rivera"}]),
        ),
        (1, "name", json!([{"use":"old","text":"Alex Rivera"}])),
        (1, "deceasedBoolean", json!("true")),
        (
            4,
            "clinicalStatus",
            json!({"coding":[{"system":"http://terminology.hl7.org/CodeSystem/condition-clinical","code":"active","display":"Resolved"}]}),
        ),
        (
            3,
            "verificationStatus",
            json!({"coding":[{"system":"http://terminology.hl7.org/CodeSystem/allergyintolerance-verification","code":"confirmed"}],"text":"refuted"}),
        ),
        (5, "effectivePeriod", json!([{"end":"2020-04-15"}])),
    ] {
        let mut v = doc.clone();
        v["entry"][i]["resource"][key] = value;
        call(&a, &t, PRE, preview(&v), 422).await;
    }
    let mut suffix = doc.clone();
    suffix["entry"][1]["resource"]["name"] =
        json!([{"given":["Alex"],"family":"Rivera","suffix":["Jr."]}]);
    call(&a, &t, PRE, preview(&suffix), 409).await;
    let mut absent = doc;
    absent["entry"][4]["resource"]["code"] = json!({"text":"(None) recorded"});
    absent["entry"][3]["resource"]["code"] = json!({"text":"NKDA."});
    let received = call(&a, &t, PRE, preview(&absent), 200).await;
    for i in [0, 1] {
        assert!(
            received["source"]["items"][i]["blocked"]
                .as_str()
                .unwrap()
                .contains("absence")
        );
    }
    assert_eq!(state(&a, &t).await["incoming_summaries"], json!([]));
}
