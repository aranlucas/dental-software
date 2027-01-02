use super::{
    implants::state,
    intake_prefill::{blank, correct, fixture, prior, proposal, put, schema, sign},
    ortho::call,
    *,
};
const SEND: &str = "/api/care/answers";
async fn read(a: &Router, t: &str, f: &Value, pid: i64, status: u16) -> Value {
    call(
        a,
        t,
        &format!("/api/patient-forms/{}/comparison?patient_id={pid}", f["id"]),
        Value::Null,
        status,
    )
    .await
}
async fn save_sign(a: &Router, t: &str, f: &Value, answers: Value) -> Value {
    let f = put(a, t, f, answers).await;
    sign(a, t, &f, 200).await
}
#[tokio::test]
async fn intake_comparison_separates_hidden_cleared_and_false_responses_on_each_patients_chart() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, first, draft) = fixture(&a, &t).await;
    assert_eq!(read(&a, &t, &first, 1, 200).await["status"], "first");
    read(&a, &t, &draft, 1, 422).await;
    prior(&a, &t, &tpl, 4, "Other patient reply").await;
    let prior = proposal(&a, &t, &draft).await;
    let copied=call(&a,&t,"/api/patient-forms/prefill",json!({"form_id":draft["id"],"patient_id":1,"revision":1,"fields":["contact","timing","evening"],"digest":prior["digest"],"confirm":true}),200).await;
    let second=save_sign(&a,&t,&copied,json!({"contact":"In person","evening":false,"consent":true,"details":"","reason":"Different"})).await;
    let diff = read(&a, &t, &second, 1, 200).await;
    assert_eq!(diff["previous"]["id"], first["id"]);
    assert_eq!(diff["current"]["id"], second["id"]);
    assert_eq!(diff["rows"][0]["change"], "changed");
    assert_eq!(diff["rows"][0]["copied"], true);
    assert_eq!(diff["rows"][1]["change"], "hidden");
    assert_eq!(diff["rows"][1]["current"], json!({"state":"hidden"}));
    assert_eq!(diff["rows"][2]["current"]["value"], false);
    assert_eq!(diff["rows"][2]["change"], "same");
    assert_eq!(diff["rows"][3]["change"], "cleared");
    assert_eq!(diff["rows"][3]["current"], json!({"state":"blank"}));
    assert_eq!(diff["rows"][5]["change"], "changed");
    for secret in [
        "Example Signer",
        "signature",
        "Admin",
        "strokes",
        "Other patient reply",
    ] {
        assert!(!diff.to_string().contains(secret));
    }
    let third = save_sign(
        &a,
        &t,
        &blank(&a, &t, &tpl, 1).await,
        json!({"contact":"Phone","timing":"9 am","consent":true,"details":"New reply"}),
    )
    .await;
    let next = read(&a, &t, &third, 1, 200).await;
    assert_eq!(next["rows"][1]["change"], "shown");
    assert_eq!(next["rows"][2]["change"], "cleared");
    assert_eq!(next["rows"][3]["change"], "added");
    assert_eq!(read(&a, &t, &first, 1, 200).await["newer"], 2);
    read(&a, &t, &second, 4, 422).await;
    for role in ["receptionist", "billing", "read_only", "clinician"] {
        let staff = demo_staff(&a, &t, role).await;
        read(
            &a,
            &staff,
            &second,
            1,
            if matches!(role, "receptionist" | "billing") {
                403
            } else {
                200
            },
        )
        .await;
    }
}
#[tokio::test]
async fn intake_comparison_follows_corrections_without_crossing_template_or_identity_boundaries() {
    let (a, t, db) = demo_with_admin().await;
    let (tpl, first, _) = fixture(&a, &t).await;
    let second = prior(&a, &t, &tpl, 1, "Second").await;
    let third = prior(&a, &t, &tpl, 1, "Third").await;
    let edit = correct(&a, &t, &first).await;
    let edit2 = correct(&a, &t, &second).await;
    let prior = save_sign(
        &a,
        &t,
        &edit,
        json!({"contact":"Phone","details":"First amended","consent":true}),
    )
    .await;
    read(&a, &t, &first, 1, 409).await;
    read(&a, &t, &second, 1, 409).await;
    let waiting = read(&a, &t, &third, 1, 200).await;
    assert_eq!(waiting["status"], "correction_pending");
    assert_eq!(waiting["rows"], json!([]));
    let revised = sign(&a, &t, &edit2, 200).await;
    let revised = sign(&a, &t, &correct(&a, &t, &revised).await, 200).await;
    let diff = read(&a, &t, &revised, 1, 200).await;
    assert_eq!(diff["previous"]["id"], prior["id"]);
    assert_eq!(diff["rows"][3]["previous"]["value"], "First amended");
    assert_eq!(diff["newer"], 1);
    assert_eq!(
        read(&a, &t, &third, 1, 200).await["previous"]["id"],
        revised["id"]
    );
    let mut version = schema();
    version["revision"] = json!(1);
    version["body"] = json!("Updated instructions");
    call(
        &a,
        &t,
        &format!("/api/form-templates/{}/versions", tpl["id"]),
        version,
        200,
    )
    .await;
    let fourth = super::intake_prefill::prior(&a, &t, &tpl, 1, "Fourth").await;
    let diff = read(&a, &t, &fourth, 1, 200).await;
    assert_eq!(diff["status"], "template_changed");
    assert!(diff["rows"].as_array().unwrap().is_empty());
    assert!(!diff.to_string().contains("Third"));
    let mut patient =
        record(&db.lock().unwrap(), "patients", 1).unwrap_or_else(|e| panic!("{}", e.1));
    patient["name"] = json!("New name");
    save(&db.lock().unwrap(), "patients", 1, &patient).unwrap_or_else(|e| panic!("{}", e.1));
    let fifth = super::intake_prefill::prior(&a, &t, &tpl, 1, "Fifth").await;
    let diff = read(&a, &t, &fifth, 1, 200).await;
    assert_eq!(diff["status"], "identity_changed");
    assert!(diff["rows"].as_array().unwrap().is_empty());
}
#[tokio::test]
async fn intake_comparison_rechecks_the_selected_signed_history_before_routing() {
    let (a, t, _) = demo_with_admin().await;
    let (tpl, first, _) = fixture(&a, &t).await;
    let latest = prior(&a, &t, &tpl, 1, "Example").await;
    let links=call(&a,&t,"/api/answer-maps",json!({"version_id":tpl["current_version_id"],"links":{"preferred_name":"details"},"confirm":true}),201).await;
    let old = read(&a, &t, &latest, 1, 200).await;
    let mut input = json!({"patient_id":1,"form_id":latest["id"],"mapping_id":links["id"],"revision":latest["revision"],"comparison_digest":old["digest"],"contact":true,"health":false,"confirm":true});
    let revision = correct(&a, &t, &first).await;
    call(&a, &t, SEND, input.clone(), 409).await;
    sign(&a, &t, &revision, 200).await;
    call(&a, &t, SEND, input.clone(), 409).await;
    assert_eq!(state(&a, &t).await["contact_intakes"], json!([]));
    input["comparison_digest"] = read(&a, &t, &latest, 1, 200).await["digest"].clone();
    call(&a, &t, SEND, input, 200).await;
    let records = state(&a, &t).await;
    assert_eq!(
        records["contact_intakes"][0]["changes"],
        json!({"preferred_name":"Example"})
    );
    assert!(
        !records["contact_intakes"]
            .to_string()
            .contains("Patient specific")
    );
}
