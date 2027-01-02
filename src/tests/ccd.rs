use super::implants::state;
use super::incoming_summary::{PRE, RECEIVE};
use super::ortho::call;
use super::*;
const SOURCE: &str = include_str!("../../tests/fixtures/clinical-summary.xml");
fn file(source: &str) -> Value {
    json!({"patient_id":1,"document":source})
}
#[tokio::test]
async fn ccd_extracts_one_person_structured_labels_status_and_dates_before_individual_review() {
    let (a, t, _) = demo_with_admin().await;
    let query = file(SOURCE);
    let review = call(&a, &t, PRE, query.clone(), 200).await;
    let s = &review["source"];
    let items = &s["items"];
    assert_eq!(s["format"], "C-CDA CCD");
    assert_eq!(s["identifier"], "CCD-EXAMPLE-0001");
    assert_eq!(s["patient"]["dob"], "1990-04-12");
    assert_eq!(s["issued"], "2025-04-26");
    assert_eq!(s["author"], "Jazz Example");
    assert_eq!(s["organization"], "Fictional Referral Center");
    assert_eq!(items.as_array().unwrap().len(), 3);
    assert_eq!(items[0]["title"], "Fictional compound");
    assert_eq!(items[0]["category"], "allergy");
    assert_eq!(items[0]["severity"], "Moderate");
    assert_eq!(items[0]["reaction"], "Example reaction");
    assert_eq!(items[0]["started_on"], "2022-02-20");
    assert_eq!(items[1]["title"], "Example condition");
    assert!(items[1].get("started_on").is_none());
    assert_eq!(items[2]["code"], "DEMO-C");
    assert_eq!(items[2]["started_on"], "2025-03-08");
    assert!(items.as_array().unwrap().iter().all(|r| r["blocked"] == ""));
    for text in [
        "PRIVATE-CHART-NUMBER",
        "Private narrative",
        "<text>",
        "Encountered condition",
    ] {
        assert!(!s.to_string().contains(text))
    }
    let mut save = query.clone();
    save["confirm"] = json!(true);
    save["request_id"] = json!("record-clinical-ccd-1");
    save["received_from"] = json!("Example office");
    save["digest"] = review["digest"].clone();
    let receipt = call(&a, &t, RECEIVE, save, 200).await;
    assert_eq!(state(&a, &t).await["medical_entries"], json!([]));
    let plan = json!({"patient_id":1,"receipt_id":receipt["id"],"medical_snapshot":{"entry_ids":[],"review_id":null},
       "decisions":[{"line":1,"action":"add","body":"Confirmed with fictional patient","flag":true,"note":"Reviewed original"}]});
    let res = call(&a, &t, "/api/summaries/incoming/compare", plan.clone(), 200).await;
    let q = json!({"plan":plan,"confirm":true,"digest":res["digest"],"request_id":"review-ccd-example-v1"});
    let x = call(&a, &t, "/api/summaries/incoming/resolve", q, 200).await;
    assert_eq!(x["remaining"], 2);
    let st = state(&a, &t).await;
    let allergy = &st["medical_entries"][0];
    assert_eq!(allergy["severity"], "Moderate");
    assert_eq!(allergy["flag"], true);
    assert_eq!(allergy["summary_receipt_id"], receipt["id"]);
    call(
        &a,
        &t,
        PRE,
        file(&SOURCE.replace("Example reaction", "Different")),
        409,
    )
    .await;
}
#[tokio::test]
async fn ccd_defers_negated_inactive_resolved_or_stopped_treatment_to_separate_review() {
    let (a, t, _) = demo_with_admin().await;
    for (pattern, replacement, index) in [
        (
            "<observation classCode=",
            "<observation negationInd=\"true\" classCode=",
            0,
        ),
        (
            "<statusCode code=\"active\"/>",
            "<statusCode code=\"completed\"/>",
            0,
        ),
        (
            "<low value=\"20220220\"/>",
            "<low value=\"20220220\"/><high nullFlavor=\"UNK\"/>",
            0,
        ),
        (
            "<low nullFlavor=\"UNK\"/>",
            "<low nullFlavor=\"UNK\"/><high value=\"20200415\"/>",
            1,
        ),
        (
            "<low value=\"20250308\"/>",
            "<low value=\"20250308\"/><high value=\"20250310\"/>",
            2,
        ),
        (
            "<substanceAdministration classCode=",
            "<substanceAdministration negationInd=\"1\" classCode=",
            2,
        ),
    ] {
        let source = SOURCE.replacen(pattern, replacement, 1);
        let r = call(&a, &t, PRE, file(&source), 200).await;
        assert!(
            r["source"]["items"][index]["blocked"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "{pattern}"
        );
    }
}
#[tokio::test]
async fn ccd_rejects_multiple_targets_wrong_namespaces_unsafe_or_ambiguous_inputs() {
    let (a, t, _) = demo_with_admin().await;
    let mut docs = vec![
        SOURCE.replace(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<!DOCTYPE ClinicalDocument>",
        ),
        SOURCE.replace("<recordTarget>", "<recordTarget/><recordTarget>"),
        SOURCE.replace("19900412", "19900230"),
        SOURCE.replace("<title>Allergies", "<subject/><title>Allergies"),
        SOURCE.replace("22.4.30", "22.4.300"),
        SOURCE.replace("moodCode=\"EVN\"", "moodCode=\"INT\""),
        SOURCE.replace("34133-9", "10160-0"),
        SOURCE.replace("urn:hl7-org:v3", "urn:example:invalid"),
        SOURCE.replace("<structuredBody>", "<structuredBody><?target instruction?>"),
        SOURCE.replace(
            "value=\"20250426181600-0700\"",
            "value=\"20250426290000-0700\"",
        ),
        SOURCE.replace("<family>Rivera", "<family>Other</family><family>Rivera"),
        SOURCE.replace("<act classCode=", "<act negationInd=\"maybe\" classCode="),
        SOURCE.replace(
            "Private narrative excluded from the review",
            &format!("{}text{}", "<a>".repeat(68), "</a>".repeat(68)),
        ),
    ];
    docs.push(SOURCE[..SOURCE.len() / 2].to_string());
    for source in docs {
        call(&a, &t, PRE, file(&source), 422).await;
    }
    call(
        &a,
        &t,
        PRE,
        file(&SOURCE.replace("19900412", "19900312")),
        409,
    )
    .await;
    assert_eq!(state(&a, &t).await["incoming_summaries"], json!([]));
}
#[tokio::test]
async fn ccd_refuses_restricted_nested_sections_and_unavailable_or_ambiguous_handling_before_preview()
 {
    let (a, t, _) = demo_with_admin().await;
    const LABEL: &str = r#"<confidentialityCode code="N" codeSystem="2.16.840.1.113883.5.25"/>"#;
    for item in [
        SOURCE.replace(LABEL, ""),
        SOURCE.replace(LABEL, &LABEL.replace("\"N\"", "\"V\"")),
        SOURCE.replace(LABEL, &format!("{LABEL}{LABEL}")),
        SOURCE.replace(
            LABEL,
            &format!("{LABEL}<authorization><consent/></authorization>"),
        ),
        SOURCE.replacen(
            "<section>",
            &format!("<section>{}", LABEL.replace("\"N\"", "\"R\"")),
            1,
        ),
    ] {
        assert_ne!(item, SOURCE);
        let err = call(&a, &t, PRE, file(&item), 422).await;
        assert!(err["error"].as_str().unwrap().contains("confidentiality"));
    }
    assert_eq!(state(&a, &t).await["incoming_summaries"], json!([]));
}
