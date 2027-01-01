use super::*;

async fn procedure(app: &Router, pid: i64, name: &str) -> i64 {
    let (status, p) = request(
        app,
        "POST",
        "/api/procedures",
        json!({
            "patient_id":pid,"code":"DEMO","description":name,"fee_cents":1250
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    p["id"].as_i64().unwrap()
}
fn option(name: &str, ids: &[i64]) -> Value {
    let lines = ids
        .iter()
        .enumerate()
        .map(|(i, id)| json!({"procedure_id":id,"phase":i+1,"fee_cents":1250}))
        .collect::<Vec<_>>();
    json!({"name":name,"lines":lines})
}
fn proposal(pid: i64, options: Vec<Value>) -> Value {
    json!({"patient_id":pid,"name":"Choices","follow_up":"2032-01-01","options":options})
}

#[tokio::test]
async fn shared_procedures_staged_acceptance_reconsideration_and_immutable_billing() {
    let app = test_app();
    let pid = patient(&app, "Fictional").await;
    let shared = procedure(&app, pid, "Shared").await;
    let chosen = procedure(&app, pid, "Chosen").await;
    let other = procedure(&app, pid, "Other").await;
    let data = proposal(
        pid,
        vec![
            option("First", &[shared, chosen]),
            option("Second", &[other, shared]),
        ],
    );
    let (status, item) = request(&app, "POST", "/api/care/cases", data.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{item}");
    assert_eq!(item["options"][0]["total_cents"], 2500);
    assert_eq!(
        request(&app, "POST", "/api/care/cases", data).await.0,
        StatusCode::CONFLICT
    );
    let url = format!("/api/care/cases/{}/decision", item["id"]);
    let undo = format!("/api/care/procedures/{other}/reconsider");
    for id in [shared, chosen, other] {
        let root = format!("/api/procedures/{id}");
        assert_eq!(
            request(&app, "PUT", &root, json!({"status":"planned"}))
                .await
                .0,
            StatusCode::CONFLICT
        );
        assert_eq!(
            request(&app, "POST", &format!("{root}/complete"), json!({}))
                .await
                .0,
            StatusCode::CONFLICT
        );
    }
    let mut d =
        json!({"patient_id":pid,"revision":1,"status":"accepted","option_index":0,"signer":"Demo"});
    assert_eq!(
        request(&app, "POST", &url, d.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    d["attest"] = json!(true);
    let (_, case) = request(&app, "POST", &url, d.clone()).await;
    assert_eq!(case["status"], "accepted");
    assert_eq!(case["events"][0]["signer"], "Demo");
    assert_eq!(
        request(&app, "POST", &url, d.clone()).await.0,
        StatusCode::CONFLICT
    );
    d["revision"] = json!(2);
    assert_eq!(request(&app, "POST", &url, d).await.0, StatusCode::CONFLICT);
    let (_, s) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["procedures"][0]["status"], "accepted");
    assert_eq!(s["procedures"][1]["status"], "accepted");
    assert_eq!(s["procedures"][2]["status"], "declined");
    assert_eq!(s["ledger"], json!([]));
    let redo = json!({"patient_id":pid,"case_id":item["id"],"reason":"New request"});
    assert_eq!(
        request(&app, "POST", &undo, redo.clone()).await.1["status"],
        "planned"
    );
    assert_eq!(
        request(&app, "POST", &undo, redo).await.0,
        StatusCode::CONFLICT
    );
    for _ in 0..2 {
        assert_eq!(
            request(
                &app,
                "POST",
                &format!("/api/procedures/{chosen}/complete"),
                json!({})
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    let (_, s) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(s["ledger"][0]["amount_cents"], 1250);
    assert_eq!(s["treatment_cases"][0]["options"], item["options"]);
    assert_eq!(
        s["treatment_cases"][0]["reconsiderations"][0]["reason"],
        "New request"
    );
}

#[tokio::test]
async fn invalid_and_stale_options_never_hold_a_partial_case() {
    let app = test_app();
    let pid = patient(&app, "Patient A").await;
    let other = patient(&app, "Patient B").await;
    let id = procedure(&app, pid, "First").await;
    let id2 = procedure(&app, pid, "Second").await;
    let foreign = procedure(&app, other, "Foreign").await;
    let mut stale = option("Stale", &[id2]);
    stale["lines"][0]["fee_cents"] = json!(1);
    let mut gap = option("Gap", &[id2]);
    gap["lines"][0]["phase"] = json!(2);
    let mut too_much = option("Over", &[id2]);
    too_much["insurance_cents"] = json!(1251);
    for invalid in [
        option("Foreign", &[foreign]),
        option("Repeated", &[id, id]),
        gap,
        stale,
        too_much,
        option("Same", &[id2]),
        json!({}),
    ] {
        let data = proposal(pid, vec![option("same", &[id]), invalid]);
        assert!(
            request(&app, "POST", "/api/care/cases", data)
                .await
                .0
                .is_client_error()
        );
    }
    let mut visit = appointment(pid, "Dentist", "Room", "09:00", "09:45");
    visit["procedure_ids"] = json!([id2]);
    assert_eq!(
        request(&app, "POST", "/api/appointments", visit).await.0,
        StatusCode::CREATED
    );
    let data = proposal(pid, vec![option("One", &[id, id2])]);
    assert_eq!(
        request(&app, "POST", "/api/care/cases", data).await.0,
        StatusCode::CONFLICT
    );
    let (_, s) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["treatment_cases"], json!([]));
    assert!(
        s["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["status"] == "planned")
    );
    assert_eq!(s["ledger"], json!([]));
}

#[tokio::test]
async fn exam_and_referral_history_are_patient_bound_and_audited() {
    let app = test_app();
    let pid = patient(&app, "Example").await;
    let other = patient(&app, "Unrelated").await;
    let review = json!({"patient_id":pid,"reviewed_on":"2025-02-18","medications":"Unknown","allergies":"Synthetic","conditions":"Review"});
    let (status, h) = request(&app, "POST", "/api/care/health", review.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{h}");
    assert_eq!(
        request(&app, "POST", "/api/care/health", review).await.0,
        StatusCode::CONFLICT
    );
    let mut exam = json!({"patient_id":pid,"exam_date":"2025-02-18","exam_type":"Periodic","subjective":"S","objective":"O","assessment":"Sample","plan":"Next visit","attest":true});
    assert_eq!(
        request(&app, "POST", "/api/care/exams", exam.clone())
            .await
            .0,
        StatusCode::CONFLICT
    );
    exam["health_review_id"] = h["id"].clone();
    let (status, e) = request(&app, "POST", "/api/care/exams", exam).await;
    assert_eq!(status, StatusCode::CREATED, "{e}");
    let add = format!("/api/care/exams/{}/addenda", e["id"]);
    assert!(
        request(
            &app,
            "POST",
            &add,
            json!({"patient_id":other,"body":"Foreign"})
        )
        .await
        .0
        .is_client_error()
    );
    assert_eq!(
        request(
            &app,
            "POST",
            &add,
            json!({"patient_id":pid,"body":"Clarification"})
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let mut referral = json!({"exam_id":e["id"],"patient_id":other,"direction":"outgoing","contact":"Dr Demo","specialty":"S","reason":"Consult","due_date":"2030-05-13"});
    assert_eq!(
        request(&app, "POST", "/api/care/referrals", referral.clone())
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    referral["patient_id"] = json!(pid);
    let (status, r) = request(&app, "POST", "/api/care/referrals", referral).await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    let url = format!("/api/care/referrals/{}/progress", r["id"]);
    let d = json!({"patient_id":pid,"revision":1,"status":"closed","note":"Report recorded","due_date":"2030-05-13"});
    assert_eq!(
        request(&app, "POST", &url, d.clone()).await.1["status"],
        "closed"
    );
    assert_eq!(request(&app, "POST", &url, d).await.0, StatusCode::CONFLICT);
    for kind in crate::care::RECORDS {
        assert!(
            request(
                &app,
                "POST",
                &format!("/api/{kind}"),
                json!({"patient_id":pid})
            )
            .await
            .0
            .is_client_error()
        );
        assert!(
            request(
                &app,
                "PUT",
                &format!("/api/{kind}/{}", e["id"]),
                json!({"patient_id":pid})
            )
            .await
            .0
            .is_client_error()
        );
    }
    let (_, print) = request(
        &app,
        "GET",
        &format!("/api/patients/{pid}/clinical-history/print?q=sample"),
        json!(null),
    )
    .await;
    assert_eq!(print["total"], 1);
    assert_eq!(print["events"][0]["record"]["assessment"], "Sample");
    let (_, s) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["examinations"][0], e);
    assert_eq!(s["exam_addenda"].as_array().unwrap().len(), 1);
    assert_eq!(s["referrals"][0]["events"].as_array().unwrap().len(), 1);
    assert!(
        s["audit"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["action"] == "closed" && a["entity"] == "referrals")
    );
}
#[tokio::test]
async fn clinical_read_and_write_roles_are_enforced_for_every_care_record() {
    let app = open_app(std::path::Path::new(":memory:"), true).unwrap();
    let (_,setup)=request(&app,"POST","/api/auth/bootstrap",json!({"username":"admin","display_name":"Admin","password":"Fictional-only-passphrase-901!"})).await;
    let admin = setup["token"].as_str().unwrap();
    let data = json!({"patient_id":1,"reviewed_on":"2025-01-10","allergies":"Clinical detail","conditions":"Unknown","medications":"Unknown"});
    for role in ["clinician", "receptionist", "billing", "read_only"] {
        let user = json!({"username":role,"display_name":role,"password":"Fictional-only-passphrase-902!","role":role});
        assert_eq!(
            authenticated_request(&app, admin, "POST", "/api/staff", user.clone())
                .await
                .0,
            StatusCode::CREATED
        );
        let (_, login) = request(&app, "POST", "/api/auth/login", user).await;
        let token = login["token"].as_str().unwrap();
        let (status, review) =
            authenticated_request(&app, token, "POST", "/api/care/health", data.clone()).await;
        if role == "clinician" {
            assert_eq!(status, StatusCode::CREATED, "{review}");
            assert_eq!(review["recorded_by"]["role"], role);
        } else {
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(
                authenticated_request(&app, token, "POST", "/api/care/cases/1/decision", json!({}))
                    .await
                    .0,
                StatusCode::FORBIDDEN
            );
        }
        let (_, state) = authenticated_request(&app, token, "GET", "/api/state", json!(null)).await;
        let clinical = ["clinician", "read_only"].contains(&role);
        for kind in crate::care::RECORDS {
            assert_eq!(auth::can_read_kind(role, kind), clinical);
            assert!(state[*kind].is_array());
        }
        assert_eq!(
            state["health_reviews"].as_array().unwrap().len(),
            usize::from(clinical)
        );
        if !clinical {
            assert!(!state.to_string().contains("Clinical detail"));
        }
    }
}
